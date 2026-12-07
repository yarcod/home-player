"""Jellyfin item mapping for the Movies and TV sections, the in-memory library
list, and grouping a series' episodes into seasons.
"""
import asyncio
import logging

import httpx
import pytest

from home_player.models import ActionType, Capability, ItemType
from home_player.providers.jellyfin import JellyfinProvider


def _mapper() -> JellyfinProvider:
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "t"
    return p


def _map(**raw):
    return _mapper()._map_item({"Id": "x1", "Name": "Name", **raw})


class TestSeriesMapping:
    def test_series_is_its_own_type(self):
        item = _map(Type="Series")
        assert item.type == ItemType.SERIES
        assert item.id == "jellyfin:series:x1"

    def test_series_only_opens_details(self):
        item = _map(Type="Series")
        assert [(c.type, c.value, c.requires) for c in item.actions] == [
            (ActionType.DETAILS, "jellyfin:series:x1", Capability.DETAILS),
        ]
        assert item.action.type == ActionType.DETAILS
        assert item.action.value == "jellyfin:series:x1"

    @pytest.mark.parametrize("kind", ["Movie", "Episode"])
    def test_movies_and_episodes_stay_playable(self, kind):
        item = _map(Type=kind)
        assert [c.type for c in item.actions] == [ActionType.URL, ActionType.DETAILS]
        assert item.actions[0].value == "/play/jellyfin/x1"
        assert item.action.type == ActionType.URL


class TestSharedMetadata:
    @pytest.mark.parametrize("kind", ["Movie", "Series", "Episode"])
    def test_lifted_when_upstream_has_it(self, kind):
        item = _map(Type=kind, CommunityRating=7.3, Genres=["Action", "Comedy"], OfficialRating="PG-13")
        assert item.metadata["rating"] == 73.0
        assert item.metadata["genres"] == ["Action", "Comedy"]
        assert item.metadata["certificate"] == "PG-13"

    @pytest.mark.parametrize("kind", ["Movie", "Series", "Episode"])
    def test_absent_rather_than_null(self, kind):
        item = _map(Type=kind, CommunityRating=None, Genres=[], OfficialRating=None)
        for key in ("rating", "genres", "certificate"):
            assert key not in item.metadata

    @pytest.mark.parametrize("raw, scaled", [(6.538, 65.4), (10, 100), (0.07, 0.7), (0, 0)])
    def test_rating_is_scaled_to_a_hundred(self, raw, scaled):
        assert _map(Type="Movie", CommunityRating=raw).metadata["rating"] == scaled


class TestEpisodeMetadata:
    def test_full_episode(self):
        item = _map(
            Type="Episode", Name="Pilot", SeriesName="Show", SeriesId="s1",
            ParentIndexNumber=2, IndexNumber=5, UserData={"Played": True},
        )
        assert item.metadata["series_id"] == "s1"
        assert item.metadata["season_number"] == 2
        assert item.metadata["episode_number"] == 5
        assert item.metadata["episode_title"] == "Pilot"
        assert item.metadata["played"] is True

    def test_season_and_episode_zero_are_real_numbers(self):
        item = _map(Type="Episode", ParentIndexNumber=0, IndexNumber=0)
        assert item.metadata["season_number"] == 0
        assert item.metadata["episode_number"] == 0

    def test_missing_fields_are_absent(self):
        item = _map(Type="Episode", UserData={"Played": False})
        for key in ("series_id", "season_number", "episode_number", "played"):
            assert key not in item.metadata

    def test_a_filename_is_not_an_episode_title(self):
        item = _map(Type="Episode", Name="Some.Show.S01E01.720p.WEB-DL.x264")
        assert "episode_title" not in item.metadata

    def test_a_movie_carries_no_episode_fields(self):
        item = _map(Type="Movie", SeriesId="s1", ParentIndexNumber=1, IndexNumber=1)
        for key in ("series_id", "season_number", "episode_number", "episode_title"):
            assert key not in item.metadata


class TestPlayed:
    def test_played_movie(self):
        assert _map(Type="Movie", UserData={"Played": True}).metadata["played"] is True

    def test_unplayed_movie_has_no_key(self):
        assert "played" not in _map(Type="Movie", UserData={"Played": False}).metadata
        assert "played" not in _map(Type="Movie").metadata


