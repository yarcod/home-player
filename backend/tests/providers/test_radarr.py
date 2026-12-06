import pytest
from unittest.mock import AsyncMock, patch

from home_player.models import CardStyle
from home_player.providers.radarr import RadarrProvider

CALENDAR_RESPONSE = [
    {
        "id": 201,
        "title": "Dune: Part Three",
        "year": 2026,
        "digitalRelease": "2026-06-15T00:00:00Z",
        "hasFile": False,
        "monitored": True,
        "images": [
            {"coverType": "poster", "remoteUrl": "http://img.example/dune3.jpg"},
            {"coverType": "fanart", "remoteUrl": "http://img.example/dune3-fan.jpg"},
        ],
    },
]


class TestRadarrProvider:
    @pytest.fixture
    async def provider(self):
        p = RadarrProvider()
        await p.setup({"url": "http://radarr:7878", "api_token": "test"})
        return p

    async def test_produces_upcoming_movies_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            assert len(rows) == 1
            assert rows[0].id == "upcoming-movies"
            assert rows[0].card_style == CardStyle.POSTER

    async def test_item_metadata(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            assert item.title == "Dune: Part Three"
            assert item.metadata["year"] == 2026
            assert item.metadata["status"] == "pending"

    async def test_images_use_proxy_urls(self, provider):
        """I8: Images should go through proxy, not use remote URLs directly."""
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            assert item.poster_url.startswith("/proxy/radarr/")
            assert item.image_url.startswith("/proxy/radarr/")

    async def test_movie_has_details_candidate_only(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=CALENDAR_RESPONSE):
            rows = await provider.poll()
            item = rows[0].items[0]
            reqs = [c.requires for c in item.actions]
            assert reqs == [Capability.DETAILS]
            assert item.actions[0].type == "details"
            assert item.actions[0].value == item.id
            assert Capability.PLAY_VIDEO not in reqs


class TestRadarrIdentity:
    """The composer joins sources on TMDB id, so the provider must emit it."""

    @pytest.fixture
    async def provider(self):
        p = RadarrProvider()
        await p.setup({"url": "http://radarr:7878", "api_token": "test"})
        return p

    async def _items(self, provider, payload):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=payload):
            rows = await provider.poll()
        return rows[0].items if rows else []

    async def test_movie_carries_its_tmdb_id(self, provider):
        items = await self._items(provider, [{
            "id": 1, "title": "Dune", "tmdbId": 438631, "year": 2021,
            "hasFile": False, "digitalRelease": "2026-09-01T00:00:00Z", "images": [],
        }])
        assert items[0].metadata["tmdb_id"] == 438631

    async def test_expected_date_is_exposed_for_ordering(self, provider):
        items = await self._items(provider, [{
            "id": 1, "title": "Dune", "tmdbId": 438631,
            "hasFile": False, "digitalRelease": "2026-09-01T00:00:00Z", "images": [],
        }])
        assert items[0].metadata["expected_at"] == "2026-09-01"

    async def test_physical_release_is_used_when_there_is_no_digital(self, provider):
        items = await self._items(provider, [{
            "id": 1, "title": "Dune", "tmdbId": 438631,
            "hasFile": False, "physicalRelease": "2026-10-05T00:00:00Z", "images": [],
        }])
        assert items[0].metadata["expected_at"] == "2026-10-05"

    async def test_movie_without_a_tmdb_id_omits_the_key(self, provider):
        # Absent, not null: the composer reads a missing id as "never merge",
        # and a null would need special-casing at every read.
        items = await self._items(provider, [{
            "id": 2, "title": "Unknown", "hasFile": False, "images": [],
        }])
        assert "tmdb_id" not in items[0].metadata

    async def test_movie_without_a_release_date_omits_expected_at(self, provider):
        items = await self._items(provider, [{
            "id": 2, "title": "Someday", "tmdbId": 5, "hasFile": False, "images": [],
        }])
        assert "expected_at" not in items[0].metadata


class TestRadarrWhyNotHere:
    """Radarr knows the difference between not-out, fetching, and looking."""

    @pytest.fixture
    async def provider(self):
        p = RadarrProvider()
        await p.setup({"url": "http://radarr:7878", "api_token": "test"})
        return p

    async def _items(self, provider, movies, queue_records=()):
        async def fake_get(path, **params):
            if "queue" in path:
                return {"records": list(queue_records)}
            return movies

        with patch.object(provider, "_get", new=fake_get):
            rows = await provider.poll()
        return rows[0].items if rows else []

    def _movie(self, **kw):
        base = dict(id=1, title="Minions & Monsters", tmdbId=1315772, hasFile=False,
                    isAvailable=True, monitored=True,
                    digitalRelease="2026-08-11T00:00:00Z", images=[])
        base.update(kw)
        return base

    async def test_released_and_monitored_but_absent_is_searching(self, provider):
        # The Minions case: Radarr wants it, cannot find it.
        items = await self._items(provider, [self._movie()])
        assert items[0].metadata["request_state"] == "searching"

    async def test_a_movie_in_the_queue_is_downloading(self, provider):
        items = await self._items(provider, [self._movie()],
                                  queue_records=[{"movie": {"id": 1}}])
        assert items[0].metadata["request_state"] == "downloading"

    async def test_a_downloaded_movie_is_available(self, provider):
        items = await self._items(provider, [self._movie(hasFile=True)])
        assert items[0].metadata["request_state"] == "available"

    async def test_an_unreleased_movie_claims_nothing(self, provider):
        # Not out yet: no state at all, so the card falls back to its date
        # rather than implying something is happening.
        items = await self._items(provider, [self._movie(isAvailable=False)])
        assert "request_state" not in items[0].metadata

    async def test_an_unmonitored_movie_claims_nothing(self, provider):
        items = await self._items(provider, [self._movie(monitored=False)])
        assert "request_state" not in items[0].metadata

    async def test_a_failing_queue_lookup_does_not_break_the_poll(self, provider):
        async def fake_get(path, **params):
            if "queue" in path:
                raise RuntimeError("queue down")
            return [self._movie()]

        with patch.object(provider, "_get", new=fake_get):
            rows = await provider.poll()
        # Degrades to "searching" rather than losing the row.
        assert rows[0].items[0].metadata["request_state"] == "searching"

    async def test_a_queued_film_off_the_calendar_still_shows(self, provider):
        # Released years ago, so not on the calendar, but on its way all the same.
        old = self._movie(id=808, title="The Super Mario Galaxy Movie", tmdbId=1, digitalRelease="2026-05-01")
        items = await self._items(provider, [], queue_records=[{"movieId": 808, "movie": old}])
        assert [i.title for i in items] == ["The Super Mario Galaxy Movie"]
        assert items[0].metadata["request_state"] == "downloading"

    async def test_a_queued_film_on_the_calendar_is_not_doubled(self, provider):
        items = await self._items(provider, [self._movie()],
                                  queue_records=[{"movie": self._movie()}])
        assert len(items) == 1

    async def test_queue_progress_is_keyed_by_tmdb(self, provider):
        record = {"movie": self._movie(), "status": "downloading", "size": 100, "sizeleft": 40,
                  "trackedDownloadState": "downloading", "trackedDownloadStatus": "ok"}

        async def fake_get(path, **params):
            assert params.get("includeMovie") == "true"
            return {"records": [record]}

        with patch.object(provider, "_get", new=fake_get):
            progress = await provider.queue_progress()
        assert progress["tmdb:1315772"]["percent"] == 60.0
        assert progress["tmdb:1315772"]["state"] == "downloading"
