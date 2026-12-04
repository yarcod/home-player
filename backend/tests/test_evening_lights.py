"""Evening lighting rules, against a fake house and a fake clock."""

from datetime import datetime, time, timedelta

import pytest

from home_player.evening_lights import EveningConfig, EveningLights, Kind
from home_player.home_control import HomeControlError

FILM = "scene.home_player_film"
PAUS = "scene.home_player_paus"
GODNATT = "script.home_player_godnatt"
SNAP = "home_player_before_film"


class FakeControl:
    """Records what the rules ask of the house; can be told to fail."""

    def __init__(self) -> None:
        self.calls: list[tuple] = []
        self.failing: set[str] = set()

    def _call(self, name: str, *args) -> None:
        self.calls.append((name, *args))
        if name in self.failing:
            raise HomeControlError(f"{name} failed")

    async def run_mood(self, mood_id: str, fade_s: float = 0) -> None:
        self._call("run_mood", mood_id, fade_s)

    async def snapshot(self, name: str, of_mood: str) -> None:
        self._call("snapshot", name, of_mood)

    async def restore(self, name: str, fade_s: float = 0) -> None:
        self._call("restore", name, fade_s)

    async def publish(self, event: str, data: dict) -> None:
        self._call("publish", event, data)

    def light_calls(self) -> list[tuple]:
        return [c for c in self.calls if c[0] != "publish"]

    def publishes(self) -> list[dict]:
        return [c[2] for c in self.calls if c[0] == "publish"]


class Clock:
    def __init__(self, at: datetime) -> None:
        self.now = at

    def __call__(self) -> datetime:
        return self.now

    def advance(self, seconds: float) -> None:
        self.now += timedelta(seconds=seconds)


class Store:
    def __init__(self) -> None:
        self.value: datetime | None = None

    def get(self) -> datetime | None:
        return self.value

    def set(self, value: datetime | None) -> None:
        self.value = value


def evening(hour: int = 20, minute: int = 0) -> datetime:
    return datetime(2026, 12, 4, hour, minute)


def make(at: datetime | None = None, **config):
    control = FakeControl()
    clock = Clock(at or evening())
    store = Store()
    lights = EveningLights(
        control, EveningConfig(**config), clock, store.get, store.set
    )
    return lights, control, clock, store


START = [("snapshot", SNAP, FILM), ("run_mood", FILM, 4)]


async def run_ticks(lights, clock, seconds: float, every: float = 5) -> None:
    """Time passing with the backend awake: a tick every few seconds."""
    for _ in range(int(seconds / every)):
        clock.advance(every)
        await lights.tick()


async def test_film_after_seven_snapshots_then_dims():
    lights, control, _, _ = make(evening(19, 5))
    await lights.playing("s1", Kind.FILM, paused=False)
    assert control.light_calls() == START
    assert lights.status()["run"] == "dimmed"


async def test_film_before_seven_is_left_alone():
    lights, control, _, _ = make(evening(18, 30))
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.tick()
    assert control.light_calls() == []
    assert lights.status()["run"] == "idle"


async def test_film_started_before_seven_never_dims_on_resume_after():
    lights, control, clock, _ = make(evening(18, 55))
    await lights.playing("s1", Kind.FILM, paused=False)
    clock.now = evening(19, 5)
    await lights.playing("s1", Kind.FILM, paused=True)
    await lights.tick()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.tick()
    assert control.light_calls() == []
    assert lights.status()["run"] == "idle"


async def test_window_crosses_midnight():
    lights, _, _, _ = make()
    assert lights.in_window(datetime(2026, 12, 4, 23, 30))
    assert lights.in_window(datetime(2026, 12, 5, 4, 59))
    assert not lights.in_window(datetime(2026, 12, 5, 5, 0))
    assert lights.in_window(datetime(2026, 12, 4, 19, 0))
    assert not lights.in_window(datetime(2026, 12, 4, 18, 59))


async def test_short_pause_does_not_flash():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s1", Kind.FILM, paused=True)
    clock.advance(1.5)
    await lights.tick()
    await lights.playing("s1", Kind.FILM, paused=False)
    clock.advance(5)
    await lights.tick()
    assert control.light_calls() == START
    assert lights.status()["run"] == "dimmed"


async def test_pause_raises_then_resume_dims():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s1", Kind.FILM, paused=True)
    clock.advance(2)
    await lights.tick()
    assert lights.status()["run"] == "paused"
    await lights.playing("s1", Kind.FILM, paused=False)
    assert control.light_calls() == START + [
        ("run_mood", PAUS, 4),
        ("run_mood", FILM, 4),
    ]
    assert lights.status()["run"] == "dimmed"


