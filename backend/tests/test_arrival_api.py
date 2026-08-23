"""Reporting a celebration, end to end.

The client plays the send-off and then says so; from that moment the title
is gone from the row for every client, not just the one that saw it.
"""
from pathlib import Path

import httpx
import pytest

from home_player.arrivals import ArrivalStore
from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import (
    Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row,
)


def arrived_row():
    item = Item(
        id="radarr:1",
        title="Minions & Monsters",
        type=ItemType.UPCOMING,
        metadata={"tmdb_id": 1315772, "request_state": "available"},
        actions=[ActionCandidate(type=ActionType.DETAILS, value="radarr:1",
                                 requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value="radarr:1"),
    )
    return Row(id="upcoming-movies", title="Upcoming Movies",
               card_style=CardStyle.POSTER, priority=70, items=[item])


@pytest.fixture
def client(tmp_path: Path):
    cache = RowCache()
    cache.update("radarr", [arrived_row()])
    app = create_app(cache=cache,
                     arrival_store=ArrivalStore(tmp_path / "arrivals.json"))
    transport = httpx.ASGITransport(app=app)
    return httpx.AsyncClient(transport=transport, base_url="http://test")


def upcoming_titles(payload):
    for row in payload:
        if row["id"] == "upcoming-movies":
            return [i["title"] for i in row["items"]]
    return []


async def test_arrival_is_offered_then_gone_once_reported(client):
    first = (await client.get("/rows")).json()
    assert upcoming_titles(first) == ["Minions & Monsters"]

    resp = await client.post("/upcoming/celebrated", json={"id": "tmdb:1315772"})
    assert resp.status_code == 204

    assert upcoming_titles((await client.get("/rows")).json()) == []


async def test_reporting_an_unknown_id_is_accepted(client):
    # The client reports what it saw; a title that has since changed identity
    # is not worth a failure it cannot act on.
    resp = await client.post("/upcoming/celebrated", json={"id": "tmdb:999"})
    assert resp.status_code == 204
    assert upcoming_titles((await client.get("/rows")).json()) == ["Minions & Monsters"]
