"""What Home Player asks of the house, in its own words.

Routes and the evening-lighting logic talk to a HomeControl and know nothing
about Home Assistant. Swapping the smart-home system means writing another
implementation of this protocol, nothing more.
"""

from __future__ import annotations

from dataclasses import dataclass
from collections.abc import AsyncIterator, Awaitable, Callable
from typing import Literal, Protocol

DeviceKind = Literal["light", "switch", "lock", "media", "other"]


@dataclass(frozen=True)
class Device:
    id: str
    name: str
    kind: DeviceKind
    on: bool | None  # lock: True = unlocked
    level: int | None  # 0-100, lights only
    reachable: bool
    group: bool  # a whole-room light group
    state: str  # raw word, for odd states ("jammed")


@dataclass(frozen=True)
class Room:
    id: str
    name: str
    devices: list[Device]


@dataclass(frozen=True)
class Mood:
    id: str
    name: str
    icon: str  # a Home Player glyph key: film, pause, cozy, bright, night, mood


class HomeControlError(Exception):
    """The house could not be reached or refused the request."""


class UnknownDevice(HomeControlError):
    """No such device."""


class HomeControl(Protocol):
    async def floor_rooms(self) -> list[Room]: ...
    async def house(self) -> list[Device]: ...
    async def moods(self) -> list[Mood]: ...
    async def activate(self, device_id: str) -> Device:
        """Toggle. ValueError for a lock, which needs an explicit direction."""
        ...
    async def set_level(self, device_id: str, pct: int) -> Device: ...
    async def lock(self, device_id: str) -> Device: ...
    async def unlock(self, device_id: str) -> Device: ...
    async def run_mood(self, mood_id: str, fade_s: float = 0) -> None: ...
    async def snapshot(self, name: str, of_mood: str) -> None: ...
    async def restore(self, name: str, fade_s: float = 0) -> None: ...
    async def publish(self, event: str, data: dict) -> None: ...
    async def notify(self, service: str, title: str, message: str, data: dict) -> None:
        """A phone notification through a `notify.<name>` service."""
        ...
    def events(
        self, event_type: str, on_connect: Callable[[], Awaitable[None]] | None = None
    ) -> AsyncIterator[dict]:
        """The data of each event of this type, reconnecting as needed."""
        ...
