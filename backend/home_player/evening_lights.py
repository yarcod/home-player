"""Evening film lighting: the living room follows a film started after 19:00.

A pure rules object. It hears about playback (playing, paused, ended), the
household "off for tonight" setting and hands-on changes from the screen, and
acts only through HomeControl. Time comes from an injected clock and every
delay is checked in tick(), so the rules can be tested without waiting.

The rules, in short (spec §2):
- Only a film or game *started* inside the window dims the room. A session
  first seen paused, mid-way (no start heard), before the window or while
  switched off is never a start, however long it plays on.
- A run is one dim-and-restore: one snapshot at its start, one restore at its
  end. Autoplayed episodes and a game picked within the grace period stay in it.
- If anyone changes the lights from the screen, the run keeps its hands off.
"""

from __future__ import annotations

import asyncio
import logging
from collections.abc import Callable
from datetime import datetime, time, timedelta
from enum import StrEnum

from pydantic import BaseModel

from .home_control import HomeControl, HomeControlError

log = logging.getLogger(__name__)

SNAPSHOT = "home_player_before_film"
PUBLISH_EVENT = "home_player_playback"
# A tick normally comes every few seconds. A gap this long means the box was
# asleep or the backend stalled; the night update wakes the box around 03:00,
# and nothing may be restored then, so the run ends where it stands.
SLEPT_AFTER_S = 300


class Kind(StrEnum):
    FILM = "film"
    GAME = "game"


class EveningConfig(BaseModel):
    enabled: bool = True
    start: time = time(19, 0)
    end: time = time(5, 0)
    film: str = "scene.home_player_film"
    pause: str = "scene.home_player_paus"
    goodnight: str = "script.home_player_godnatt"
    pause_delay_s: float = 2
    end_grace_s: float = 60
    fade_s: float = 4
    silent_s: float = 120
    kinds: list[Kind] = [Kind.FILM, Kind.GAME]


# Run states.
IDLE = "idle"
DIMMED = "dimmed"
PAUSED = "paused"
ENDING = "ending"
HANDS_OFF = "hands_off"


