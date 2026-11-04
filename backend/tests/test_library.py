"""GET /library and GET /series/{id} — the Movies and TV sections.

Run against the real provider over a stubbed Jellyfin, so these prove the
whole path from upstream JSON to the client's response.
"""
import httpx
import pytest
from fastapi.testclient import TestClient

from home_player.main import create_app
from home_player.providers.jellyfin import JellyfinProvider


def _movie(mid, name, genres=(), **extra):
    return {"Id": mid, "Name": name, "Type": "Movie", "Genres": list(genres), **extra}


def _show(sid, name, genres=()):
    return {"Id": sid, "Name": name, "Type": "Series", "Genres": list(genres)}


MOVIES = [
    _movie("m1", "Zodiac", ["Thriller", "Drama"]),
    _movie("m2", "alien", ["Horror"], CommunityRating=8.5),
    _movie("m3", "Heat", ["Thriller", "Action"]),
    _movie("m4", "2 Guns", ["Action"]),
    _movie("m5", "Unfiled"),
]
SHOWS = [_show("s1", "Severance", ["Drama"]), _show("s2", "Arcane", ["Animation"])]
EPISODES = [
    {"Id": "e2", "Name": "Two", "Type": "Episode", "SeriesName": "Severance", "SeriesId": "s1",
     "ParentIndexNumber": 1, "IndexNumber": 2, "UserData": {"Played": True}},
    {"Id": "e1", "Name": "One", "Type": "Episode", "SeriesName": "Severance", "SeriesId": "s1",
     "ParentIndexNumber": 1, "IndexNumber": 1},
    {"Id": "e0", "Name": "Extra", "Type": "Episode", "SeriesName": "Severance", "SeriesId": "s1",
     "ParentIndexNumber": 0, "IndexNumber": 1},
]


class Jellyfin:
    def __init__(self):
        self.status = 200
        self.next_up_status = 200
        self.library_calls = 0

    def __call__(self, request: httpx.Request) -> httpx.Response:
        path = request.url.path
        if path == "/Shows/NextUp":
            items = [EPISODES[0]]
            return httpx.Response(self.next_up_status, json={"Items": items})
        if self.status != 200:
            return httpx.Response(self.status)
        if path == "/Items":
            self.library_calls += 1
            kinds = request.url.params["includeItemTypes"]
            return httpx.Response(200, json={"Items": MOVIES if kinds == "Movie" else SHOWS})
        if path == "/Items/s1":
            return httpx.Response(200, json=SHOWS[0])
        if path == "/Items/m1":
            return httpx.Response(200, json=MOVIES[0])
        if path == "/Items/gone":
            return httpx.Response(404)
        if path == "/Shows/s1/Episodes":
            return httpx.Response(200, json={"Items": EPISODES})
        return httpx.Response(404)


class Registry:
    def __init__(self, provider):
        self._provider = provider

    def get(self, provider_id):
        return self._provider if provider_id == "jellyfin" else None


@pytest.fixture
def upstream():
    return Jellyfin()


@pytest.fixture
def client(upstream):
    provider = JellyfinProvider()
    provider._url = "http://jf"
    provider._token = "t"
    provider._user_id = "u1"
    provider._clock = lambda: 0.0
    provider._library_cache = {}
    provider._library_fetches = {}
    provider._client = httpx.AsyncClient(base_url="http://jf", transport=httpx.MockTransport(upstream))
    return TestClient(create_app(registry=Registry(provider)))