def _provider(handler) -> JellyfinProvider:
    p = JellyfinProvider()
    p._url = "http://jf"
    p._token = "t"
    p._user_id = "u1"
    p._clock = FakeClock()
    p._client = httpx.AsyncClient(base_url="http://jf", transport=httpx.MockTransport(handler))
    p._library_cache = {}
    p._library_fetches = {}
    p._ids_cache = None
    p._ids_fetch = None
    return p


class FakeClock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now


class Upstream:
    """A Jellyfin that serves a small library and counts how often it's asked."""

    def __init__(self):
        self.calls = 0
        self.fail = False
        self.params = None
        self.names = ["Heat"]

    def __call__(self, request: httpx.Request) -> httpx.Response:
        assert request.url.path == "/Items"
        self.calls += 1
        self.params = dict(request.url.params)
        if self.fail:
            return httpx.Response(500)
        kind = request.url.params["includeItemTypes"]
        return httpx.Response(200, json={
            "Items": [{"Id": n, "Name": n, "Type": kind} for n in self.names],
        })


class TestLibraryCache:
    async def test_fetches_the_whole_list_for_the_kind(self):
        upstream = Upstream()
        items = await _provider(upstream).library("series")
        assert [i.type for i in items] == [ItemType.SERIES]
        assert upstream.params["includeItemTypes"] == "Series"
        assert upstream.params["userId"] == "u1"
        assert upstream.params["recursive"] == "true"
        assert "Genres" in upstream.params["fields"]
        # A page size here would silently cut the list short.
        assert "limit" not in {k.lower() for k in upstream.params}

    async def test_paging_does_not_refetch(self):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        await p.library("movie")
        assert upstream.calls == 1

    async def test_each_kind_is_held_separately(self):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        await p.library("series")
        assert upstream.calls == 2

    async def test_callers_cannot_disturb_the_held_list(self):
        p = _provider(Upstream())
        (await p.library("movie")).clear()
        assert len(await p.library("movie")) == 1

    async def test_refetches_after_five_minutes(self):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        p._clock.now += 299
        await p.library("movie")
        assert upstream.calls == 1
        p._clock.now += 2
        upstream.names = ["Heat", "Alien"]
        assert len(await p.library("movie")) == 2
        assert upstream.calls == 2

    async def test_failed_refetch_serves_the_stale_list_and_warns(self, caplog):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        p._clock.now += 301
        upstream.fail = True
        with caplog.at_level(logging.WARNING):
            items = await p.library("movie")
        assert [i.title for i in items] == ["Heat"]
        assert any(r.levelno == logging.WARNING and "stale" in r.getMessage() for r in caplog.records)

    async def test_paging_through_an_outage_does_not_wait_on_every_page(self):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        p._clock.now += 301
        upstream.fail = True
        await p.library("movie")
        await p.library("movie")
        assert upstream.calls == 2

    async def test_recovers_once_the_upstream_is_back(self):
        upstream = Upstream()
        p = _provider(upstream)
        await p.library("movie")
        p._clock.now += 301
        upstream.fail = True
        await p.library("movie")
        upstream.fail = False
        upstream.names = ["Heat", "Alien"]
        p._clock.now += 31
        assert len(await p.library("movie")) == 2

    async def test_failure_with_nothing_held_raises_and_is_not_remembered(self):
        upstream = Upstream()
        upstream.fail = True
        p = _provider(upstream)
        with pytest.raises(httpx.HTTPStatusError):
            await p.library("movie")
        upstream.fail = False
        assert len(await p.library("movie")) == 1

    async def test_a_malformed_reply_counts_as_a_failure(self):
        calls = {"n": 0}

        def handler(request):
            calls["n"] += 1
            if calls["n"] == 1:
                return httpx.Response(200, json={"Items": [{"Id": "a", "Name": "Heat", "Type": "Movie"}]})
            return httpx.Response(200, json={"Error": "nope"})

        p = _provider(handler)
        await p.library("movie")
        p._clock.now += 301
        # Must not replace a good list with nothing.
        assert [i.title for i in await p.library("movie")] == ["Heat"]

    async def test_concurrent_requests_share_one_fetch(self):
        upstream = Upstream()
        p = _provider(upstream)
        results = await asyncio.gather(*(p.library("movie") for _ in range(5)))
        assert upstream.calls == 1
        assert all(len(r) == 1 for r in results)

    async def test_concurrent_requests_share_a_failure_too(self):
        upstream = Upstream()
        upstream.fail = True
        p = _provider(upstream)
        results = await asyncio.gather(
            *(p.library("movie") for _ in range(5)), return_exceptions=True
        )
        assert upstream.calls == 1
        assert all(isinstance(r, httpx.HTTPStatusError) for r in results)

    async def test_teardown_cancels_a_fetch_in_flight(self):
        release = asyncio.Event()

        async def handler(request):
            await release.wait()
            return httpx.Response(200, json={"Items": []})

        p = _provider(handler)
        pending = asyncio.create_task(p.library("movie"))
        await asyncio.sleep(0)
        await p.teardown()
        with pytest.raises(asyncio.CancelledError):
            await pending


