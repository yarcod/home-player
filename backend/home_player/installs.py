"""Relay game-sync install progress to clients over the existing WebSocket.

game-sync is HTTP-only by design, so somebody has to poll it. Doing that here
rather than in every client means one poller instead of N, and lets the
message land on the socket clients already hold open.

The message is shaped like `launch_session` on purpose: the web client then
keeps one handling pattern for "a long operation is progressing" instead of
two that drift apart.
"""
from __future__ import annotations

import asyncio
import logging

logger = logging.getLogger(__name__)

# States where the job still has work ahead of it.
_RUNNING = ("queued", "downloading", "verifying")


class InstallRelay:
    def __init__(self, provider, broadcast, interval: float = 2.0, on_lifecycle=None):
        self._provider = provider
        self._broadcast = broadcast
        # Called when a job appears or ends: that changes which games are in the
        # row and whether they can be played, which shouldn't wait for a poll.
        self._on_lifecycle = on_lifecycle
        self._interval = interval
        # Last payload broadcast per job, so an unchanged poll stays silent.
        self._seen: dict[str, dict] = {}
        # Polling every couple of seconds, so an outage is logged when it
        # starts rather than on every tick.
        self._failing = False

    async def tick(self) -> None:
        try:
            jobs = await self._provider.list_jobs()
        except Exception as exc:
            # The worker being down is expected — keep polling rather than
            # ending the relay and losing progress for the rest of the session.
            if not self._failing:
                logger.warning("install poll failed: %s", exc)
            self._failing = True
            return
        self._failing = False

        live_ids = set()
        for job in jobs:
            job_id = job.get("job_id")
            if not job_id:
                continue
            state = job.get("state")
            if state in _RUNNING:
                live_ids.add(job_id)
            elif job_id not in self._seen:
                # A job that was already finished before we ever saw it is
                # history, not news.
                continue

            if self._seen.get(job_id) == job:
                continue
            lifecycle = job_id not in self._seen or state not in _RUNNING
            self._seen[job_id] = job

            await self._broadcast({
                "type": "install_job",
                "item_id": f"gamesync:{job.get('game_id')}",
                **job,
            })
            if lifecycle and self._on_lifecycle is not None:
                await self._on_lifecycle()

        # Forget finished jobs once announced, so the map cannot grow without
        # bound over a long-running session.
        for job_id in list(self._seen):
            if job_id not in live_ids:
                self._seen.pop(job_id, None)

    async def run(self) -> None:
        while True:
            await self.tick()
            await asyncio.sleep(self._interval)
