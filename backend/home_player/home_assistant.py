"""Home Assistant: a few household controls on the homescreen.

The TV and receiver have no remote the box can drive (no CEC, see
docs/tv-box-power.md), but Home Assistant already talks to both, so it is the
one place power and volume can come from. The same connection lets the UI show
whatever lights and switches the household tagged for it.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import re
from collections.abc import Awaitable, Callable, Sequence

import httpx
from pydantic import BaseModel, Field

logger = logging.getLogger(__name__)

# Entity ids end up in the HA URL path; anything outside HA's own id format is
# refused before it gets there.
ENTITY_ID = re.compile(r"^[a-z_]+\.[a-z0-9_]+$")

# What pressing an entity on the homescreen does, by domain. Anything not here
# (sensors, binary sensors, ...) is shown but not pressable.
_SERVICES = {
    "light": "toggle",
    "switch": "toggle",
    "fan": "toggle",
    "input_boolean": "toggle",
    "cover": "toggle",
    "automation": "toggle",
    "scene": "turn_on",
    "script": "turn_on",
    "button": "press",
    "input_button": "press",
    "media_player": "media_play_pause",
    # Locks have no toggle service; which way to go depends on the state.
    "lock": None,
}


class HomeAssistantConfig(BaseModel):
    url: str
    token: str  # a long-lived access token
    tv: str | None = None  # power on/off target
    receiver: str | None = None  # volume target
    # Entities shown in the UI, picked by an HA label so the household can
    # change the selection from HA without touching this config.
    label: str = "home_player"
    # An explicit list wins over the label when non-empty, in this order.
    entities: list[str] = Field(default_factory=list)


class HomeAssistantError(Exception):
    """Home Assistant could not be reached or refused the request."""


class UnknownEntity(Exception):
    """Home Assistant has no state for that entity."""


def is_actionable(entity_id: str) -> bool:
    return entity_id.split(".", 1)[0] in _SERVICES


def _is_on(domain: str, state: str) -> bool | None:
    if state in ("on", "playing", "unlocked"):
        return True
    if state in ("off", "locked"):
        return False
    if domain == "cover" and state in ("open", "closed"):
        return state == "open"
    return None


def to_entity(state: dict) -> dict:
    """An HA state object in the shape the UI renders."""
    entity_id = state["entity_id"]
    domain = entity_id.split(".", 1)[0]
    attrs = state.get("attributes") or {}
    brightness = attrs.get("brightness") if domain == "light" else None
    return {
        "entity_id": entity_id,
        "name": attrs.get("friendly_name") or entity_id,
        "domain": domain,
        "state": state.get("state", ""),
        "on": _is_on(domain, state.get("state", "")),
        "actionable": is_actionable(entity_id),
        # HA reports 0-255; a percentage is what a person reads.
        "brightness": round(brightness * 100 / 255) if isinstance(brightness, int | float) else None,
        "unit": attrs.get("unit_of_measurement"),
    }


class HomeAssistantClient:
    def __init__(self, config: HomeAssistantConfig, client: httpx.AsyncClient | None = None):
        self._config = config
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

    async def _labelled_ids(self) -> list[str]:
        # The REST API has no label lookup; the template engine does.
        template = f"{{{{ label_entities({json.dumps(self._config.label)}) | list | tojson }}}}"
        resp = await self._ok("POST", "/api/template", json={"template": template})
        try:
            ids = json.loads(resp.text)
        except ValueError as exc:
            raise HomeAssistantError("Home Assistant sent an unreadable label list") from exc
        if not isinstance(ids, list):
            raise HomeAssistantError("Home Assistant sent an unreadable label list")
        return [i for i in ids if isinstance(i, str)]

    async def entities(self) -> list[dict]:
        explicit = bool(self._config.entities)
        ids = self._config.entities if explicit else await self._labelled_ids()
        states = await self._json("GET", "/api/states")
        by_id = {s.get("entity_id"): s for s in states if isinstance(s, dict)}
        # An id HA does not know (renamed, removed) is dropped rather than
        # shown as a dead tile.
        found = [to_entity(by_id[i]) for i in ids if i in by_id]
        if not explicit:
            found.sort(key=lambda e: e["name"].casefold())
        return found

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

    async def activate(self, entity_id: str) -> dict:
        """Do the obvious thing for that entity, and return how it is now."""
        domain = entity_id.split(".", 1)[0]
        service = _SERVICES[domain]
        if domain == "lock":
            current = await self.state(entity_id)
            service = "unlock" if current.get("state") == "locked" else "lock"
        await self.call(domain, service, {"entity_id": entity_id})
        return to_entity(await self.state(entity_id))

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
    """Steps the receiver's volume and tells the UI where it ended up.

    Home Assistant reports the new level a moment after the step, so the bar
    is moved at once by one step from the last known level, then corrected
    from what the receiver reports. Only changes are published.
    """

    # One press on a Denon/Marantz is 0.5 dB, which HA reports as 0.005.
    STEP = 0.005
    # When to read the receiver back after a press, in seconds from the press.
    DELAYS = (0.3, 0.8, 1.6)

    def __init__(
        self,
        client: HomeAssistantClient,
        receiver: str,
        publish: Callable[[dict], Awaitable[None]],
        *,
        delays: Sequence[float] = DELAYS,
    ) -> None:
        self._client = client
        self._receiver = receiver
        self._publish = publish
        self._delays = tuple(delays)
        self._shown: dict | None = None
        self._confirm: asyncio.Task | None = None

    async def step(self, step: str) -> None:
        if self._shown is not None:
            guess = dict(self._shown)
            if step == "mute":
                guess["muted"] = not guess["muted"]
            else:
                change = self.STEP if step == "up" else -self.STEP
                guess["level"] = round(min(max(guess["level"] + change, 0.0), 1.0), 4)
                guess["muted"] = False
            await self._show(guess)
        await self._client.volume(self._receiver, step)
        if self._confirm is not None:
            self._confirm.cancel()
        self._confirm = asyncio.create_task(self._read_back())

    async def settled(self) -> None:
        """Wait for the read-back after the last press (for tests)."""
        if self._confirm is not None:
            with contextlib.suppress(asyncio.CancelledError):
                await self._confirm

    async def _read_back(self) -> None:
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
            await self._show(current)

    async def _show(self, msg: dict) -> None:
        if msg == self._shown:
            return
        self._shown = msg
        await self._publish(msg)