async def test_end_waits_for_grace_then_restores():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    assert lights.status()["run"] == "ending"
    clock.advance(59)
    await lights.tick()
    assert control.light_calls() == START
    clock.advance(1)
    await lights.tick()
    assert control.light_calls() == START + [("restore", SNAP, 4)]
    assert lights.status()["run"] == "idle"


async def test_next_episode_within_grace_keeps_the_run():
    lights, control, clock, _ = make()
    await lights.playing("ep1", Kind.FILM, paused=False)
    await lights.ended("ep1")
    clock.advance(10)
    await lights.playing("ep2", Kind.FILM, paused=False)
    assert lights.status()["run"] == "dimmed"
    # The old grace period would have run out long ago.
    for _ in range(12):
        clock.advance(10)
        await lights.playing("ep2", Kind.FILM, paused=False)
        await lights.tick()
    assert lights.status()["run"] == "dimmed"
    await lights.ended("ep2")
    clock.advance(60)
    await lights.tick()
    calls = control.light_calls()
    assert [c[0] for c in calls].count("snapshot") == 1
    assert [c[0] for c in calls].count("restore") == 1
    assert calls[-1] == ("restore", SNAP, 4)


async def test_game_after_film_within_grace_is_same_run():
    lights, control, clock, _ = make(evening(23, 50))
    await lights.playing("film", Kind.FILM, paused=False)
    await lights.ended("film")
    # Past midnight and the window is not rechecked; the run simply goes on.
    clock.advance(30)
    await lights.playing("game", Kind.GAME, paused=False)
    assert lights.status()["run"] == "dimmed"
    await run_ticks(lights, clock, 3600)
    await lights.ended("game")
    clock.advance(60)
    await lights.tick()
    assert control.light_calls() == START + [
        ("run_mood", FILM, 4),
        ("restore", SNAP, 4),
    ]


async def test_game_stream_dims_and_restores():
    lights, control, clock, _ = make()
    await lights.playing("g1", Kind.GAME, paused=False)
    assert lights.status()["run"] == "dimmed"
    # A game never reports again until it ends; it must not go silent.
    await run_ticks(lights, clock, 4 * 3600)
    assert lights.status()["run"] == "dimmed"
    await lights.ended("g1")
    clock.advance(60)
    await lights.tick()
    assert control.light_calls() == START + [("restore", SNAP, 4)]
    assert lights.status()["run"] == "idle"


async def test_silent_film_session_ends():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    clock.advance(119)
    await lights.tick()
    assert lights.status()["run"] == "dimmed"
    clock.advance(1)
    await lights.tick()
    assert lights.status()["run"] == "ending"
    assert control.publishes()[-1]["state"] == "stopped"
    clock.advance(60)
    await lights.tick()
    assert control.light_calls() == START + [("restore", SNAP, 4)]


async def test_touched_means_hands_off_and_no_restore():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.touched()
    assert lights.status()["run"] == "hands_off"
    await lights.playing("s1", Kind.FILM, paused=True)
    clock.advance(10)
    await lights.tick()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    clock.advance(59)
    await lights.tick()
    assert lights.status()["run"] == "hands_off"
    clock.advance(1)
    await lights.tick()
    assert lights.status()["run"] == "idle"
    assert control.light_calls() == START


async def test_turning_off_mid_film_restores_now():
    lights, control, _, store = make(evening(21, 0))
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.set_following(False)
    assert control.light_calls() == START + [("restore", SNAP, 4)]
    assert lights.status()["run"] == "idle"
    assert lights.status()["following"] is False
    assert store.value == datetime(2026, 12, 5, 5, 0)
    # The film plays on; nothing dims it again.
    await lights.playing("s1", Kind.FILM, paused=True)
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s2", Kind.FILM, paused=False)
    assert control.light_calls() == START + [("restore", SNAP, 4)]


async def test_turning_off_in_afternoon_covers_tonight():
    lights, control, clock, store = make(evening(14, 0))
    await lights.set_following(False)
    assert store.value == datetime(2026, 12, 5, 5, 0)
    clock.now = evening(20, 0)
    assert lights.status()["following"] is False
    await lights.playing("s1", Kind.FILM, paused=False)
    assert control.light_calls() == []
    # The next morning it is on again by itself.
    clock.now = datetime(2026, 12, 5, 19, 30)
    assert lights.status()["following"] is True
    await lights.playing("s2", Kind.FILM, paused=False)
    assert control.light_calls() == START


async def test_turning_on_mid_film_does_not_dim():
    lights, control, _, store = make()
    await lights.set_following(False)
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.set_following(True)
    assert store.value is None
    assert lights.status()["following"] is True
    await lights.playing("s1", Kind.FILM, paused=True)
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.tick()
    assert control.light_calls() == []
    assert lights.status()["run"] == "idle"


