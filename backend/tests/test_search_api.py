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


def test_search_local_ranks_films_by_match_within_the_group():
    jf = FakeJellyfin([_item("jellyfin:movie:1", "Arctic Frost", ItemType.MOVIE),
                       _item("jellyfin:movie:2", "Frost", ItemType.MOVIE),
                       _item("jellyfin:movie:3", "Elsa", ItemType.MOVIE),  # matched on original title
                       _item("jellyfin:movie:4", "Frostbite", ItemType.MOVIE)])
    r = _client(jf, FakeGames([])).get("/search/local", params={"q": "frost"})
    assert [i["title"] for i in r.json()["items"]] == [
        "Frost", "Frostbite", "Arctic Frost", "Elsa"]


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


# ---- /search/wishes -------------------------------------------------------
import json  # noqa: E402
from datetime import datetime, timedelta, timezone  # noqa: E402

import httpx  # noqa: E402

from home_player.providers.jellyseerr import JellyseerrProvider  # noqa: E402

NOW = datetime(2026, 12, 7, tzinfo=timezone.utc)


class FakeLib:
    id = "jellyfin"

    def __init__(self, ids=()):
        self.ids = set(ids)

    async def library_ids(self):
        return set(self.ids)


def _hit(id_, title, media="movie", **kw):
    return {"mediaType": media, "id": id_, "title": title, "popularity": 10,
            "voteCount": 100, "releaseDate": "2020-01-01", **kw}


def _movie_detail(cert):
    rd = [{"certification": cert}] if cert else [{"certification": ""}]
    return {"releases": {"results": [{"iso_3166_1": "SE", "release_dates": rd}]}}


async def _seerr(hits, ratings=None, declined=(), down=False, calls=None, tv_ratings=None,
                 us_ratings=None, raw_detail=None, raw_declined=None):
    ratings = ratings or {}
    tv_ratings = tv_ratings or {}
    us_ratings = us_ratings or {}

    def handler(request: httpx.Request) -> httpx.Response:
        if down:
            return httpx.Response(500)
        path = request.url.path
        if calls is not None:
            calls.append(path)
        if path == "/api/v1/search":
            return httpx.Response(200, json={"results": hits})
        if path == "/api/v1/request":
            if raw_declined is not None:
                return httpx.Response(200, json=raw_declined)
            return httpx.Response(200, json={"results": list(declined)})
        mid = int(path.rsplit("/", 1)[1])
        if raw_detail is not None:
            return httpx.Response(200, json=raw_detail)
        if "/tv/" in path:
            if mid in tv_ratings:
                return httpx.Response(200, json={"contentRatings": {"results": [
                    {"iso_3166_1": "SE", "rating": tv_ratings[mid]}]}})
            return httpx.Response(404, json={})
        if mid in us_ratings:
            return httpx.Response(200, json={"releases": {"results": [
                {"iso_3166_1": "US", "release_dates": [{"certification": us_ratings[mid]}]}]}})
        if mid in ratings:
            return httpx.Response(200, json=_movie_detail(ratings[mid]))
        return httpx.Response(404, json={})

    p = JellyseerrProvider()
    await p.setup({"url": "http://seerr", "api_token": "k"})
    await p._client.aclose()
    p._client = httpx.AsyncClient(base_url="http://seerr", transport=httpx.MockTransport(handler))
    p._now = lambda: NOW
    return p


def _wclient(seerr, lib=None):
    registry = Registry(jellyseerr=seerr, jellyfin=lib or FakeLib())
    return TestClient(create_app(cache=RowCache(), registry=registry))


def _titles(r):
    return [i["title"] for i in r.json()["items"]]


async def test_owned_title_is_not_wishable():
    s = await _seerr([_hit(109445, "Frozen")], {109445: "7"})
    r = _wclient(s, FakeLib({"tmdb:109445"})).get("/search/wishes", params={"q": "frozen"})
    assert r.json() == {"items": [], "unavailable": False}


