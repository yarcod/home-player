"""Home Assistant: a few household controls on the homescreen.

Home Assistant already talks to the TV and the receiver, so it is where
volume comes from, and TV power where CEC is not set up or fails (see
home_player.cec and docs/tv-box-power.md). The same connection lets the UI show
the rooms of one floor, through HomeAssistantClient's HomeControl face
(home_player.home_control); nothing outside this module needs to know HA.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import re
import time
from collections import deque
from collections.abc import AsyncIterator, Awaitable, Callable, Sequence

import httpx
import websockets
from pydantic import BaseModel, Field, field_validator

from home_player.home_control import (
    Device,
    DeviceKind,
    HomeControlError,
    Mood,
    Room,
    UnknownDevice,
)

logger = logging.getLogger(__name__)

# Entity ids end up in the HA URL path; anything outside HA's own id format is
# refused before it gets there.
ENTITY_ID = re.compile(r"^[a-z_]+\.[a-z0-9_]+$")
NOTIFY_SERVICE = re.compile(r"^notify\.[a-z0-9_]+$")

class HomeAssistantConfig(BaseModel):
    url: str
    token: str  # a long-lived access token
    tv: str | None = None  # power on/off target
    receiver: str | None = None  # volume target
    # The loudest the box itself will turn the receiver, on the receiver's own
    # 0-98 scale (a Denon/Marantz front panel's absolute volume). Going past it
    # takes a yes on screen. None for no limit.
    volume_limit: int | None = Field(default=60, ge=0, le=98)
    # The floor whose rooms the TV screen lists. HA's own areas and floors
    # decide what is in each room, so the household edits that in HA.
    floor: str = "entreplan"
    # Devices shown on the house page rather than in a room, in this order.
    house: list[str] = Field(default_factory=list)
    # Scenes and scripts offered as moods, in this order.
    moods: list[str] = Field(default_factory=list)
    # Entities that live in a room's area but are not for people (a screen
    # state switch, say).
    hidden: list[str] = Field(default_factory=list)
    # Notify services told of new wishes, e.g. "notify.mobile_app_pixel_8".
    wish_notify: list[str] = Field(default_factory=list)

    @field_validator("wish_notify")
    @classmethod
    def _notify_services(cls, services: list[str]) -> list[str]:
        for service in services:
            if not NOTIFY_SERVICE.match(service):
                raise ValueError(f"{service!r} is not a notify service (notify.<name>)")
        return services


class HomeAssistantError(HomeControlError):
    """Home Assistant could not be reached or refused the request."""


class UnknownEntity(Exception):
    """Home Assistant has no state for that entity."""


class VolumeAboveLimit(Exception):
    """A volume step up would go past the safe limit nobody has lifted."""


class VolumeTooFast(Exception):
    """More volume steps up than anyone pressing a key could send."""


_KINDS: dict[str, DeviceKind] = {
    "light": "light",
    "switch": "switch",
    "lock": "lock",
    "media_player": "media",
}
# The domains a room lists.
_SHOWN = frozenset(_KINDS)
_UNREACHABLE = ("unavailable", "unknown")


def _domain(entity_id: str) -> str:
    return entity_id.split(".", 1)[0]


def _checked(entity_id: str) -> str:
    # Ids end up in a URL path: anything not shaped like an HA id never leaves.
    if not isinstance(entity_id, str) or not ENTITY_ID.match(entity_id):
        raise UnknownDevice(str(entity_id))
    return entity_id


def _device(state: dict) -> Device:
    entity_id = state["entity_id"]
    domain = _domain(entity_id)
    raw = state.get("state", "")
    attrs = state.get("attributes") or {}
    reachable = raw not in _UNREACHABLE
    on: bool | None
    if not reachable:
        on = None
    elif domain == "media_player":
        on = raw not in ("off", "standby")
    elif raw in ("on", "unlocked"):
        on = True
    elif raw in ("off", "locked"):
        on = False
    else:
        on = None
    level = None
    if domain == "light" and reachable:
        brightness = attrs.get("brightness")
        if isinstance(brightness, int | float):
            # HA reports 0-255; a percentage is what a person reads.
            level = round(brightness * 100 / 255)
        elif raw == "off":
            level = 0
    return Device(
        id=entity_id,
        name=attrs.get("friendly_name") or entity_id,
        kind=_KINDS.get(domain, "other"),
        on=on,
        level=level,
        reachable=reachable,
        group=domain == "light"
        and (attrs.get("is_hue_group") is True or isinstance(attrs.get("entity_id"), list)),
        state=raw,
    )


# The household picks a mood's icon in HA; Home Player draws its own small
# glyph set, so the mdi names stop here.
_MOOD_GLYPHS = {
    "mdi:movie-open": "film", "mdi:movie": "film", "mdi:filmstrip": "film",
    "mdi:pause-circle": "pause", "mdi:pause": "pause",
    "mdi:candle": "cozy", "mdi:sofa": "cozy", "mdi:fireplace": "cozy",
    "mdi:white-balance-sunny": "bright", "mdi:lightbulb-on": "bright",
    "mdi:weather-night": "night", "mdi:power-sleep": "night", "mdi:bed": "night",
}


def _mood_glyph(icon: object) -> str:
    return _MOOD_GLYPHS.get(icon, "mood") if isinstance(icon, str) else "mood"


class HomeAssistantClient:
    def __init__(
        self,
        config: HomeAssistantConfig,
        client: httpx.AsyncClient | None = None,
        *,
        connect=None,
        retry_delay: float = 1.0,
        max_sessions: int | None = None,
    ):
        self._config = config
        # Websocket seams: tests script the socket and stop after N sessions.
        self._connect = connect or websockets.connect
        self._retry_delay = retry_delay
        self._max_sessions = max_sessions
        # Short timeout: these answer a button press, and a person waiting on a
        # light would rather see an error than a spinner.
        self._client = client or httpx.AsyncClient(timeout=5)
        self._base = config.url.rstrip("/")

    @property
    def config(self) -> HomeAssistantConfig:
        return self._config

    async def _request(self, method: str, path: str, **kwargs) -> httpx.Response:
        try:
            resp = await self._client.request(
                method,
                f"{self._base}{path}",
                headers={"Authorization": f"Bearer {self._config.token}"},
                **kwargs,
            )
        except httpx.HTTPError as exc:
            logger.warning("Home Assistant %s %s failed: %s", method, path, exc)
            raise HomeAssistantError("Home Assistant is unreachable") from exc
        if resp.status_code == 401:
            raise HomeAssistantError("Home Assistant rejected the access token")
        return resp

    async def _ok(self, method: str, path: str, **kwargs) -> httpx.Response:
        resp = await self._request(method, path, **kwargs)
        if resp.is_error:
            raise HomeAssistantError(f"Home Assistant answered {resp.status_code}")
        return resp

    async def _json(self, method: str, path: str, **kwargs):
        resp = await self._ok(method, path, **kwargs)
        try:
            return resp.json()
        except ValueError as exc:
            raise HomeAssistantError("Home Assistant sent an unreadable answer") from exc

    async def _all_states(self) -> dict[str, dict]:
        states = await self._json("GET", "/api/states")
        return {s.get("entity_id"): s for s in states if isinstance(s, dict)}

    async def _device_state(self, entity_id: str) -> dict:
        try:
            return await self.state(_checked(entity_id))
        except UnknownEntity as exc:
            raise UnknownDevice(entity_id) from exc

    async def floor_rooms(self) -> list[Room]:
        # The REST API has no floor or area lookup; the template engine does.
        # Entities assigned through their device's area are included by it.
        template = (
            "{% set ns = namespace(rooms=[]) %}"
            f"{{% for a in floor_areas({json.dumps(self._config.floor)}) %}}"
            '{% set ns.rooms = ns.rooms + [{"id": a, "name": area_name(a), '
            '"entities": area_entities(a)}] %}'
            "{% endfor %}{{ ns.rooms | tojson }}"
        )
        resp = await self._ok("POST", "/api/template", json={"template": template})
        try:
            areas = json.loads(resp.text)
        except ValueError as exc:
            raise HomeAssistantError("Home Assistant sent an unreadable room list") from exc
        if not isinstance(areas, list):
            raise HomeAssistantError("Home Assistant sent an unreadable room list")
        by_id = await self._all_states()
        # Not for the rooms: those on the house page, and what is hidden.
        left_out = {*self._config.house, *self._config.hidden}
        rooms = []
        for area in areas:
            devices = [
                _device(by_id[i])
                for i in area.get("entities") or []
                if i in by_id and _domain(i) in _SHOWN and i not in left_out
            ]
            # The room's own group is the tile that answers "the lights in
            # here"; the rest follow by name.
            devices.sort(key=lambda d: (not d.group, d.name.casefold()))
            rooms.append(Room(id=area["id"], name=area.get("name") or area["id"], devices=devices))
        return rooms

    async def house(self) -> list[Device]:
        by_id = await self._all_states()
        # An id HA does not know (renamed, removed) is dropped rather than
        # shown as a dead tile.
        return [_device(by_id[i]) for i in self._config.house if i in by_id]

    async def moods(self) -> list[Mood]:
        by_id = await self._all_states()
        return [
            Mood(
                id=i,
                name=(by_id[i].get("attributes") or {}).get("friendly_name") or i,
                icon=_mood_glyph((by_id[i].get("attributes") or {}).get("icon")),
            )
            for i in self._config.moods
            if i in by_id
        ]

    async def state(self, entity_id: str) -> dict:
        resp = await self._request("GET", f"/api/states/{entity_id}")
        if resp.status_code == 404:
            raise UnknownEntity(entity_id)
        if resp.is_error:
            raise HomeAssistantError(f"Home Assistant answered {resp.status_code}")
        try:
            return resp.json()
        except ValueError as exc:
            raise HomeAssistantError("Home Assistant sent an unreadable answer") from exc

    async def call(self, domain: str, service: str, data: dict) -> None:
        await self._ok("POST", f"/api/services/{domain}/{service}", json=data)

    async def _act(self, entity_id: str, domain: str, service: str, data: dict | None = None) -> Device:
        await self.call(domain, service, {"entity_id": entity_id, **(data or {})})
        return _device(await self._device_state(entity_id))

    async def _reachable(self, entity_id: str, *domains: str) -> dict:
        state = await self._device_state(entity_id)
        if _domain(entity_id) not in domains:
            raise HomeControlError(f"{entity_id} cannot do that")
        if state.get("state") in _UNREACHABLE:
            raise HomeControlError(f"{entity_id} is not reachable")
        return state

    async def activate(self, device_id: str) -> Device:
        """Toggle a light, switch or media player; a lock needs a direction."""
        if _domain(_checked(device_id)) == "lock":
            raise ValueError("a lock is locked or unlocked, not toggled")
        await self._reachable(device_id, "light", "switch", "media_player")
        return await self._act(device_id, _domain(device_id), "toggle")

    async def set_level(self, device_id: str, pct: int) -> Device:
        await self._reachable(device_id, "light")
        if pct <= 0:
            return await self._act(device_id, "light", "turn_off")
        return await self._act(device_id, "light", "turn_on", {"brightness_pct": min(pct, 100)})

    async def lock(self, device_id: str) -> Device:
        await self._reachable(device_id, "lock")
        return await self._act(device_id, "lock", "lock")

    async def unlock(self, device_id: str) -> Device:
        # Only a door that is plainly locked is opened; a jammed or unknown
        # lock is not something to send a command to blind.
        state = await self._device_state(device_id)
        if _domain(device_id) != "lock" or state.get("state") != "locked":
            raise HomeControlError(f"{device_id} is not locked")
        return await self._act(device_id, "lock", "unlock")

    async def run_mood(self, mood_id: str, fade_s: float = 0) -> None:
        domain = _domain(_checked(mood_id))
        if domain == "scene":
            await self.call("scene", "turn_on", {"entity_id": mood_id, "transition": fade_s})
        elif domain == "script":
            await self.call("script", "turn_on", {"entity_id": mood_id})
        else:
            raise HomeControlError(f"{mood_id} is not a scene or script")

    async def snapshot(self, name: str, of_mood: str) -> None:
        """Save how the lights a mood touches are now, to come back to."""
        _checked(f"scene.{name}")
        state = await self._device_state(of_mood)
        entities = (state.get("attributes") or {}).get("entity_id")
        if not isinstance(entities, list):
            raise HomeControlError(f"{of_mood} does not say which entities it touches")
        by_id = await self._all_states()
        saved: list[str] = []
        for e in entities:
            if not isinstance(e, str):
                continue
            members = (by_id.get(e, {}).get("attributes") or {}).get("entity_id")
            if _domain(e) == "light" and isinstance(members, list | tuple) and members:
                # A room group restores every member at one level, lighting a
                # lamp that was off before the film; save each member instead.
                # One that cannot answer now has no state worth saving.
                saved += [
                    m for m in members
                    if isinstance(m, str) and by_id.get(m, {}).get("state") not in (*_UNREACHABLE, None)
                ]
            else:
                saved.append(e)
        await self.call(
            "scene", "create", {"scene_id": name, "snapshot_entities": list(dict.fromkeys(saved))}
        )

    async def restore(self, name: str, fade_s: float = 0) -> None:
        entity_id = _checked(f"scene.{name}")
        await self.call("scene", "turn_on", {"entity_id": entity_id, "transition": fade_s})

    async def publish(self, event: str, data: dict) -> None:
        if not re.fullmatch(r"[a-z0-9_]+", event):
            raise HomeControlError("invalid event name")
        await self._ok("POST", f"/api/events/{event}", json=data)

    async def notify(self, service: str, title: str, message: str, data: dict) -> None:
        """Send a phone notification through `notify.<name>`."""
        if not NOTIFY_SERVICE.match(service):
            raise HomeAssistantError("not a notify service")
        name = service.removeprefix("notify.")
        await self.call("notify", name, {"title": title, "message": message, "data": data})

    def _ws_url(self) -> str:
        base = self._base
        for http, ws in (("https://", "wss://"), ("http://", "ws://")):
            if base.startswith(http):
                return f"{ws}{base[len(http):]}/api/websocket"
        return f"{base}/api/websocket"

    async def _session(self, event_type: str, on_connect) -> AsyncIterator[dict]:
        async with self._connect(self._ws_url()) as ws:
            await ws.recv()  # auth_required
            await ws.send(json.dumps({"type": "auth", "access_token": self._config.token}))
            if json.loads(await ws.recv()).get("type") != "auth_ok":
                raise HomeAssistantError("Home Assistant rejected the access token")
            await ws.send(json.dumps({"id": 1, "type": "subscribe_events", "event_type": event_type}))
            if on_connect is not None:
                await on_connect()
            while True:
                message = json.loads(await ws.recv())
                if not isinstance(message, dict) or message.get("type") != "event":
                    continue
                event = message.get("event")
                data = event.get("data") if isinstance(event, dict) else None
                yield data if isinstance(data, dict) else {}

    async def events(
        self, event_type: str, on_connect: Callable[[], Awaitable[None]] | None = None
    ) -> AsyncIterator[dict]:
        """The `data` of each `event_type` event, forever.

        Reconnects with backoff when the socket drops; `on_connect` runs after
        every (re)connect, since events missed in between are not replayed.
        The token only ever goes in the auth message, never into a log line.
        """
        delay = self._retry_delay
        sessions = 0
        while self._max_sessions is None or sessions < self._max_sessions:
            sessions += 1
            try:
                async for data in self._session(event_type, on_connect):
                    delay = self._retry_delay
                    yield data
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                # The type only: some exceptions carry the request URL.
                logger.warning("Home Assistant event socket lost (%s); retrying in %.0f s",
                               type(exc).__name__, delay)
            await asyncio.sleep(delay)
            delay = min(max(delay, 0.1) * 2, 60.0) if self._retry_delay else 0

    async def volume(self, receiver: str, step: str) -> None:
        if step == "mute":
            # HA has no mute toggle, only "set muted to X".
            current = await self.state(receiver)
            muted = bool((current.get("attributes") or {}).get("is_volume_muted"))
            await self.call(
                "media_player",
                "volume_mute",
                {"entity_id": receiver, "is_volume_muted": not muted},
            )
            return
        await self.call("media_player", f"volume_{step}", {"entity_id": receiver})

    async def aclose(self) -> None:
        await self._client.aclose()


def volume_from_state(state: dict) -> dict | None:
    """The receiver's volume as the UI's volume bar takes it, or None while the
    receiver is off and has no level to show. `level` is Home Assistant's 0-1;
    for a Denon/Marantz that is the front panel's 0-98 scale divided by 100."""
    attrs = state.get("attributes") or {}
    level = attrs.get("volume_level")
    if state.get("state") in ("off", "unavailable", "unknown") or not isinstance(level, int | float):
        return None
    return {
        "type": "receiver_volume",
        "level": round(float(level), 4),
        "muted": bool(attrs.get("is_volume_muted")),
    }


