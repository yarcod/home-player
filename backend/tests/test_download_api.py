"""Download progress reaches the rows, and a queue change refreshes them."""
import asyncio

from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row


class QueueProvider:
    id = "radarr"
    poll_interval = 900

    def __init__(self):
        self.polls = 0
        self.queue = {"tmdb:7": {"state": "downloading", "percent": 42.0, "seconds_left": 60}}

    async def setup(self, config):
        pass

    async def teardown(self):
        pass

    async def poll(self):
        self.polls += 1
        return [Row(id="upcoming-movies", title="U", card_style=CardStyle.POSTER, priority=70, items=[
            Item(id="radarr:movie:1", title="Mario", type=ItemType.UPCOMING,
                 metadata={"tmdb_id": 7, "request_state": "downloading"},
                 action=Action(type=ActionType.DETAILS, value="radarr:movie:1")),
            Item(id="radarr:movie:2", title="Other", type=ItemType.UPCOMING, metadata={"tmdb_id": 8},
                 action=Action(type=ActionType.DETAILS, value="radarr:movie:2")),
        ])]

    async def queue_progress(self):
        return self.queue


class Jellyfin(QueueProvider):
    id = "jellyfin"

    async def poll(self):
        self.polls += 1
        return []


class StubRegistry:
    def __init__(self, providers):
        self._providers = providers

    async def setup_all(self, config):
        pass

    async def teardown_all(self):
        pass

    def get(self, provider_id):
        return next((p for p in self._providers if p.id == provider_id), None)

    def all(self):
        return list(self._providers)


def _app(*providers):
    cache = RowCache()
    app = create_app(cache=cache, registry=StubRegistry(list(providers)))
    app.state.downloads.sources = [p for p in providers if p.id == "radarr"]
    return app, cache


def test_rows_carry_the_progress_of_their_title():
    radarr = QueueProvider()
    app, cache = _app(radarr)
    cache.update("radarr", asyncio.run(radarr.poll()))
    asyncio.run(app.state.downloads.tick())
    rows = TestClient(app).get("/rows").json()
    items = {i["title"]: i for r in rows for i in r["items"]}
    assert items["Mario"]["metadata"]["download"]["percent"] == 42.0
    assert "download" not in items["Other"]["metadata"]


def test_downloads_lists_the_snapshot():
    radarr = QueueProvider()
    app, _ = _app(radarr)
    asyncio.run(app.state.downloads.tick())
    assert TestClient(app).get("/downloads").json() == {"items": radarr.queue}


def test_a_title_leaving_the_queue_repolls_it_and_jellyfin():
    radarr, jellyfin = QueueProvider(), Jellyfin()
    app, _ = _app(radarr, jellyfin)
    asyncio.run(app.state.downloads.tick())
    radarr.queue = {}
    asyncio.run(app.state.downloads.tick())
    assert (radarr.polls, jellyfin.polls) == (1, 1)
