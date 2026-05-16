from __future__ import annotations

from enum import StrEnum

from pydantic import BaseModel, Field


class ActionType(StrEnum):
    URL = "url"
    EXEC = "exec"
    DBUS = "dbus"


class ItemType(StrEnum):
    EPISODE = "episode"
    MOVIE = "movie"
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
    action: Action


class Row(BaseModel):
    id: str
    title: str
    card_style: CardStyle
    priority: int
    items: list[Item] = Field(default_factory=list)
