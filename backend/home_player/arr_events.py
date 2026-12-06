"""Radarr's and Sonarr's own push channel: hear of grabs and imports at once.

Both serve a SignalR hub at `/signalr/messages`, the one their web UI uses to
stay live, and it accepts the same API key as their REST API. Messages are
`{name, body}` pairs; two families matter here:

- `queue`, `queue/details`, `queue/status`: the download queue changed (a
  grab, progress, a finished download). Sonarr and Radarr also re-check their
  download client about once a minute and announce that the same way.
- `movie`, `moviefile`, `episode`, `episodefile`, `series`: something was
  imported, upgraded or deleted, which is the moment a title becomes
  watchable.

Only the plain SignalR JSON protocol is spoken: negotiate, handshake, answer
pings, read invocations. The connection goes out from the backend, so
nothing on the LAN has to reach the TV box, and waking from sleep just
reconnects.
"""
from __future__ import annotations

import asyncio
import json
import logging
from urllib.parse import urlencode
from typing import Awaitable, Callable

import httpx
import websockets

logger = logging.getLogger(__name__)

_SEP = "\x1e"
_QUEUE = {"queue", "queue/details", "queue/status"}
_LIBRARY = {"movie", "moviefile", "episode", "episodefile", "series"}

# SignalR message types.
_INVOCATION = 1
_PING = 6
_CLOSE = 7


def _ws_url(base: str) -> str:
    base = base.rstrip("/")
    for http, ws in (("https://", "wss://"), ("http://", "ws://")):
        if base.startswith(http):
            return ws + base[len(http):]
    return base


def messages(frame: str) -> list[dict]:
    """Every SignalR message in one websocket frame."""
    out = []
    for part in frame.split(_SEP):
        if not part:
            continue
        try:
            out.append(json.loads(part))
        except ValueError:
            continue
    return out


def event_names(message: dict) -> list[str]:
    if message.get("type") != _INVOCATION or message.get("target") != "receiveMessage":
        return []
    return [a["name"] for a in message.get("arguments") or []
            if isinstance(a, dict) and isinstance(a.get("name"), str)]


class ArrEvents:
    """Listen to one Radarr or Sonarr and call back after each burst.

    An import sends several messages at once (file, item, queue), so each
    kind of callback waits `settle` seconds of quiet before running.
    """

    def __init__(self, source_id: str, url: str, token: str, *,
                 on_queue: Callable[[], Awaitable[None]],
                 on_library: Callable[[], Awaitable[None]],
                 settle: float = 1.0, retry_max: float = 60.0,
                 negotiate=None, connect=None) -> None:
        self.source_id = source_id
        self._url = url.rstrip("/")
        self._token = token
        self._callbacks = {"queue": on_queue, "library": on_library}
        self._settle = settle
        self._retry_max = retry_max
        self._negotiate = negotiate or self._negotiate_http
        self._connect = connect or (lambda url, headers: websockets.connect(url, additional_headers=headers))
        self._pending: dict[str, asyncio.Task] = {}

    async def _negotiate_http(self) -> str:
        async with httpx.AsyncClient(timeout=10) as client:
            response = await client.post(f"{self._url}/signalr/messages/negotiate",
                                         params={"negotiateVersion": 1},
                                         headers={"X-Api-Key": self._token})
            response.raise_for_status()
            body = response.json()
        return body.get("connectionToken") or body["connectionId"]

    def _schedule(self, kind: str) -> None:
        task = self._pending.get(kind)
        if task is not None and not task.done():
            task.cancel()
        self._pending[kind] = asyncio.create_task(self._after_quiet(kind))

    async def _after_quiet(self, kind: str) -> None:
        await asyncio.sleep(self._settle)
        try:
            await self._callbacks[kind]()
        except Exception:
            logger.exception("%s %s refresh failed", self.source_id, kind)

    async def handle(self, ws, frame: str | bytes) -> bool:
        """Act on one frame; False when the server is closing."""
        if isinstance(frame, bytes):
            frame = frame.decode("utf-8", "replace")
        for message in messages(frame):
            kind = message.get("type")
            if kind == _PING:
                await ws.send(json.dumps({"type": _PING}) + _SEP)
            elif kind == _CLOSE:
                return False
            for name in event_names(message):
                if name in _QUEUE:
                    self._schedule("queue")
                elif name in _LIBRARY:
                    self._schedule("library")
        return True

    async def listen_once(self) -> None:
        token = await self._negotiate()
        # The key goes in a header, never the URL, so it cannot end up in a
        # log line or an exception message.
        url = f"{_ws_url(self._url)}/signalr/messages?{urlencode({'id': token})}"
        async with self._connect(url, {"X-Api-Key": self._token}) as ws:
            await ws.send(json.dumps({"protocol": "json", "version": 1}) + _SEP)
            logger.info("listening to %s events", self.source_id)
            # Whatever happened while we were not listening.
            self._schedule("queue")
            async for frame in ws:
                if not await self.handle(ws, frame):
                    return

    async def run(self) -> None:
        delay = 1.0
        while True:
            try:
                await self.listen_once()
                delay = 1.0
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                # The type only: some exceptions carry the request URL.
                logger.warning("%s event socket lost (%s); retrying in %.0f s",
                               self.source_id, type(exc).__name__, delay)
            await asyncio.sleep(delay)
            delay = min(delay * 2, self._retry_max)