class TestLibrary:
    def test_lists_a_kind_sorted_with_a_total(self, client):
        body = client.get("/library?kind=movie").json()
        assert body["total"] == 5
        assert [i["title"] for i in body["items"]] == ["2 Guns", "alien", "Heat", "Unfiled", "Zodiac"]

    def test_series_are_their_own_kind(self, client):
        body = client.get("/library?kind=series").json()
        assert [i["title"] for i in body["items"]] == ["Arcane", "Severance"]
        assert all(i["type"] == "series" for i in body["items"])
        assert body["items"][0]["action"] == {"type": "details", "value": "jellyfin:series:s2"}

    @pytest.mark.parametrize("query", ["kind=game", "kind=", ""])
    def test_a_bad_or_missing_kind_is_rejected(self, client, query):
        assert client.get(f"/library?{query}").status_code == 422

    def test_paging_limits(self, client):
        assert client.get("/library?kind=movie&limit=0").status_code == 422
        assert client.get("/library?kind=movie&limit=201").status_code == 422
        assert client.get("/library?kind=movie&limit=200").status_code == 200
        assert client.get("/library?kind=movie&offset=-1").status_code == 422

    def test_paging_slices_a_stable_order_without_refetching(self, client, upstream):
        first = client.get("/library?kind=movie&limit=2").json()
        second = client.get("/library?kind=movie&limit=2&offset=2").json()
        assert [i["title"] for i in first["items"]] == ["2 Guns", "alien"]
        assert [i["title"] for i in second["items"]] == ["Heat", "Unfiled"]
        assert first["total"] == second["total"] == 5
        assert upstream.library_calls == 1

    def test_offset_past_the_end_is_empty(self, client):
        body = client.get("/library?kind=movie&offset=500").json()
        assert body["items"] == []
        assert body["total"] == 5

    def test_letters_describe_the_whole_list_not_the_page(self, client):
        body = client.get("/library?kind=movie&limit=1").json()
        assert body["letters"] == {"#": 0, "A": 1, "H": 2, "U": 3, "Z": 4}

    def test_genre_filters_exactly(self, client):
        body = client.get("/library?kind=movie&genre=Thriller").json()
        assert [i["title"] for i in body["items"]] == ["Heat", "Zodiac"]
        assert body["total"] == 2
        assert client.get("/library?kind=movie&genre=thriller").json()["total"] == 0
        assert client.get("/library?kind=movie&genre=Thrill").json()["total"] == 0

    def test_letters_follow_the_filter(self, client):
        body = client.get("/library?kind=movie&genre=Thriller").json()
        assert body["letters"] == {"H": 0, "Z": 1}

    def test_genres_are_every_genre_sorted(self, client):
        body = client.get("/library?kind=movie").json()
        assert body["genres"] == ["Action", "Drama", "Horror", "Thriller"]

    def test_genres_do_not_shrink_under_a_filter(self, client):
        body = client.get("/library?kind=movie&genre=Horror&limit=1").json()
        assert body["genres"] == ["Action", "Drama", "Horror", "Thriller"]

    def test_genres_belong_to_the_kind(self, client):
        assert client.get("/library?kind=series").json()["genres"] == ["Animation", "Drama"]

    def test_filter_matching_nothing_keeps_chips_and_drops_letters(self, client):
        body = client.get("/library?kind=movie&genre=Western").json()
        assert body == {
            "total": 0, "items": [], "genres": ["Action", "Drama", "Horror", "Thriller"],
        }

    def test_items_exclude_action_candidates_and_resolve_for_the_client(self, client):
        heat = client.get("/library?kind=movie&genre=Horror").json()["items"][0]
        assert "actions" not in heat
        assert heat["action"]["type"] == "url"
        assert heat["metadata"]["rating"] == 85.0

        body = client.get(
            "/library?kind=movie&genre=Horror", headers={"X-Client-Capabilities": "exec"}
        ).json()
        assert body["items"][0]["action"] == {"type": "details", "value": "jellyfin:movie:m2"}

    def test_no_jellyfin_provider_is_empty(self):
        client = TestClient(create_app(registry=Registry(None)))
        assert client.get("/library?kind=movie").json() == {"total": 0, "items": [], "genres": []}

    def test_no_registry_is_empty(self):
        client = TestClient(create_app())
        assert client.get("/library?kind=series").json() == {"total": 0, "items": [], "genres": []}

    def test_upstream_failure_with_nothing_held_is_a_502(self, client, upstream):
        upstream.status = 500
        resp = client.get("/library?kind=movie")
        assert resp.status_code == 502
        assert "Jellyfin" in resp.json()["detail"]


class TestSeries:
    def test_response_shape(self, client):
        body = client.get("/series/s1").json()
        assert set(body) == {"series", "seasons", "next_up"}
        assert body["series"]["id"] == "jellyfin:series:s1"
        assert body["series"]["type"] == "series"
        assert body["next_up"] == "jellyfin:episode:e2"

    def test_seasons_are_grouped_with_specials_last(self, client):
        seasons = client.get("/series/s1").json()["seasons"]
        assert [(s["number"], s["title"]) for s in seasons] == [(1, "Season 1"), (0, "Specials")]
        assert [e["id"] for e in seasons[0]["episodes"]] == ["jellyfin:episode:e1", "jellyfin:episode:e2"]

    def test_episode_metadata_reaches_the_client(self, client):
        episode = client.get("/series/s1").json()["seasons"][0]["episodes"][1]
        assert episode["metadata"]["series_id"] == "s1"
        assert episode["metadata"]["season_number"] == 1
        assert episode["metadata"]["episode_number"] == 2
        assert episode["metadata"]["episode_title"] == "Two"
        assert episode["metadata"]["played"] is True

    def test_items_exclude_action_candidates_and_resolve_for_the_client(self, client):
        body = client.get("/series/s1", headers={"X-Client-Capabilities": "exec"}).json()
        episode = body["seasons"][0]["episodes"][0]
        assert "actions" not in body["series"]
        assert "actions" not in episode
        assert episode["action"] == {"type": "details", "value": "jellyfin:episode:e1"}

    def test_episodes_play_for_a_client_that_can(self, client):
        episode = client.get(
            "/series/s1", headers={"X-Client-Capabilities": "play_video"}
        ).json()["seasons"][0]["episodes"][0]
        assert episode["action"] == {"type": "url", "value": "/play/jellyfin/e1"}

    def test_next_up_failure_gives_null(self, client, upstream):
        upstream.next_up_status = 500
        resp = client.get("/series/s1")
        assert resp.status_code == 200
        assert resp.json()["next_up"] is None

    @pytest.mark.parametrize("series_id", ["gone", "nothing-here", "m1"])
    def test_unknown_id_or_not_a_series_is_a_404(self, client, series_id):
        assert client.get(f"/series/{series_id}").status_code == 404

    def test_upstream_failure_is_a_502(self, client, upstream):
        upstream.status = 500
        resp = client.get("/series/s1")
        assert resp.status_code == 502
        assert "Jellyfin" in resp.json()["detail"]

    def test_no_jellyfin_provider_is_a_404(self):
        client = TestClient(create_app(registry=Registry(None)))
        assert client.get("/series/s1").status_code == 404


def test_a_genre_in_two_languages_is_one_filter():
    from home_player.genres import canonical_genres

    assert canonical_genres(["Animerat", "Animation", "Komedi"]) == ["Animation", "Comedy"]


def test_a_bundled_genre_counts_as_both():
    from home_player.genres import canonical_genres

    assert canonical_genres(["Sci-Fi & Fantasy", "Sci-Fi"]) == ["Fantasy", "Science Fiction"]


def test_an_unknown_genre_keeps_its_name():
    from home_player.genres import canonical_genres

    assert canonical_genres(["Martial Arts"]) == ["Martial Arts"]
