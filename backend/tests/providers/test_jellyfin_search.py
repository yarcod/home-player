"""Jellyfin search and the whole-library external id set."""
import httpx

from home_player.models import ActionType, ItemType
from home_player.providers.jellyfin import JellyfinProvider


def _provider(handler) -> JellyfinProvider:
    p = JellyfinProvider()
    p._user_id = "u1"
    p._token = "t"
    p._clock = lambda: 0.0
    p._library_cache = {}
    p._library_fetches = {}
    p._ids_cache = None
    p._ids_fetch = None
    p._client = httpx.AsyncClient(base_url="http://jf", transport=httpx.MockTransport(handler))
    return p


async def test_search_maps_jellyfin_hits():
    seen = []

    def handler(request):
        seen.append(request)
        return httpx.Response(200, json={"Items": [
            {"Id": "m1", "Name": "Dune", "Type": "Movie", "Overview": "Sand."},
            {"Id": "s1", "Name": "Dune Prophecy", "Type": "Series"},
        ]})

    items = await _provider(handler).search("dune", limit=5)

    assert [i.title for i in items] == ["Dune", "Dune Prophecy"]
    assert items[0].type == ItemType.MOVIE
    assert items[0].actions and items[0].action.type == ActionType.URL
    assert "play" in items[0].action.value
    assert items[1].type == ItemType.SERIES
    assert items[1].action.type == ActionType.DETAILS
    req = seen[0]
    assert req.url.path == "/Users/u1/Items"
    assert req.url.params["searchTerm"] == "dune"
    assert req.url.params["IncludeItemTypes"] == "Movie,Series"
    assert req.url.params["Recursive"] == "true"
    assert req.url.params["Limit"] == "5"
    assert "ProviderIds" in req.url.params["Fields"]


async def test_search_raises_on_transport_failure():
    def handler(request):
        raise httpx.ConnectError("down")

    try:
        await _provider(handler).search("dune")
    except httpx.ConnectError:
        return
    raise AssertionError("expected ConnectError")


async def test_library_ids_cover_whole_library():
    calls = []

    def handler(request):
        calls.append(request)
        return httpx.Response(200, json={"Items": [
            {"Id": "a", "Name": "A", "Type": "Movie", "ProviderIds": {"Tmdb": "1"}},
            {"Id": "b", "Name": "B", "Type": "Series", "ProviderIds": {"TVDB": "2", "Imdb": "tt1"}},
            {"Id": "c", "Name": "C", "Type": "Movie", "ProviderIds": {}},
        ]})

    p = _provider(handler)
    assert await p.library_ids() == {"tmdb:1", "tvdb:2"}
    # Cached: a second call does not refetch, and no Limit truncates it.
    assert await p.library_ids() == {"tmdb:1", "tvdb:2"}
    assert len(calls) == 1
    assert "Limit" not in calls[0].url.params and "limit" not in calls[0].url.params
    assert calls[0].url.params["includeItemTypes"] == "Movie,Series"
