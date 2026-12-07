"""GET /search/local: Jellyfin, games and apps in one ranked list."""
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import (
    Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
)


def _item(id_, title, type_):
    cand = ActionCandidate(type=ActionType.DETAILS, value=id_, requires=Capability.DETAILS)
    return Item(id=id_, title=title, type=type_, actions=[cand],
                action=Action(type=cand.type, value=cand.value))


class FakeJellyfin:
    id = "jellyfin"

    def __init__(self, items=None, fail=False):
        self.items = items or []
        self.fail = fail
        self.queries = []

    async def search(self, query, limit=30):
        self.queries.append(query)
        if self.fail:
            raise RuntimeError("down")
        return list(self.items)


class FakeGames:
    id = "gamesync"

    def __init__(self, items):
        self._items = items

    def catalogue(self):
        return list(self._items)


class Registry:
    def __init__(self, **providers):
        self._p = providers

    def get(self, pid):
        return self._p.get(pid)


def _client(jf=None, games=None, apps=()):
    cache = RowCache()
    if apps:
        cache.update("desktop", [Row(id="apps", title="Apps", card_style=CardStyle.POSTER, priority=1,
                                     items=list(apps))])
    registry = Registry(jellyfin=jf, gamesync=games)
    return TestClient(create_app(cache=cache, registry=registry))


def test_search_local_merges_sources_in_group_order():
    jf = FakeJellyfin([_item("jellyfin:movie:1", "Alien Zoo", ItemType.MOVIE),
                       _item("jellyfin:movie:2", "Zeta Alien", ItemType.MOVIE)])
    games = FakeGames([_item("gamesync:1", "Alien Isolation", ItemType.GAME),
                       _item("gamesync:2", "Portal", ItemType.GAME)])
    apps = [_item("desktop:alien", "Alien Terminal", ItemType.APP),
            _item("desktop:x", "Firefox", ItemType.APP)]
    r = _client(jf, games, apps).get("/search/local", params={"q": "alien"})
    assert r.status_code == 200
    # Jellyfin keeps its own order; games then apps follow.
    assert [i["title"] for i in r.json()["items"]] == [
        "Alien Zoo", "Zeta Alien", "Alien Isolation", "Alien Terminal"]


def test_search_local_survives_jellyfin_down():
    jf = FakeJellyfin(fail=True)
    games = FakeGames([_item("gamesync:1", "Alien Isolation", ItemType.GAME)])
    r = _client(jf, games).get("/search/local", params={"q": "alien"})
    assert r.status_code == 200
    assert [i["title"] for i in r.json()["items"]] == ["Alien Isolation"]


def test_search_local_short_query_is_empty():
    jf = FakeJellyfin([_item("jellyfin:movie:1", "A", ItemType.MOVIE)])
    r = _client(jf, FakeGames([])).get("/search/local", params={"q": "a"})
    assert r.json() == {"items": []}
    assert jf.queries == []


def test_search_local_encodes_query():
    jf = FakeJellyfin()
    _client(jf, FakeGames([])).get("/search/local", params={"q": "tom & jerry?"})
    assert jf.queries == ["tom & jerry?"]