async def test_adult_dropped():
    s = await _seerr([_hit(1, "Xyz", adult=True), _hit(2, "Xyz Two")], {1: "7", 2: "7"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz Two"]


async def test_unrated_hidden():
    s = await _seerr([_hit(1, "Xyz")], {1: ""})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == []


async def test_rated_18_hidden_at_15():
    s = await _seerr([_hit(1, "Xyz"), _hit(2, "Xyz Kids")], {1: "18", 2: "11"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz Kids"]


def _decl(tmdb, when):
    return {"status": 3, "updatedAt": when.isoformat().replace("+00:00", "Z"),
            "media": {"tmdbId": tmdb, "mediaType": "movie"}}


async def test_declined_fetch_uses_a_filter_seerr_accepts():
    seen = []
    s = await _seerr([_hit(1, "Xyz")], {1: "7"})
    inner = s._client._transport.handler

    def spy(request):
        if request.url.path == "/api/v1/request":
            seen.append(dict(request.url.params))
        return inner(request)

    s._client._transport.handler = spy
    _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert seen == [{"filter": "all", "sort": "modified", "take": "100"}]


async def test_a_failed_declined_fetch_is_not_retried_every_search():
    hits = []
    s = await _seerr([_hit(1, "Xyz")], {1: "7"})
    inner = s._client._transport.handler

    def failing(request):
        if request.url.path == "/api/v1/request":
            hits.append(1)
            return httpx.Response(400, json={})
        return inner(request)

    s._client._transport.handler = failing
    now = [1000.0]
    s._clock = lambda: now[0]
    c = _wclient(s)
    for _ in range(3):
        assert c.get("/search/wishes", params={"q": "xyz"}).status_code == 200
    assert len(hits) == 1
    now[0] += 61
    c.get("/search/wishes", params={"q": "xyz"})
    assert len(hits) == 2


async def test_a_malformed_declined_answer_is_not_retried_every_search():
    s = await _seerr([_hit(1, "Xyz")], {1: "7"}, raw_declined={"results": 5})
    calls = []
    inner = s._client._transport.handler
    s._client._transport.handler = lambda r: (calls.append(r.url.path), inner(r))[1]
    now = [1000.0]
    s._clock = lambda: now[0]
    c = _wclient(s)
    for _ in range(3):
        c.get("/search/wishes", params={"q": "xyz"})
    assert calls.count("/api/v1/request") == 1


async def test_blocklisted_title_is_not_wishable():
    s = await _seerr([_hit(1, "Xyz", mediaInfo={"status": 6}), _hit(2, "Xyz Two")], {1: "7", 2: "7"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz Two"]


async def test_wishing_without_a_user_is_refused_by_the_provider():
    import pytest
    s = await _seerr([])
    with pytest.raises(ValueError):
        await s.wish("movie", 1, None)


async def test_declined_within_cooldown_shows_declined():
    s = await _seerr([_hit(1, "Xyz")], {1: "7"}, [_decl(1, NOW - timedelta(days=5))])
    r = _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert r.json()["items"][0]["metadata"]["wish_state"] == "declined"


async def test_declined_after_cooldown_is_wishable():
    s = await _seerr([_hit(1, "Xyz")], {1: "7"}, [_decl(1, NOW - timedelta(days=45))])
    r = _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert r.json()["items"][0]["metadata"]["wish_state"] == "wishable"


async def test_pending_shows_requested_state():
    s = await _seerr([_hit(1, "Xyz", mediaInfo={"status": 2})], {1: "7"})
    r = _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert r.json()["items"][0]["metadata"]["wish_state"] == "requested"


async def test_popular_first():
    hits = [_hit(1, "Xyz Quiet", popularity=1, voteCount=1),
            _hit(2, "Xyz Loud", popularity=500, voteCount=9000)]
    s = await _seerr(hits, {1: "7", 2: "7"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz Loud", "Xyz Quiet"]


async def test_seerr_down_returns_unavailable():
    s = await _seerr([], down=True)
    r = _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert r.status_code == 200
    assert r.json() == {"items": [], "unavailable": True}


async def test_rating_cached():
    calls = []
    s = await _seerr([_hit(1, "Xyz")], {1: "7"}, calls=calls)
    c = _wclient(s)
    c.get("/search/wishes", params={"q": "xyz"})
    c.get("/search/wishes", params={"q": "xyz"})
    assert calls.count("/api/v1/movie/1") == 1


def _tv(id_, name, tvdb=None):
    hit = {"mediaType": "tv", "id": id_, "name": name, "firstAirDate": "2020-01-01"}
    if tvdb:
        hit["mediaInfo"] = {"tvdbId": tvdb}
    return hit


async def test_tv_dropped_on_tvdb_library_match_control_survives():
    s = await _seerr([_tv(5, "Show Owned", 77), _tv(6, "Show Free", 88)],
                     tv_ratings={5: "TV-PG", 6: "TV-PG"})
    r = _wclient(s, FakeLib({"tvdb:77"})).get("/search/wishes", params={"q": "show"})
    assert _titles(r) == ["Show Free"]


async def test_tv_declined_by_tvdb_key():
    dec = {"status": 3, "updatedAt": (NOW - timedelta(days=2)).isoformat().replace("+00:00", "Z"),
           "media": {"tvdbId": 88, "mediaType": "tv"}}
    s = await _seerr([_tv(6, "Show Free", 88)], tv_ratings={6: "11"}, declined=[dec])
    r = _wclient(s).get("/search/wishes", params={"q": "show"})
    assert r.json()["items"][0]["metadata"]["wish_state"] == "declined"


async def test_no_seerr_configured_is_not_unavailable():
    c = TestClient(create_app(cache=RowCache(), registry=Registry(jellyfin=FakeLib())))
    assert c.get("/search/wishes", params={"q": "xyz"}).json() == {"items": [], "unavailable": False}


async def test_short_query_makes_no_upstream_call():
    calls = []
    s = await _seerr([_hit(1, "Xyz")], {1: "7"}, calls=calls)
    r = _wclient(s).get("/search/wishes", params={"q": "x"})
    assert r.json()["items"] == [] and calls == []


async def test_available_but_not_in_library_is_dropped():
    s = await _seerr([_hit(1, "Xyz", mediaInfo={"status": 5}),
                      _hit(2, "Xyz Part", mediaInfo={"status": 4})], {1: "7", 2: "7"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == []


async def test_us_rating_fallback():
    s = await _seerr([_hit(1, "Xyz")], us_ratings={1: "PG"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz"]


async def test_tier_beats_popularity():
    hits = [_hit(1, "The Big Xyz", popularity=900, voteCount=99999),
            _hit(2, "Xyz", popularity=1, voteCount=1)]
    s = await _seerr(hits, {1: "7", 2: "7"})
    assert _titles(_wclient(s).get("/search/wishes", params={"q": "xyz"})) == ["Xyz", "The Big Xyz"]


async def test_library_ids_failure_degrades_to_nothing_owned():
    class Broken(FakeLib):
        async def library_ids(self):
            raise RuntimeError("boom")
    s = await _seerr([_hit(1, "Xyz")], {1: "7"})
    r = _wclient(s, Broken()).get("/search/wishes", params={"q": "xyz"})
    assert r.status_code == 200 and _titles(r) == ["Xyz"]


async def test_malformed_payloads_fail_soft():
    s = await _seerr([_hit(1, "Xyz")], raw_detail={"releases": []},
                     raw_declined={"results": [None, "x"]})
    r = _wclient(s).get("/search/wishes", params={"q": "xyz"})
    assert r.status_code == 200 and r.json()["unavailable"] is False
    assert r.json()["items"] == []  # unrated -> hidden
    s2 = await _seerr([_hit(1, "Xyz")], {1: "7"}, raw_declined={"results": [None, "x"]})
    assert _titles(_wclient(s2).get("/search/wishes", params={"q": "xyz"})) == ["Xyz"]


async def test_seerr_query_is_fully_percent_encoded():
    # Seerr answers 400 to '+' for a space and to bare ' ! ( ) (checked live
    # on 3.5.1), so every reserved character must go out percent-encoded.
    seen = []

    def handler(request: httpx.Request) -> httpx.Response:
        seen.append(request.url.raw_path.decode())
        return httpx.Response(200, json={"results": []})

    p = JellyseerrProvider()
    await p.setup({"url": "http://seerr", "api_token": "k"})
    await p._client.aclose()
    p._client = httpx.AsyncClient(base_url="http://seerr", transport=httpx.MockTransport(handler))
    await p.search("Paw Patrol: Mamma Mia! (Harry's) på")
    assert seen == ["/api/v1/search?query=Paw%20Patrol%3A%20Mamma%20Mia%21%20%28Harry%27s%29%20p%C3%A5&page=1"]
