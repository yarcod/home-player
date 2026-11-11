"""Follow a streamed game's phase on the gaming PC, for the TV's transitions.

game-sync's `GET /playing` says whether the game it launched is `starting`, on
screen (`on_screen`) or has `ended`. While this box streams a game (from its
launch until the stream ends) that is polled here, about twice a second, and
each change for that game is broadcast as
`{"type": "game_state", "item_id", "phase"}`. Another game, or none, is `idle`
for the one being streamed. A failed poll says nothing: the web UI then keeps
to its own timing.
"""
from __future__ import annotations

import asyncio
import contextlib
import logging
import time
from typing import Awaitable, Callable

logger = logging.getLogger(__name__)

PREFIX = "gamesync:"
IDLE = "idle"


class GameStateRelay:
    def __init__(
        self,
        provider: Callable[[], object | None],
        broadcast: Callable[[dict], Awaitable[None]],
        *,
        interval: float = 0.5,
        give_up_after: float = 600.0,
        is_live: Callable[[], bool] = lambda: False,
        clock: Callable[[], float] = time.monotonic,
    ):
        # Looked up on each poll: the registry is set up after the app is made.
        self._provider = provider
        self._broadcast = broadcast
        self._interval = interval
        # A launch can wait on waking and resizing for minutes, but one whose
        # stream never came up is not followed for ever.
        self._give_up_after = give_up_after
        self._is_live = is_live
        self._clock = clock
        self._item_id: str | None = None
        self._last: str | None = None
        self._since = 0.0
        self._task: asyncio.Task | None = None
        self._failing = False

    @property
    def following(self) -> str | None:
        return self._item_id

    def follow(self, item_id: str) -> None:
        """Follow `item_id` from now on, saying its current phase afresh."""
        if not item_id.startswith(PREFIX) or self._provider() is None:
            return
        self._item_id = item_id
        self._last = None
        self._since = self._clock()
        if self._task is None or self._task.done():
            self._task = asyncio.create_task(self._run())

    def stop(self, item_id: str | None = None) -> None:
        """Stop following (only `item_id`, if given)."""
        if item_id is not None and item_id != self._item_id:
            return
        self._item_id = None
        self._last = None
        if self._task is not None:
            self._task.cancel()
            self._task = None

    async def aclose(self) -> None:
        task = self._task
        self.stop()
        if task is not None:
            with contextlib.suppress(asyncio.CancelledError):
                await task

    async def tick(self) -> None:
        item_id = self._item_id
        provider = self._provider()
        if item_id is None or provider is None or not hasattr(provider, "playing"):
            return
        try:
            answer = await provider.playing()
            game_id = answer.get("game_id")
            phase = answer.get("phase") if game_id == item_id[len(PREFIX):] else IDLE
        except Exception as exc:
            # The PC being off or waking is normal; say so once per outage.
            if not self._failing:
                logger.info("game-sync /playing unavailable: %s", exc)
            self._failing = True
            return
        self._failing = False
        if not isinstance(phase, str) or phase == self._last or item_id != self._item_id:
            return
        self._last = phase
        await self._broadcast({"type": "game_state", "item_id": item_id, "phase": phase})

    async def _run(self) -> None:
        while self._item_id is not None:
            if not self._is_live() and self._clock() - self._since > self._give_up_after:
                self._item_id = None
                self._last = None
                break
            await self.tick()
            await asyncio.sleep(self._interval)
        if self._task is asyncio.current_task():
            self._task = None