class ReceiverVolume:
    """Steps the receiver's volume, keeps it safe, and tells the UI.

    Home Assistant reports the new level a moment after the step, so the bar
    is moved at once by one step from the last known level, then corrected
    from what the receiver reports. Only changes are published.

    Safety, whatever sends the steps (a stuck key, a hung shell, a loop):
    - at most MAX_UPS steps up in UPS_WINDOW seconds, so nothing can ramp
      the receiver faster than a person holding the key;
    - no step up past `limit` until someone says yes on screen (`unlock`),
      and once it is back under the limit the next time asks again.
    """

    # One press on a Denon/Marantz is 0.5 dB, which HA reports as 0.005.
    STEP = 0.005
    # When to read the receiver back after a press, in seconds from the press.
    DELAYS = (0.3, 0.8, 1.6)
    # 12 steps (6 dB) in 3 s: a held key at the shell's 150 ms repeat gets
    # 4 steps a second at most.
    MAX_UPS = 12
    UPS_WINDOW = 3.0
    # A yes lasts for one listening session at most.
    UNLOCK_FOR = 60 * 60

    def __init__(
        self,
        client: HomeAssistantClient,
        receiver: str,
        publish: Callable[[dict], Awaitable[None]],
        *,
        limit: float | None = None,
        delays: Sequence[float] = DELAYS,
    ) -> None:
        self._client = client
        self._receiver = receiver
        self._publish = publish
        self._limit = limit
        self._delays = tuple(delays)
        self._shown: dict | None = None
        self._confirm: asyncio.Task | None = None
        self._ups: deque[float] = deque()
        self._unlocked_until = 0.0

    def unlock(self) -> None:
        self._unlocked_until = time.monotonic() + self.UNLOCK_FOR

    def _unlocked(self) -> bool:
        return time.monotonic() < self._unlocked_until

    def _message(self, level: float, muted: bool, *, at_limit: bool = False) -> dict:
        msg = {"type": "receiver_volume", "level": round(level, 4), "muted": muted}
        if self._limit is not None:
            msg["limit"] = self._limit
            msg["at_limit"] = at_limit
        return msg

    async def _check_up(self) -> None:
        now = time.monotonic()
        while self._ups and now - self._ups[0] > self.UPS_WINDOW:
            self._ups.popleft()
        if len(self._ups) >= self.MAX_UPS:
            raise VolumeTooFast()
        if self._limit is not None and not self._unlocked():
            # The receiver's own answer, not only what was last shown: it may
            # have been turned up on its knob or by another remote.
            current = volume_from_state(await self._client.state(self._receiver))
            levels = [v["level"] for v in (current, self._shown) if v is not None]
            if levels and max(levels) + self.STEP > self._limit + 1e-6:
                await self._show(self._message(max(levels), False, at_limit=True), force=True)
                raise VolumeAboveLimit()
        self._ups.append(now)

    async def step(self, step: str) -> None:
        if step == "up":
            await self._check_up()
        if self._shown is not None:
            level, muted = self._shown["level"], self._shown["muted"]
            if step == "mute":
                muted = not muted
            else:
                change = self.STEP if step == "up" else -self.STEP
                level = min(max(level + change, 0.0), 1.0)
                muted = False
            await self._show(self._message(level, muted))
        await self._client.volume(self._receiver, step)
        if self._confirm is not None:
            self._confirm.cancel()
        self._confirm = asyncio.create_task(self._read_back(after_mute=step == "mute"))

    async def settled(self) -> None:
        """Wait for the read-back after the last press (for tests)."""
        if self._confirm is not None:
            with contextlib.suppress(asyncio.CancelledError):
                await self._confirm

    async def _read_back(self, *, after_mute: bool) -> None:
        waited = 0.0
        for at in self._delays:
            await asyncio.sleep(max(at - waited, 0))
            waited = at
            try:
                current = volume_from_state(await self._client.state(self._receiver))
            except (HomeAssistantError, UnknownEntity) as exc:
                logger.debug("could not read the receiver back: %s", exc)
                return
            if current is None:
                self._shown = None
                return
            # A Denon/Marantz reports itself muted while no audio is passing,
            # which says nothing about the volume press just made; only a
            # mute press shows as muted.
            muted = current["muted"] if after_mute else False
            if self._limit is not None and current["level"] < self._limit - 1e-6:
                self._unlocked_until = 0.0
            await self._show(self._message(current["level"], muted))

    async def _show(self, msg: dict, *, force: bool = False) -> None:
        if msg == self._shown and not force:
            return
        self._shown = msg
        await self._publish(msg)
