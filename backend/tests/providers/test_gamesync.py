import pytest
from unittest.mock import AsyncMock, patch

from home_player.models import CardStyle
from home_player.providers.gamesync import GameSyncProvider

GAMES_RESPONSE = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
        },
    ],
}


class TestGameSyncProvider:
    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def test_produces_games_row(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            assert len(rows) == 1
            assert rows[0].id == "games"
            assert rows[0].card_style == CardStyle.LANDSCAPE_INSET

    async def test_installed_game_launches_moonlight(self, provider):
        from home_player.models import ActionType as _AT
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = next(i for i in rows[0].items if "Elden" in i.title)
            assert elden.actions[0].type == _AT.MOONLIGHT
            assert elden.actions[0].value == "gaming-01\tElden Ring"
            assert "\t" in elden.actions[0].value
            assert "moonlight" not in elden.actions[0].value

    async def test_uninstalled_game_state_is_not_installed(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            fortnite = next(i for i in rows[0].items if "Fortnite" in i.title)
            assert fortnite.metadata["state"] == "not_installed"

    async def test_game_metadata_includes_gpu_profile(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = rows[0].items[0]
            assert elden.metadata["gpu_profile"] == "Q-12C"

    async def test_installed_game_has_moonlight_then_details(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = next(i for i in rows[0].items if "Elden" in i.title)
            reqs = [c.requires for c in elden.actions]
            assert reqs == [Capability.MOONLIGHT, Capability.DETAILS]
            assert elden.actions[0].type == "moonlight"
            assert elden.actions[0].value == "gaming-01\tElden Ring"
            assert "\t" in elden.actions[0].value
            assert "moonlight" not in elden.actions[0].value
            assert elden.actions[1].type == "details"
            assert elden.actions[1].value == elden.id
            assert Capability.PLAY_VIDEO not in reqs

    async def test_uninstalled_game_has_details_only(self, provider):
        from home_player.models import Capability
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            fortnite = next(i for i in rows[0].items if "Fortnite" in i.title)
            reqs = [c.requires for c in fortnite.actions]
            assert reqs == [Capability.DETAILS]
            assert fortnite.actions[0].type == "details"


GAMES_RESPONSE_ENRICHED = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "platform": "windows",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
            "emulator": None,
            "family_shared": False,
            "description": "Rise, Tarnished.",
            "genres": ["RPG", "Adventure"],
            "release_year": 2022,
            "rating": 89.5,
            "backdrop_url": "/backdrops/steam-12345.jpg",
            "logo_url": "/logos/steam-12345.png",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "platform": "windows",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
            "emulator": None,
            "family_shared": False,
            "description": None,
            "genres": [],
            "release_year": None,
            "rating": None,
            "backdrop_url": None,
            "logo_url": None,
        },
    ],
}


class TestGameSyncEnrichment:
    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def _poll(self, provider, response):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=response):
            rows = await provider.poll()
        return rows[0].items

    async def test_art_urls_route_through_backend_proxy(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/backdrops/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url == "/proxy/gamesync/logos/steam-12345.png"

    async def test_image_url_falls_back_to_cover_without_backdrop(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        assert fortnite.image_url == "/proxy/gamesync/covers/epic-67890.jpg"
        assert fortnite.logo_url is None
        assert fortnite.metadata["has_backdrop"] is False

    async def test_empty_string_backdrop_is_not_has_backdrop(self, provider):
        # `_proxy_url("")` treats an empty string as absent (falls back to cover),
        # so `has_backdrop` must agree — otherwise the flag would falsely claim
        # a backdrop while the cover is what actually renders (letterboxing).
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "steam-2", "name": "Hollow Knight", "source": "steam",
                "cover_url": "/covers/hollow-knight.jpg", "state": "installed",
                "sunshine_app_name": "Hollow Knight", "gpu_profile_recommended": None,
                "backdrop_url": "",
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].metadata["has_backdrop"] is False
        assert items[0].image_url == "/proxy/gamesync/covers/hollow-knight.jpg"

    async def test_enrichment_fields_land_in_metadata(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.metadata["description"] == "Rise, Tarnished."
        assert elden.metadata["genres"] == ["RPG", "Adventure"]
        assert elden.metadata["year"] == 2022
        assert elden.metadata["rating"] == 89.5
        assert elden.metadata["has_backdrop"] is True

    async def test_unenriched_game_omits_enrichment_keys(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        for key in ("description", "genres", "year", "rating"):
            assert key not in fortnite.metadata

    async def test_thin_fixture_still_maps_with_proxied_cover(self, provider):
        # Degraded case: pre-enrichment payload (no new fields at all).
        items = await self._poll(provider, GAMES_RESPONSE)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url is None
        assert elden.metadata["has_backdrop"] is False

    async def test_null_cover_yields_no_image(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "gog-1", "name": "Cyberpunk 2077", "source": "gog",
                "cover_url": None, "state": "installed",
                "sunshine_app_name": "Cyberpunk 2077",
                "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].image_url is None
        assert items[0].poster_url is None

    async def test_absolute_urls_pass_through_unproxied(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "steam-1", "name": "Hades", "source": "steam",
                "cover_url": "https://cdn.example/hades.jpg", "state": "installed",
                "sunshine_app_name": "Hades", "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].poster_url == "https://cdn.example/hades.jpg"
