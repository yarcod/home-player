import pytest

from home_player.cache import RowCache
from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row
from home_player.providers.favorites import FavoritesProvider


@pytest.fixture
def cache_with_items():
    cache = RowCache()
    cache.update("jellyfin", [Row(
        id="continue-watching",
        title="Continue Watching",
        card_style=CardStyle.LANDSCAPE_INSET,
        priority=10,
        items=[
            Item(id="jellyfin:movie:abc", title="Dune", type=ItemType.MOVIE,
                 action=Action(type=ActionType.URL, value="test")),
            Item(id="jellyfin:episode:def", title="Severance", type=ItemType.EPISODE,
                 action=Action(type=ActionType.URL, value="test")),
        ],
    )])
    cache.update("gamesync", [Row(
        id="games",
        title="Games",
        card_style=CardStyle.LANDSCAPE_INSET,
        priority=50,
        items=[
            Item(id="gamesync:steam-123", title="Elden Ring", type=ItemType.GAME,
                 action=Action(type=ActionType.EXEC, value="test")),
        ],
    )])
    return cache


class TestFavoritesProvider:
    @pytest.fixture
    async def provider(self, cache_with_items):
        p = FavoritesProvider()
        await p.setup({
            "items": ["jellyfin:movie:abc", "gamesync:steam-123", "nonexistent:xyz"],
            "_cache": cache_with_items,
        })
        return p

    async def test_resolves_existing_items(self, provider):
        rows = await provider.poll()
        assert len(rows) == 1
        assert rows[0].id == "favorites"
        assert len(rows[0].items) == 2
        titles = {i.title for i in rows[0].items}
        assert "Dune" in titles
        assert "Elden Ring" in titles

    async def test_empty_favorites_returns_empty(self):
        p = FavoritesProvider()
        await p.setup({"items": [], "_cache": RowCache()})
        rows = await p.poll()
        assert rows == []
