import pytest
from unittest.mock import AsyncMock, patch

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
