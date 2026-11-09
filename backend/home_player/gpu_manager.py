"""Client for the gpu-manager daemon: claims out, state documents in."""

from __future__ import annotations

import asyncio
import json
import logging

import httpx

logger = logging.getLogger(__name__)


# How long the event stream may say nothing before it is presumed dead. The
# daemon publishes every couple of seconds, and a reconnect replays the current
# state, so being wrong about a quiet stream costs nothing.
EVENT_SILENCE_S = 30.0


class GpuManagerClient:
    def __init__(
        self,
        url: str,
        client: httpx.AsyncClient | None = None,
        event_silence: float = EVENT_SILENCE_S,
    ) -> None:
        self._client = client or httpx.AsyncClient(base_url=url, timeout=10)
        self._event_silence = event_silence
        self.state: dict | None = None
        self._subscribers: set[asyncio.Queue] = set()

    async def get_state(self) -> dict:
        resp = await self._client.get("/v1/state")
        resp.raise_for_status()
        return resp.json()

    async def put_claim(
        self, vm: str, profile: str, tier: str = "game", preempt_active: bool = False
    ) -> dict:
        resp = await self._client.put(
            f"/v1/claims/{vm}",
            json={"profile": profile, "tier": tier, "preempt_active": preempt_active},
        )
        resp.raise_for_status()
        return resp.json()

    async def delete_claim(self, vm: str) -> None:
        resp = await self._client.delete(f"/v1/claims/{vm}")
        resp.raise_for_status()

    def subscribe(self) -> asyncio.Queue:
        q: asyncio.Queue = asyncio.Queue(maxsize=64)
        self._subscribers.add(q)
        return q

    def unsubscribe(self, q: asyncio.Queue) -> None:
        self._subscribers.discard(q)

    def _publish(self, doc: dict) -> None:
        self.state = doc
        for q in self._subscribers:
            try:
                q.put_nowait(doc)
            except asyncio.QueueFull:  # slow consumer resyncs from the next doc
                pass

    async def watch_events(self) -> None:
        while True:
            try:
                # A read timeout, because a box that slept wakes to a socket
                # that still looks open but which the daemon has long dropped.
                timeout = httpx.Timeout(10.0, read=self._event_silence)
                async with self._client.stream("GET", "/v1/events", timeout=timeout) as resp:
                    async for line in resp.aiter_lines():
                        if line.startswith("data: "):
                            try:
                                doc = json.loads(line[len("data: ") :])
                            except json.JSONDecodeError:
                                # One corrupt frame shouldn't drop the whole
                                # connection - log and wait for the next line.
                                logger.warning("gpu-manager sent malformed event data: %r", line)
                                continue
                            self._publish(doc)
                            # Yield so subscribers run even when the transport
                            # never suspends (e.g. in-memory test transports).
                            await asyncio.sleep(0)
            except asyncio.CancelledError:
                raise
            except Exception as exc:  # noqa: BLE001 - reconnect on any transport error
                logger.warning("gpu-manager event stream lost: %r; reconnecting", exc)
                await asyncio.sleep(5)
            else:
                # Stream ended cleanly (graceful daemon restart); back off before reconnecting
                logger.debug("gpu-manager event stream ended; reconnecting")
                await asyncio.sleep(5)

    async def aclose(self) -> None:
        await self._client.aclose()
