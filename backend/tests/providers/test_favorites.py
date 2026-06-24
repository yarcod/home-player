import pytest

from home_player.cache import RowCache
from home_player.models import Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row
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
        p = FavoritesProvider(cache=cache_with_items)
        await p.setup({
            "items": ["jellyfin:movie:abc", "gamesync:steam-123", "nonexistent:xyz"],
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
        p = FavoritesProvider(cache=RowCache())
        await p.setup({"items": []})
        rows = await p.poll()
        assert rows == []

    async def test_feedback_loop_prevention(self):
        """Favorites row should not include items from its own output."""
        cache = RowCache()
        # Simulate favorites' own output already in cache
        cache.update("favorites", [Row(
            id="favorites",
            title="Favorites",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=5,
            items=[
                Item(id="jellyfin:movie:abc", title="Dune", type=ItemType.MOVIE,
                     action=Action(type=ActionType.URL, value="test")),
            ],
        )])
        # Also have a non-favorites row with the same item
        cache.update("jellyfin", [Row(
            id="continue-watching",
            title="Continue Watching",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=10,
            items=[
                Item(id="jellyfin:movie:abc", title="Dune", type=ItemType.MOVIE,
                     action=Action(type=ActionType.URL, value="test")),
            ],
        )])
        p = FavoritesProvider(cache=cache)
        await p.setup({"items": ["jellyfin:movie:abc"]})
        rows = await p.poll()
        assert len(rows) == 1
        # Should resolve from continue-watching, not from favorites row
        assert len(rows[0].items) == 1
        assert rows[0].items[0].title == "Dune"


async def test_favorite_preserves_action_candidates():
    cache = RowCache()
    cache.update("games", [Row(
        id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
        items=[Item(
            id="gamesync:steam-1", title="Elden Ring", type=ItemType.GAME,
            action=Action(type=ActionType.MOONLIGHT, value="m"),
            actions=[
                ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                ActionCandidate(type=ActionType.DETAILS, value="gamesync:steam-1", requires=Capability.DETAILS),
            ],
        )],
    )])
    p = FavoritesProvider(cache=cache)
    await p.setup({"items": ["gamesync:steam-1"]})
    rows = await p.poll()
    fav = rows[0].items[0]
    assert [c.requires for c in fav.actions] == [Capability.MOONLIGHT, Capability.DETAILS]
