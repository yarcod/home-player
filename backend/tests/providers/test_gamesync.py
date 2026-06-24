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
