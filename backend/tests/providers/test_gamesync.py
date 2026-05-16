import pytest
from unittest.mock import AsyncMock, patch

from home_player.models import ActionType, CardStyle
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
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = next(i for i in rows[0].items if "Elden" in i.title)
            assert elden.action.type == ActionType.EXEC
            assert "moonlight" in elden.action.value

    async def test_uninstalled_game_has_install_action(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            fortnite = next(i for i in rows[0].items if "Fortnite" in i.title)
            assert fortnite.metadata["state"] == "not_installed"

    async def test_game_metadata_includes_gpu_profile(self, provider):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
            rows = await provider.poll()
            elden = rows[0].items[0]
            assert elden.metadata["gpu_profile"] == "Q-12C"