class EveningLights:
    def __init__(
        self,
        control: HomeControl,
        config: EveningConfig,
        clock: Callable[[], datetime],
        off_until: Callable[[], datetime | None],
        set_off_until: Callable[[datetime | None], None],
    ) -> None:
        self._control = control
        self._config = config
        self._clock = clock
        self._off_until = off_until
        self._set_off_until = set_off_until
        # One event at a time: a report arriving while the snapshot is in
        # flight must not start a second run.
        self._lock = asyncio.Lock()

        self._run = IDLE
        # Every session ever heard of. A session is judged once, when it is
        # first seen; after that it can never become a start.
        self._seen: set[str] = set()
        # Sessions still going: kind, last report and the state last published.
        self._kind: dict[str, Kind] = {}
        self._last_seen: dict[str, datetime] = {}
        self._published: dict[str, str] = {}
        # Sessions that belong to the current run.
        self._run_sessions: set[str] = set()
        # Run sessions ended only by silence. A network blip is not the end
        # of a film, so one that reports again may rejoin its run.
        self._silenced: set[str] = set()
        self._last_tick: datetime | None = None
        self._paused_since: datetime | None = None
        self._grace_until: datetime | None = None
        # The end-of-run restore already failed once; one more try, then the
        # room is left as it is rather than retried all night.
        self._restore_failed = False

    # --- what the outside asks -------------------------------------------

    def in_window(self, now: datetime | None = None) -> bool:
        t = (now or self._clock()).time()
        start, end = self._config.start, self._config.end
        if start <= end:
            return start <= t < end
        # The usual case: the window crosses midnight.
        return start <= t or t < end

    def following(self, now: datetime | None = None) -> bool:
        if not self._config.enabled:
            return False
        off = self._off_until()
        return off is None or (now or self._clock()) >= off

    def status(self) -> dict:
        now = self._clock()
        return {
            "in_window": self.in_window(now),
            "following": self.following(now),
            "start": self._config.start.strftime("%H:%M"),
            "end": self._config.end.strftime("%H:%M"),
            "run": self._run,
        }

    # --- events -------------------------------------------------------------

    async def playing(
        self, session: str, kind: Kind, paused: bool, started: bool = True
    ) -> None:
        """A session's report. `started` says the report is the session's own
        start; a session first heard of any other way (the backend restarted
        mid-film) began at an unknown time, so it never starts or joins a run.
        Game streams are only ever heard of at their start."""
        async with self._lock:
            now = self._clock()
            new = session not in self._seen
            self._seen.add(session)
            self._kind[session] = kind
            self._last_seen[session] = now
            await self._publish(session, kind, "paused" if paused else "playing", now)
            if not self._config.enabled:
                return

            if new:
                if started:
                    await self._new_session(session, kind, paused, now)
            elif session in self._silenced:
                if not paused:
                    self._silenced.discard(session)
                    await self._join(session, paused, now)
            elif session in self._run_sessions:
                await self._run_report(paused, now)
            # A known session outside the run was judged "not a start" already.

    async def ended(self, session: str) -> None:
        async with self._lock:
            await self._ended(session, self._clock())

    async def touched(self) -> None:
        async with self._lock:
            if self._run in (DIMMED, PAUSED, ENDING):
                # Someone chose the lights by hand; the film must not undo it.
                # A grace period already running keeps running.
                self._run = HANDS_OFF
                self._paused_since = None

    async def set_following(self, on: bool) -> None:
        async with self._lock:
            if on:
                # Never dims a film already playing: its session was judged
                # when it was first seen.
                self._set_off_until(None)
                return
            now = self._clock()
            off = datetime.combine(now.date(), self._config.end)
            if off <= now:
                off += timedelta(days=1)
            self._set_off_until(off)
            if self._run in (DIMMED, PAUSED, ENDING):
                await self._restore()
            # Hands off: the run ends, but the lights stay as someone set them.
            self._go_idle()

    async def end_run(self) -> None:
        """End any run and leave the lights as they are (the box goes to sleep)."""
        async with self._lock:
            await self._end_run_quietly(self._clock())

    async def goodnight(self) -> None:
        async with self._lock:
            # The run ends either way; nothing is restored over Godnatt.
            self._go_idle()
            await self._control.run_mood(self._config.goodnight, 0)

    async def tick(self) -> None:
        async with self._lock:
            now = self._clock()
            last, self._last_tick = self._last_tick, now
            if last is not None and (now - last).total_seconds() > SLEPT_AFTER_S:
                await self._end_run_quietly(now)
            # A film that stopped reporting has gone (crash, reboot). A game
            # stream reports only start and end, so it never goes silent.
            silent = [
                s
                for s, k in self._kind.items()
                if k == Kind.FILM
                and (now - self._last_seen[s]).total_seconds() >= self._config.silent_s
            ]
            for s in silent:
                await self._ended(s, now, silenced=True)
            if not self._config.enabled:
                return
            if self._run != IDLE and not self.in_window(now):
                # The night is over. A run still going now is stale (a game
                # whose end was never heard) or a very late film; either way the
                # lights stay as they are, since a restore would light the room
                # in the morning.
                self._go_idle()
                return

            if (
                self._run == DIMMED
                and self._paused_since is not None
                and (now - self._paused_since).total_seconds()
                >= self._config.pause_delay_s
            ):
                # Paused long enough not to be a seek or a quick skip.
                self._paused_since = None
                self._run = PAUSED
                await self._mood(self._config.pause)
            elif (
                self._run in (ENDING, HANDS_OFF)
                and self._grace_until is not None
                and now >= self._grace_until
            ):
                if self._run == ENDING and not await self._restore():
                    if not self._restore_failed:
                        # Home Assistant blinked: the next tick tries again.
                        self._restore_failed = True
                        return
                    log.warning("evening lights: restore failed twice, giving up")
                self._go_idle()

    # --- the rules ----------------------------------------------------------

    async def _new_session(
        self, session: str, kind: Kind, paused: bool, now: datetime
    ) -> None:
        if paused or kind not in self._config.kinds:
            return
        if self._run == IDLE:
            if not (self.following(now) and self.in_window(now)):
                return
            try:
                await self._control.snapshot(SNAPSHOT, of_mood=self._config.film)
            except HomeControlError:
                # Nothing saved means nothing to restore: leave the room alone.
                log.warning("evening lights: snapshot failed, not dimming", exc_info=True)
                return
            self._run_sessions.add(session)
            self._run = DIMMED
            await self._mood(self._config.film)
        else:
            await self._join(session, paused, now)

    async def _join(self, session: str, paused: bool, now: datetime) -> None:
        if not self.in_window(now):
            # The next tick ends this run without a restore; dimming now would
            # leave the room dark into the morning.
            return
        if self._run == ENDING:
            # The next episode or another film within the grace period: the
            # same run, so no new snapshot.
            self._run_sessions.add(session)
            self._grace_until = None
            self._restore_failed = False
            self._run = DIMMED
            await self._mood(self._config.film)
        elif self._run == HANDS_OFF:
            # Still the same run; keep it from ending, but touch nothing.
            self._run_sessions.add(session)
            self._grace_until = None
        else:
            # A second session alongside a run already dimmed or paused.
            self._run_sessions.add(session)
            await self._run_report(paused, now)

    async def _run_report(self, paused: bool, now: datetime) -> None:
        if self._run == DIMMED:
            if paused:
                if self._paused_since is None:
                    self._paused_since = now
            else:
                self._paused_since = None
        elif self._run == PAUSED and not paused:
            self._run = DIMMED
            await self._mood(self._config.film)

    async def _ended(self, session: str, now: datetime, silenced: bool = False) -> None:
        kind = self._kind.pop(session, None)
        self._last_seen.pop(session, None)
        await self._publish(session, kind, "stopped", now)
        self._published.pop(session, None)
        if session not in self._run_sessions:
            return
        self._run_sessions.discard(session)
        if silenced:
            self._silenced.add(session)
        if self._run_sessions or not self._config.enabled:
            return
        self._grace_until = now + timedelta(seconds=self._config.end_grace_s)
        self._paused_since = None
        if self._run in (DIMMED, PAUSED):
            self._run = ENDING

    async def _end_run_quietly(self, now: datetime) -> None:
        # The run's sessions are over too (the box sleeps or slept): say so,
        # and forget them. They stay in _seen, so they never start a run.
        for session in list(self._run_sessions):
            kind = self._kind.pop(session, None)
            self._last_seen.pop(session, None)
            await self._publish(session, kind, "stopped", now)
            self._published.pop(session, None)
        self._go_idle()

    def _go_idle(self) -> None:
        self._run = IDLE
        self._run_sessions.clear()
        self._silenced.clear()
        self._paused_since = None
        self._grace_until = None
        self._restore_failed = False

    # --- talking to the house ----------------------------------------------

    async def _mood(self, mood: str) -> None:
        try:
            await self._control.run_mood(mood, self._config.fade_s)
        except HomeControlError:
            log.warning("evening lights: could not run %s", mood, exc_info=True)

    async def _restore(self) -> bool:
        try:
            await self._control.restore(SNAPSHOT, self._config.fade_s)
        except HomeControlError:
            log.warning("evening lights: could not restore the room", exc_info=True)
            return False
        return True

    async def _publish(
        self, session: str, kind: Kind | None, state: str, now: datetime
    ) -> None:
        # Only changes are published; a stopped session that was never heard
        # playing has nothing to announce.
        before = self._published.get(session)
        if before == state or (state == "stopped" and before is None):
            return
        self._published[session] = state
        data = {
            "state": state,
            "kind": str(kind) if kind else None,
            "in_window": self.in_window(now),
            "following": self.following(now),
        }
        try:
            await self._control.publish(PUBLISH_EVENT, data)
        except HomeControlError:
            log.warning("evening lights: could not publish playback", exc_info=True)
