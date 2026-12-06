"""Download progress for incoming titles, and the watchers that keep it live.

Radarr and Sonarr each keep a queue of what they are fetching. Their calendar
says a film is due; only the queue says it is 75 % down, or finished and stuck
waiting for someone to import it by hand. Progress is keyed by the same
identity the upcoming composer merges on (`tmdb:…` / `tvdb:…`), so it finds
its card whichever source the card was built from.

`DownloadWatcher` polls the queues often and broadcasts a snapshot when it
changes. A title joining or leaving a queue is the moment the rows go stale
(a grab, or an import landing in Jellyfin), so that also triggers a re-poll
instead of waiting out the providers' long intervals.

`WakeWatcher` exists because the backend runs on the TV box itself: the poll
loops sleep on the monotonic clock, which stands still while the box is
suspended, so after a night asleep nothing would refresh for up to 15 minutes.
"""
from __future__ import annotations

import asyncio
import logging
import re
import time
from typing import Awaitable, Callable, Iterable

logger = logging.getLogger(__name__)

# Most to least in need of attention: a card shows the worst of its parts.
_STATE_ORDER = ("blocked", "stalled", "downloading", "importing", "queued")

_BLOCKED = {"importBlocked", "failedPending", "failed"}
_IMPORTING = {"importPending", "importing", "imported"}
_WAITING = {"queued", "delay", "paused"}
# States in which a bar is visibly moving.
_MOVING = {"downloading", "importing"}

_TIMELEFT = re.compile(r"(?:(\d+)\.)?(\d+):(\d+):(\d+)(?:\.\d+)?")


def parse_timeleft(text: str | None) -> int | None:
    """Seconds from a .NET TimeSpan string, `[d.]hh:mm:ss`."""
    if not text:
        return None
    match = _TIMELEFT.fullmatch(text)
    if not match:
        return None
    days, hours, minutes, seconds = (int(g or 0) for g in match.groups())
    return ((days * 24 + hours) * 60 + minutes) * 60 + seconds


def _state(record: dict) -> str:
    tracked = record.get("trackedDownloadState")
    if tracked in _BLOCKED or record.get("trackedDownloadStatus") == "error":
        return "blocked"
    if tracked in _IMPORTING or record.get("status") == "completed":
        return "importing"
    if record.get("status") in _WAITING:
        return "queued"
    if record.get("trackedDownloadStatus") == "warning":
        return "stalled"
    return "downloading"


def _reason(record: dict) -> str | None:
    for status in record.get("statusMessages") or []:
        for message in status.get("messages") or []:
            if message:
                return message
    return record.get("errorMessage") or None


def record_progress(record: dict) -> dict:
    size = record.get("size") or 0
    left = record.get("sizeleft") or 0
    progress = {
        "state": _state(record),
        "percent": round(100.0 * (size - left) / size, 1) if size > 0 else None,
        "seconds_left": parse_timeleft(record.get("timeleft")),
        "size": size,
        "sizeleft": left,
    }
    if progress["state"] in ("blocked", "stalled"):
        progress["reason"] = _reason(record)
    return progress


def progress_by_identity(records: Iterable[tuple[str | None, dict]]) -> dict[str, dict]:
    """Fold queue records into one progress per title.

    A season is many records; the card is one. Bytes are summed so the
    percent is of the whole, the state is the most urgent of its parts, and
    the time left is the longest, since that is when the last of it lands.
    """
    merged: dict[str, dict] = {}
    for key, record in records:
        if not key:
            continue
        part = record_progress(record)
        have = merged.get(key)
        if have is None:
            merged[key] = part
            continue
        have["size"] += part["size"]
        have["sizeleft"] += part["sizeleft"]
        if _STATE_ORDER.index(part["state"]) < _STATE_ORDER.index(have["state"]):
            have["state"] = part["state"]
            if "reason" in part:
                have["reason"] = part["reason"]
        if part["seconds_left"] is not None:
            have["seconds_left"] = max(have["seconds_left"] or 0, part["seconds_left"])
    for progress in merged.values():
        size, left = progress.pop("size"), progress.pop("sizeleft")
        progress["percent"] = round(100.0 * (size - left) / size, 1) if size > 0 else None
    return merged


Broadcast = Callable[[dict], Awaitable[None]]


class DownloadWatcher:
    def __init__(self, sources, broadcast: Broadcast,
                 on_change: Callable[[set[str]], Awaitable[None]] | None = None,
                 interval: float = 15.0, active_interval: float = 3.0) -> None:
        self.sources = list(sources)
        self._broadcast = broadcast
        self._on_change = on_change
        self._interval = interval
        self._active_interval = active_interval
        self._by_source: dict[str, dict[str, dict]] = {}
        self._failing: set[str] = set()
        self.snapshot: dict[str, dict] = {}

    async def tick(self) -> None:
        changed: set[str] = set()
        for source in self.sources:
            try:
                fresh = await source.queue_progress()
            except Exception as exc:
                # Keep what was last seen: a blip must not blank every bar.
                if source.id not in self._failing:
                    logger.warning("download queue poll failed for %s: %s", source.id, exc)
                self._failing.add(source.id)
                continue
            self._failing.discard(source.id)
            before = self._by_source.get(source.id)
            if before is not None and set(before) != set(fresh):
                changed.add(source.id)
            self._by_source[source.id] = fresh

        snapshot: dict[str, dict] = {}
        for part in self._by_source.values():
            snapshot.update(part)
        if snapshot != self.snapshot:
            self.snapshot = snapshot
            await self._broadcast({"type": "downloads", "items": snapshot})
        if changed and self._on_change is not None:
            await self._on_change(changed)

    def next_interval(self) -> float:
        """Quick while bytes are moving, so the bar moves; slow otherwise."""
        moving = any(p.get("state") in _MOVING for p in self.snapshot.values())
        return self._active_interval if moving else self._interval

    async def run(self) -> None:
        while True:
            try:
                await self.tick()
            except asyncio.CancelledError:
                raise
            except Exception:
                logger.exception("download watcher tick failed")
            await asyncio.sleep(self.next_interval())


class WakeWatcher:
    """Notice the machine coming back from suspend.

    Wall time keeps running while suspended and the monotonic clock does not,
    so a gap opening between them is the length of the sleep.
    """

    def __init__(self, on_wake: Callable[[], Awaitable[None]], *, interval: float = 10.0,
                 threshold: float = 60.0, wall=time.time, mono=time.monotonic) -> None:
        self._on_wake = on_wake
        self._interval = interval
        self._threshold = threshold
        self._wall = wall
        self._mono = mono
        self._offset = wall() - mono()

    async def tick(self) -> None:
        offset = self._wall() - self._mono()
        slept = offset - self._offset
        self._offset = offset
        if slept > self._threshold:
            logger.info("woke after %.0f s asleep; refreshing", slept)
            await self._on_wake()

    async def run(self) -> None:
        while True:
            await asyncio.sleep(self._interval)
            try:
                await self.tick()
            except asyncio.CancelledError:
                raise
            except Exception:
                logger.exception("refresh after wake failed")