async def test_snapshot_failure_never_dims():
    lights, control, clock, _ = make()
    control.failing.add("snapshot")
    await lights.playing("s1", Kind.FILM, paused=False)
    assert control.light_calls() == [("snapshot", SNAP, FILM)]
    assert lights.status()["run"] == "idle"
    # HA is back, but this film was not a start in a run; it stays alone.
    control.failing.clear()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    clock.advance(120)
    await lights.tick()
    assert control.light_calls() == [("snapshot", SNAP, FILM)]


async def test_goodnight_runs_script_and_never_restores():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.goodnight()
    assert lights.status()["run"] == "idle"
    await lights.ended("s1")
    clock.advance(120)
    await lights.tick()
    assert control.light_calls() == START + [("run_mood", GODNATT, 0)]


async def test_goodnight_raises_when_house_fails_and_still_ends_run():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    control.failing.add("run_mood")
    with pytest.raises(HomeControlError):
        await lights.goodnight()
    assert lights.status()["run"] == "idle"
    await lights.ended("s1")
    clock.advance(120)
    await lights.tick()
    assert [c[0] for c in control.light_calls()].count("restore") == 0


async def test_disabled_only_publishes():
    lights, control, clock, _ = make(enabled=False)
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s1", Kind.FILM, paused=True)
    clock.advance(10)
    await lights.tick()
    await lights.ended("s1")
    clock.advance(120)
    await lights.tick()
    assert control.light_calls() == []
    assert [p["state"] for p in control.publishes()] == ["playing", "paused", "stopped"]
    assert control.publishes()[0] == {
        "state": "playing",
        "kind": "film",
        "in_window": True,
        "following": False,
    }
    assert lights.status()["following"] is False
    assert lights.status()["run"] == "idle"


async def test_paused_long_stays_paused():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.playing("s1", Kind.FILM, paused=True)
    # The player keeps reporting every 10 s while paused.
    for _ in range(90):
        clock.advance(10)
        await lights.playing("s1", Kind.FILM, paused=True)
        await lights.tick()
    assert lights.status()["run"] == "paused"
    assert control.light_calls() == START + [("run_mood", PAUS, 4)]


async def test_publish_failure_is_only_logged():
    lights, control, _, _ = make()
    control.failing.add("publish")
    await lights.playing("s1", Kind.FILM, paused=False)
    assert lights.status()["run"] == "dimmed"


async def test_restore_failure_retries_once_then_goes_idle():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    control.failing.add("restore")
    clock.advance(60)
    await lights.tick()
    assert lights.status()["run"] == "ending"
    clock.advance(1)
    await lights.tick()
    assert lights.status()["run"] == "idle"
    assert [c for c in control.light_calls() if c[0] == "restore"] == [("restore", SNAP, 4)] * 2
    await run_ticks(lights, clock, 20)
    assert [c for c in control.light_calls() if c[0] == "restore"] == [("restore", SNAP, 4)] * 2


async def test_restore_that_fails_once_is_retried_on_the_next_tick():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    control.failing.add("restore")
    clock.advance(60)
    await lights.tick()
    control.failing.clear()
    clock.advance(1)
    await lights.tick()
    assert control.light_calls() == START + [("restore", SNAP, 4)] * 2
    assert lights.status()["run"] == "idle"


async def test_game_not_counted_when_kinds_exclude_it():
    lights, control, _, _ = make(kinds=[Kind.FILM])
    await lights.playing("g1", Kind.GAME, paused=False)
    assert control.light_calls() == []


async def test_session_first_seen_paused_is_not_a_start():
    lights, control, _, _ = make()
    await lights.playing("s1", Kind.FILM, paused=True)
    await lights.playing("s1", Kind.FILM, paused=False)
    assert control.light_calls() == []


async def test_status_shape():
    lights, _, _, _ = make(start=time(19, 30))
    assert lights.status() == {
        "in_window": True,
        "following": True,
        "start": "19:30",
        "end": "05:00",
        "run": "idle",
    }


async def test_end_run_never_restores():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.end_run()
    assert lights.status()["run"] == "idle"
    assert control.publishes()[-1]["state"] == "stopped"
    # The film's session never starts a run again, and nothing restores later.
    await lights.playing("s1", Kind.FILM, paused=False)
    await run_ticks(lights, clock, 300)
    assert control.light_calls() == START
    assert lights.status()["run"] == "idle"


async def test_end_run_when_idle_does_nothing():
    lights, control, _, _ = make()
    await lights.end_run()
    assert control.calls == []


