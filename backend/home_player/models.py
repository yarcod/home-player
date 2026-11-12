from __future__ import annotations

from enum import StrEnum

from pydantic import BaseModel, Field


class ActionType(StrEnum):
    URL = "url"
    EXEC = "exec"
    DBUS = "dbus"
    MOONLIGHT = "moonlight"
    MOONLIGHT_PAIR = "moonlight_pair"
    DETAILS = "details"


class ItemType(StrEnum):
    EPISODE = "episode"
    MOVIE = "movie"
    SERIES = "series"
    GAME = "game"
    APP = "app"
    UPCOMING = "upcoming"


class CardStyle(StrEnum):
    POSTER = "poster"
    LANDSCAPE = "landscape"
    LANDSCAPE_INSET = "landscape-inset"


class Action(BaseModel):
    type: ActionType
    value: str


class Capability(StrEnum):
    PLAY_VIDEO = "play_video"
    EXEC = "exec"
    DBUS = "dbus"
    MOONLIGHT = "moonlight"
    DETAILS = "details"

    @classmethod
    def all(cls) -> set[str]:
        return {c.value for c in cls}


class ActionCandidate(BaseModel):
    type: ActionType
    value: str
    requires: Capability


class Item(BaseModel):
    id: str
    title: str
    subtitle: str | None = None
    type: ItemType
    image_url: str | None = None
    poster_url: str | None = None
    logo_url: str | None = None
    progress: float | None = Field(default=None, ge=0, le=1)
    metadata: dict = Field(default_factory=dict)
    actions: list[ActionCandidate] = Field(default_factory=list)
    action: Action


class Row(BaseModel):
    id: str
    title: str
    # Names the title in the UI's translations; `title` stays as the fallback.
    title_key: str | None = None
    card_style: CardStyle
    priority: int
    items: list[Item] = Field(default_factory=list)