def _episode(eid, season=None, index=None, season_name=None, **extra):
    raw = {"Id": eid, "Name": f"Ep {eid}", "Type": "Episode", "SeriesName": "Show", "SeriesId": "s1", **extra}
    if season is not None:
        raw["ParentIndexNumber"] = season
    if index is not None:
        raw["IndexNumber"] = index
    if season_name is not None:
        raw["SeasonName"] = season_name
    return raw


class Show:
    """A Jellyfin that answers the three calls behind one series screen."""

    def __init__(self, episodes=(), next_up=()):
        self.episodes = list(episodes)
        self.next_up = list(next_up)
        self.series = {"Id": "s1", "Name": "Show", "Type": "Series"}
        self.series_status = 200
        self.episodes_status = 200
        self.next_up_status = 200
        self.requests: dict[str, httpx.Request] = {}

    def __call__(self, request: httpx.Request) -> httpx.Response:
        path = request.url.path
        self.requests[path] = request
        if path == "/Items/s1":
            return httpx.Response(self.series_status, json=self.series)
        if path == "/Shows/s1/Episodes":
            return httpx.Response(self.episodes_status, json={"Items": self.episodes})
        if path == "/Shows/NextUp":
            return httpx.Response(self.next_up_status, json={"Items": self.next_up})
        return httpx.Response(404)


