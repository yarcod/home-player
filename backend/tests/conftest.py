import pytest

from home_player.cache import RowCache
from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row


@pytest.fixture
def sample_item() -> Item:
    return Item(
        id="jellyfin:movie:abc",
        title="Test Movie",
        type=ItemType.MOVIE,
        image_url="/proxy/jellyfin/Items/abc/Images/Backdrop",
        action=Action(type=ActionType.URL, value="jellyfin://play/abc"),
    )


@pytest.fixture
def sample_row(sample_item) -> Row:
    return Row(
        id="continue-watching",
        title="Continue Watching",
        card_style=CardStyle.LANDSCAPE_INSET,
        priority=10,
        items=[sample_item],
    )


@pytest.fixture
def populated_cache(sample_row) -> RowCache:
    cache = RowCache()
    cache.update("test", [sample_row])
    return cache
