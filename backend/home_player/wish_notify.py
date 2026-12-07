"""Tell the adults of a new wish, and act on their taps.

The notification goes out through Home Assistant's `notify.*` services and
carries two buttons. The tap comes back as a `mobile_app_notification_action`
event over HA's websocket, which this backend opens (outbound, like the arr
feed). Events missed while the box sleeps are lost by design; the notification
itself opens Seerr, and every reconnect re-reads the requests.

Nothing here raises into a caller: a dead HA must not fail a wish.
"""
from __future__ import annotations

import logging
import re
from typing import Awaitable, Callable

from home_player.home_control import HomeControl

logger = logging.getLogger(__name__)

_ACTION = re.compile(r"HP_WISH_(APPROVE|DECLINE)_(\d+)")
_IMG = "https://image.tmdb.org/t/p"
_UNKNOWN_TITLE = "en titel"


class WishNotifier:
    def __init__(self, control: HomeControl, seerr, services: list[str],
                 repoll: Callable[[set[str]], Awaitable[None]]) -> None:
        self._control = control
        self._seerr = seerr
        self._services = list(services)
        self._repoll = repoll
        # What each notification said, to replace it with the outcome.
        self._titles: dict[int, tuple[str, str | None]] = {}

    async def _send(self, request_id: int, message: str, image: str | None, actions: bool) -> None:
        url = self._seerr.request_url(request_id)
        data: dict = {"tag": f"hp-wish-{request_id}", "clickAction": url, "url": url}
        if image:
            data["image"] = image
        if actions:
            data["actions"] = [
                {"action": f"HP_WISH_APPROVE_{request_id}", "title": "Godkänn"},
                {"action": f"HP_WISH_DECLINE_{request_id}", "title": "Neka"},
            ]
        for service in self._services:
            try:
                await self._control.notify(service, "Ny önskan", message, data)
            except Exception as exc:
                # The type only; the wish itself has succeeded.
                logger.warning("wish notification to %s failed (%s)", service, type(exc).__name__)

    async def wished(self, request_id: int, media_type: str, tmdb_id: int) -> None:
        try:
            detail = await self._seerr._detail(media_type, tmdb_id) or {}
            title = detail.get("title") or detail.get("name") or _UNKNOWN_TITLE
            released = detail.get("releaseDate") or detail.get("firstAirDate") or ""
            label = f"{title} ({released[:4]})" if released[:4].isdigit() else title
            poster = detail.get("posterPath")
            image = f"{_IMG}/w342{poster}" if poster else None
            self._titles[request_id] = (label, image)
            await self._send(request_id, f"{label} önskades på TV:n", image, actions=True)
        except Exception:
            logger.warning("wish notification failed", exc_info=True)

    async def _reconnected(self) -> None:
        try:
            await self._repoll({"jellyseerr"})
        except Exception:
            logger.warning("repoll after reconnect failed", exc_info=True)

    async def _handle(self, data: dict) -> None:
        action = data.get("action")
        match = _ACTION.fullmatch(action) if isinstance(action, str) else None
        if match is None:
            return
        approve, request_id = match.group(1) == "APPROVE", int(match.group(2))
        try:
            await (self._seerr.approve if approve else self._seerr.decline)(request_id)
        except Exception:
            logger.warning("Seerr could not %s request %s", "approve" if approve else "decline",
                           request_id, exc_info=True)
            return
        await self._reconnected()
        label, image = self._titles.pop(request_id, (f"önskan {request_id}", None))
        await self._send(request_id, f"{'Godkänd' if approve else 'Nekad'}: {label}", image, actions=False)

    async def run(self) -> None:
        async for data in self._control.events("mobile_app_notification_action",
                                               on_connect=self._reconnected):
            try:
                await self._handle(data)
            except Exception:
                logger.warning("wish action failed", exc_info=True)