async def test_wake_after_sleep_never_restores():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.tick()
    assert lights.status()["run"] == "dimmed"
    # The box slept; the night update wakes it two hours later.
    clock.advance(2 * 3600)
    await lights.tick()
    assert lights.status()["run"] == "idle"
    await run_ticks(lights, clock, 300)
    assert control.light_calls() == START


async def test_stale_game_run_ends_at_window_close_without_restore():
    lights, control, clock, _ = make(evening(22, 0))
    await lights.playing("g1", Kind.GAME, paused=False)
    # The stream's end is never heard; the backend keeps ticking all night.
    await run_ticks(lights, clock, 7 * 3600 - 5, every=60)
    assert clock.now < datetime(2026, 12, 5, 5, 0)
    assert lights.status()["run"] == "dimmed"
    await run_ticks(lights, clock, 60)
    assert lights.status()["run"] == "idle"
    assert control.light_calls() == START


async def test_film_after_stale_run_snapshots_fresh():
    lights, control, clock, _ = make(evening(22, 0))
    await lights.playing("g1", Kind.GAME, paused=False)
    await run_ticks(lights, clock, 8 * 3600, every=60)
    assert lights.status()["run"] == "idle"
    clock.now = datetime(2026, 12, 5, 20, 0)
    await lights.tick()
    await lights.playing("film", Kind.FILM, paused=False)
    assert control.light_calls() == START + START
    await lights.ended("film")
    await run_ticks(lights, clock, 60)
    assert control.light_calls() == START + START + [("restore", SNAP, 4)]


async def test_next_episode_after_window_close_does_not_dim():
    lights, control, clock, _ = make(datetime(2026, 12, 5, 4, 59, 30))
    await lights.playing("ep1", Kind.FILM, paused=False)
    await lights.ended("ep1")
    clock.advance(40)
    await lights.playing("ep2", Kind.FILM, paused=False)
    await lights.tick()
    assert lights.status()["run"] == "idle"
    assert control.light_calls() == START


async def test_silent_session_that_returns_rejoins():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    # A network blip: no reports for two minutes.
    await run_ticks(lights, clock, 120)
    assert lights.status()["run"] == "ending"
    clock.advance(5)
    await lights.playing("s1", Kind.FILM, paused=False)
    assert lights.status()["run"] == "dimmed"
    await run_ticks(lights, clock, 120, every=10)
    assert control.light_calls() == START + [("run_mood", FILM, 4)]
    await lights.ended("s1")
    await run_ticks(lights, clock, 60)
    assert control.light_calls() == START + [
        ("run_mood", FILM, 4),
        ("restore", SNAP, 4),
    ]


async def test_touched_while_ending_keeps_grace_and_never_restores():
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.ended("s1")
    clock.advance(30)
    await lights.touched()
    assert lights.status()["run"] == "hands_off"
    clock.advance(29)
    await lights.tick()
    assert lights.status()["run"] == "hands_off"
    clock.advance(1)
    await lights.tick()
    assert lights.status()["run"] == "idle"
    assert control.light_calls() == START


async def test_turning_off_in_hands_off_does_not_restore():
    lights, control, _, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False)
    await lights.touched()
    await lights.set_following(False)
    assert lights.status()["run"] == "idle"
    assert control.light_calls() == START


async def test_film_mood_failure_still_dims_and_restores_later():
    lights, control, clock, _ = make()
    control.failing.add("run_mood")
    await lights.playing("s1", Kind.FILM, paused=False)
    assert lights.status()["run"] == "dimmed"
    control.failing.clear()
    await lights.ended("s1")
    await run_ticks(lights, clock, 60)
    assert control.light_calls() == START + [("restore", SNAP, 4)]


async def test_first_seen_progress_is_not_a_start():
    # A backend restarted mid-film hears progress first: never guess it began
    # tonight, and never snapshot a room that may already be dim.
    lights, control, clock, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False, started=False)
    await lights.playing("s1", Kind.FILM, paused=True, started=False)
    await run_ticks(lights, clock, 10)
    await lights.playing("s1", Kind.FILM, paused=False, started=False)
    assert control.light_calls() == []
    assert lights.status()["run"] == "idle"


async def test_first_seen_progress_does_not_join_a_run_in_grace():
    lights, control, clock, _ = make()
    await lights.playing("ep1", Kind.FILM, paused=False)
    await lights.ended("ep1")
    await lights.playing("ep2", Kind.FILM, paused=False, started=False)
    await run_ticks(lights, clock, 65)
    assert control.light_calls() == START + [("restore", SNAP, 4)]


async def test_explicit_start_dims():
    lights, control, _, _ = make()
    await lights.playing("s1", Kind.FILM, paused=False, started=True)
    assert control.light_calls() == START