class TestSeriesDetail:
    async def test_asks_for_user_data_and_fields_in_one_episodes_call(self):
        show = Show([_episode("e1", 1, 1)])
        await _provider(show).series_detail("s1")
        params = show.requests["/Shows/s1/Episodes"].url.params
        assert params["userId"] == "u1"
        assert "Genres" in params["fields"]
        assert "Overview" in params["fields"]

    async def test_series_item_is_mapped(self):
        detail = await _provider(Show()).series_detail("s1")
        assert detail["series"].id == "jellyfin:series:s1"
        assert detail["seasons"] == []
        assert detail["next_up"] is None

    async def test_groups_and_orders_seasons_and_episodes(self):
        show = Show([
            _episode("s2e1", 2, 1),
            _episode("s1e3", 1, 3),
            _episode("s1e1", 1, 1),
            _episode("s1e2", 1, 2),
        ])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [s["number"] for s in seasons] == [1, 2]
        assert [e.id.rsplit(":", 1)[1] for e in seasons[0]["episodes"]] == ["s1e1", "s1e2", "s1e3"]

    async def test_specials_go_last_under_their_own_title(self):
        show = Show([_episode("sp", 0, 1), _episode("a", 1, 1), _episode("b", 2, 1)])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [(s["number"], s["title"]) for s in seasons] == [
            (1, "Season 1"), (2, "Season 2"), (0, "Specials"),
        ]

    async def test_an_episode_without_a_number_sorts_last_in_its_season(self):
        show = Show([_episode("none", 1), _episode("two", 1, 2), _episode("zero", 1, 0)])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [e.id.rsplit(":", 1)[1] for e in seasons[0]["episodes"]] == ["zero", "two", "none"]

    async def test_episodes_without_a_season_join_the_specials(self):
        # Live: Heroes has seven of these, all recap clips, alongside real seasons.
        show = Show([_episode("recap"), _episode("a", 1, 1)])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [(s["number"], s["title"]) for s in seasons] == [(1, "Season 1"), (0, "Specials")]

    async def test_a_show_with_no_season_numbers_at_all_is_one_season(self):
        # Live: The Pacific. Calling the whole show "Specials" would be wrong.
        show = Show([
            _episode("a", season_name="The Pacific Part 01"),
            _episode("b", season_name="The Pacific Part 02"),
        ])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [(s["number"], s["title"]) for s in seasons] == [(1, "Season 1")]
        assert [e.id.rsplit(":", 1)[1] for e in seasons[0]["episodes"]] == ["a", "b"]

    @pytest.mark.parametrize("names, expected", [
        (["Book One: Water", "Book One: Water"], "Book One: Water"),
        (["Säsong 1"], "Säsong 1"),
        (["Season 1"], "Season 1"),
        (["Season 01"], "Season 1"),
        # Each of these is what the live library actually returns.
        (["Season Unknown"], "Season 1"),
        (["Season 11", "Season 1"], "Season 1"),
        (["Season 4"], "Season 1"),
        (["E01 The Red Serpent", "E02 Sacramentum Gladiatorum"], "Season 1"),
        (["Band.Of.Brothers.2001.E01.Currahee.720p.HDDVD.x264-hV"], "Season 1"),
        ([None], "Season 1"),
    ])
    async def test_season_name_is_used_only_when_it_is_better(self, names, expected):
        show = Show([_episode(f"e{n}", 1, n, season_name=name) for n, name in enumerate(names)])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert seasons[0]["title"] == expected

    async def test_a_named_specials_season_keeps_its_name(self):
        show = Show([_episode("a", 0, 1, season_name="Behind the Scenes")])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert seasons[0]["title"] == "Behind the Scenes"

    async def test_junk_specials_name_falls_back(self):
        show = Show([_episode("a", 0, 1, season_name="Spartacus Gods of the Arena(2011)[720p].")])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert seasons[0]["title"] == "Specials"

    async def test_next_up_is_a_full_episode_id(self):
        show = Show(next_up=[{"Id": "abc", "Type": "Episode"}])
        detail = await _provider(show).series_detail("s1")
        assert detail["next_up"] == "jellyfin:episode:abc"
        params = show.requests["/Shows/NextUp"].url.params
        assert params["seriesId"] == "s1"
        assert params["userId"] == "u1"

    async def test_next_up_failure_alone_is_not_fatal(self):
        show = Show([_episode("a", 1, 1)])
        show.next_up_status = 500
        detail = await _provider(show).series_detail("s1")
        assert detail["next_up"] is None
        assert len(detail["seasons"]) == 1

    @pytest.mark.parametrize("status", [400, 404])
    async def test_unknown_series_is_none(self, status):
        # Jellyfin answers 404 to an unknown id and 400 to a malformed one.
        show = Show()
        show.series_status = status
        assert await _provider(show).series_detail("s1") is None

    async def test_an_id_that_is_not_a_series_is_none(self):
        # Live: the all-zero id answers 200 with the "Media Folders" root.
        show = Show()
        show.series["Type"] = "Movie"
        assert await _provider(show).series_detail("s1") is None

    async def test_series_lookup_failure_raises(self):
        show = Show()
        show.series_status = 500
        with pytest.raises(httpx.HTTPStatusError):
            await _provider(show).series_detail("s1")

    async def test_episodes_failure_raises(self):
        show = Show()
        show.episodes_status = 500
        with pytest.raises(httpx.HTTPStatusError):
            await _provider(show).series_detail("s1")


class TestGeneratedSeasonTitles:
    async def test_a_title_home_player_made_up_is_flagged(self):
        show = Show([_episode("sp", 0, 1), _episode("a", 1, 1, season_name="Season 1")])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert [(s["number"], s["title_generated"]) for s in seasons] == [(1, True), (0, True)]

    async def test_a_name_from_jellyfin_is_not_flagged(self):
        show = Show([_episode("a", 1, 1, season_name="Book One: Water")])
        seasons = (await _provider(show).series_detail("s1"))["seasons"]
        assert seasons[0]["title_generated"] is False
