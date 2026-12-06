from unittest.mock import AsyncMock, patch

from datetime import datetime, timezone

import httpx
import pytest

from home_player.models import CardStyle
from home_player.providers.sonarr import SonarrProvider

CALENDAR_RESPONSE = [
    {
        "id": 101,
        "seriesId": 5,
        "episodeNumber": 3,
        "seasonNumber": 2,
        "title": "The Confrontation",
        "series": {"title": "Severance", "images": [
            {"coverType": "poster", "remoteUrl": "http://img.example/poster.jpg"},
            {"coverType": "fanart", "remoteUrl": "http://img.example/fanart.jpg"},
        ]},
        "airDateUtc": "2025-04-01T02:00:00Z",
        "hasFile": False,
        "monitored": True,
    },
    {
        "id": 102,
        "seriesId": 8,
        "episodeNumber": 5,
        "seasonNumber": 1,
        "title": "The Heist",
        "series": {"title": "White Lotus", "images": []},
        "airDateUtc": "2025-04-03T02:00:00Z",
        "hasFile": True,
        "monitored": True,
    },
]


class TestSonarrProvider:
    @pytest.fixture
    async def provider(self):
        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        return p

    async def test_produces_upcoming_episodes_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            assert len(rows) == 1
            assert rows[0].id == "upcoming-episodes"
            assert rows[0].card_style == CardStyle.LANDSCAPE
            assert len(rows[0].items) == 2

    async def test_item_has_air_date_and_status(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            assert item.metadata["air_date"] == "2025-04-01"
            assert item.metadata["status"] == "pending"
            item2 = rows[0].items[1]
            assert item2.metadata["status"] == "downloaded"

    async def test_images_use_proxy_urls(self, provider):
        """I8: Images should go through proxy, not use remote URLs directly."""
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            assert item.poster_url.startswith("/proxy/sonarr/")
            assert item.image_url.startswith("/proxy/sonarr/")

    async def test_images_use_sonarrs_resized_covers(self, provider):
        # Sonarr keeps smaller copies beside each cover; the originals are far
        # larger than any card on the TV.
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            assert item.poster_url == "/proxy/sonarr/api/v3/mediacover/5/poster-500.jpg"
            assert item.image_url == "/proxy/sonarr/api/v3/mediacover/5/fanart-1280.jpg"

    async def test_episode_has_details_candidate_only(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            reqs = [c.requires for c in item.actions]
            assert reqs == [Capability.DETAILS]
            assert item.actions[0].type == "details"
            assert item.actions[0].value == item.id
            assert Capability.PLAY_VIDEO not in reqs


class TestSonarrIdentity:
    """Series join on TVDB id, falling back to TMDB."""

    @pytest.fixture
    async def provider(self):
        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        return p

    async def _items(self, provider, payload):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
            rows = await provider.poll()
        return rows[0].items if rows else []

    async def test_episode_carries_its_series_ids(self, provider):
        items = await self._items(provider, [{
            "id": 1, "seriesId": 9, "seasonNumber": 2, "episodeNumber": 4,
            "title": "The One", "airDateUtc": "2026-09-01T20:00:00Z", "hasFile": False,
            "series": {"title": "Bosch", "tvdbId": 121361, "tmdbId": 61667, "images": []},
        }])
        assert items[0].metadata["tvdb_id"] == 121361
        assert items[0].metadata["tmdb_id"] == 61667

    async def test_air_date_is_exposed_for_ordering(self, provider):
        items = await self._items(provider, [{
            "id": 1, "seriesId": 9, "seasonNumber": 1, "episodeNumber": 1,
            "title": "Pilot", "airDateUtc": "2026-09-01T20:00:00Z", "hasFile": False,
            "series": {"title": "Bosch", "tvdbId": 121361, "images": []},
        }])
        assert items[0].metadata["expected_at"] == "2026-09-01"

    async def test_series_without_ids_omits_the_keys(self, provider):
        items = await self._items(provider, [{
            "id": 2, "seriesId": 9, "seasonNumber": 1, "episodeNumber": 1,
            "title": "Pilot", "hasFile": False,
            "series": {"title": "Homemade", "images": []},
        }])
        assert "tvdb_id" not in items[0].metadata
        assert "tmdb_id" not in items[0].metadata


def _episode(ep_id, season, number, *, title="TBA", air="2026-11-05T09:00:00Z", has_file=False,
             series_id=5, series_title="Black Doves", tvdb=441315):
    return {
        "id": ep_id, "seriesId": series_id, "seasonNumber": season, "episodeNumber": number,
        "title": title, "airDateUtc": air, "hasFile": has_file,
        "series": {"title": series_title, "tvdbId": tvdb, "images": [
            {"coverType": "poster"}, {"coverType": "fanart"},
        ]},
    }


@pytest.fixture(autouse=True)
def _fixed_clock(monkeypatch):
    """The row's window is relative to today; the fixtures' air dates are not."""
    monkeypatch.setattr(
        "home_player.providers.sonarr._now",
        lambda: datetime(2026, 11, 3, tzinfo=timezone.utc),
    )


class TestSonarrCalendarRequest:
    async def test_asks_for_the_series_alongside_each_episode(self):
        """Without it the calendar has no title, art or ids to show."""
        seen = []

        def handler(request: httpx.Request) -> httpx.Response:
            seen.append(request)
            return httpx.Response(200, json=[_episode(1, 2, 1)])

        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        await p._client.aclose()
        p._client = httpx.AsyncClient(base_url="http://sonarr:8989",
                                      transport=httpx.MockTransport(handler))
        rows = await p.poll()
        await p.teardown()

        assert seen[0].url.path == "/api/v3/calendar"
        assert seen[0].url.params["includeSeries"] == "true"
        assert rows[0].items[0].title == "Black Doves"


class TestSonarrWindow:
    """Near episodes decide who is shown; the whole season decides what it says."""

    @pytest.fixture
    async def provider(self):
        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        return p

    async def _items(self, provider, payload):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
            rows = await provider.poll()
        return rows[0].items if rows else []

    async def test_counts_episodes_beyond_the_rows_window(self, provider):
        weekly = [
            _episode(n, 3, n, air=f"2026-11-{day}T08:00:00Z")
            for n, day in enumerate((11, 11, 18, 25), start=1)
        ]
        items = await self._items(provider, weekly)
        assert items[0].subtitle == "Season 3, 4 episodes"
        assert items[0].metadata["expected_at"] == "2026-11-11"

    async def test_a_series_with_nothing_near_stays_off_the_row(self, provider):
        assert await self._items(
            provider, [_episode(1, 3, 1, air="2026-12-20T08:00:00Z")]
        ) == []


class TestSonarrSeriesCards:
    """One card per series, saying in plain words what it stands for."""

    @pytest.fixture
    async def provider(self):
        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        return p

    async def _items(self, provider, payload):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
            rows = await provider.poll()
        return rows[0].items if rows else []

    async def test_a_season_dropping_at_once_is_one_card(self, provider):
        items = await self._items(provider, [_episode(n, 2, n) for n in range(1, 7)])
        assert len(items) == 1
        assert items[0].title == "Black Doves"
        assert items[0].subtitle == "Season 2, 6 episodes"
        assert items[0].metadata["expected_at"] == "2026-11-05"
        assert items[0].metadata["tvdb_id"] == 441315

    async def test_a_season_card_carries_the_counts_its_subtitle_says(self, provider):
        items = await self._items(provider, [_episode(n, 2, n) for n in range(1, 7)])
        md = items[0].metadata
        assert (md["season_number"], md["season_count"], md["episode_count"]) == (2, 1, 6)

    async def test_a_card_across_seasons_has_a_season_count_but_no_number(self, provider):
        items = await self._items(provider, [_episode(1, 1, 1), _episode(2, 2, 1)])
        md = items[0].metadata
        assert (md["season_count"], md["episode_count"]) == (2, 2)
        assert "season_number" not in md

    async def test_a_lone_episode_card_carries_no_counts(self, provider):
        items = await self._items(provider, [_episode(1, 22, 10, title="The Final")])
        assert not {"season_count", "episode_count", "season_number"} & set(items[0].metadata)

    async def test_a_lone_episode_with_a_real_title_names_it(self, provider):
        items = await self._items(provider, [_episode(1, 22, 10, title="The Final")])
        assert items[0].subtitle == "S22 E10 · The Final"

    @pytest.mark.parametrize("placeholder", ["TBA", "tba", " TBA ", "TBD", "", None, "Episode 4"])
    async def test_a_placeholder_title_is_never_shown(self, provider, placeholder):
        items = await self._items(provider, [_episode(1, 13, 4, title=placeholder)])
        assert items[0].subtitle == "S13 E4"

    async def test_the_date_is_the_soonest_episode_on_a_weekly_show(self, provider):
        items = await self._items(provider, [
            _episode(2, 13, 5, air="2026-11-12T23:00:00Z"),
            _episode(1, 13, 4, air="2026-11-05T23:00:00Z"),
        ])
        assert items[0].subtitle == "Season 13, 2 episodes"
        assert items[0].metadata["expected_at"] == "2026-11-05"
        assert items[0].metadata["air_date"] == "2026-11-05"

    async def test_episodes_spanning_seasons_are_counted_as_such(self, provider):
        items = await self._items(provider, [_episode(1, 2, 8), _episode(2, 3, 1)])
        assert items[0].subtitle == "2 seasons, 2 episodes"

    async def test_each_series_gets_its_own_card(self, provider):
        items = await self._items(provider, [
            _episode(1, 2, 1),
            _episode(2, 13, 4, series_id=6, series_title="Taskmaster (SE)", tvdb=325248),
        ])
        assert [i.title for i in items] == ["Black Doves", "Taskmaster (SE)"]
        assert len({i.id for i in items}) == 2

    async def test_one_file_does_not_make_the_series_arrived(self, provider):
        items = await self._items(provider, [
            _episode(1, 13, 4, air="2026-11-05T23:00:00Z", has_file=True),
            _episode(2, 13, 5, air="2026-11-12T23:00:00Z", title="Real Title"),
        ])
        metadata = items[0].metadata
        assert metadata["status"] == "pending"
        assert metadata["episodes_to_come"] == 1
        # Describes what is still coming, not the episode that is already here.
        assert items[0].subtitle == "S13 E5 · Real Title"
        assert metadata["expected_at"] == "2026-11-12"

    async def test_every_file_present_is_an_arrival(self, provider):
        items = await self._items(provider, [
            _episode(1, 2, 1, has_file=True), _episode(2, 2, 2, has_file=True),
        ])
        assert items[0].metadata["status"] == "downloaded"
        assert items[0].metadata["episodes_to_come"] == 0
        assert items[0].subtitle == "Season 2, 2 episodes"

    async def test_an_entry_with_no_series_is_dropped_not_shown_as_unknown(self, provider):
        bare = _episode(1, 2, 1)
        del bare["series"]
        assert await self._items(provider, [bare]) == []


class TestSonarrQueue:
    @pytest.fixture
    async def provider(self):
        p = SonarrProvider()
        await p.setup({"url": "http://sonarr:8989", "api_token": "test"})
        return p

    SERIES = {"id": 9, "title": "Bluey", "tvdbId": 353546, "images": []}

    def _record(self, episode_number, **kw):
        record = {"seriesId": 9, "series": self.SERIES, "status": "downloading",
                  "trackedDownloadState": "downloading", "trackedDownloadStatus": "ok",
                  "size": 100, "sizeleft": 50,
                  "episode": {"seasonNumber": 1, "episodeNumber": episode_number,
                              "airDateUtc": "2018-10-01T00:00:00Z", "title": "Magic Xylophone"}}
        record.update(kw)
        return record

    async def _poll(self, provider, calendar, records):
        async def fake_get(path, **params):
            return {"records": records} if "queue" in path else calendar

        with patch.object(provider, "_get", new=fake_get):
            return await provider.poll()

    async def test_a_back_catalogue_series_coming_down_gets_a_card(self, provider):
        rows = await self._poll(provider, [], [self._record(1), self._record(2)])
        [item] = rows[0].items
        assert item.title == "Bluey"
        assert item.metadata["request_state"] == "downloading"
        assert item.metadata["tvdb_id"] == 353546

    async def test_a_calendar_series_in_the_queue_is_downloading(self, provider):
        calendar = [{"id": 1, "seriesId": 9, "seasonNumber": 3, "episodeNumber": 1,
                     "series": self.SERIES, "airDateUtc": "2099-01-01T00:00:00Z", "hasFile": False}]
        rows = await self._poll(provider, calendar, [self._record(1)])
        [item] = rows[0].items
        assert item.metadata["request_state"] == "downloading"

    async def test_queue_progress_sums_a_series(self, provider):
        async def fake_get(path, **params):
            assert params.get("includeSeries") == "true"
            return {"records": [self._record(1, sizeleft=100), self._record(2, sizeleft=0)]}

        with patch.object(provider, "_get", new=fake_get):
            progress = await provider.queue_progress()
        assert progress == {"tvdb:353546": {"state": "downloading", "percent": 50.0, "seconds_left": None}}
