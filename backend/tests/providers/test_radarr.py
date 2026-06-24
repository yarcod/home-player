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
