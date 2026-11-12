from __future__ import annotations

from home_player.cache import RowCache
from home_player.models import CardStyle, Item, Row
from home_player.providers import Provider


class FavoritesProvider(Provider):
    id = "favorites"
    poll_interval = 5

    def __init__(self, cache: RowCache | None = None):
        self._cache: RowCache | None = cache

    async def setup(self, config: dict) -> None:
        self._item_ids: list[str] = config.get("items", [])
        # Accept cache from constructor (preferred) or config (legacy fallback)
        if self._cache is None:
            self._cache = config["_cache"]

    async def poll(self) -> list[Row]:
        if not self._item_ids:
            return []

        resolved: list[Item] = []
        all_rows = self._cache.get_all()
        item_index: dict[str, Item] = {}
        for row in all_rows:
            if row.id == "favorites":
                continue  # Skip our own output to prevent feedback loop
            for item in row.items:
                item_index[item.id] = item

        for fav_id in self._item_ids:
            if fav_id in item_index:
                resolved.append(item_index[fav_id])

        if not resolved:
            return []
        return [Row(
            id="favorites",
            title="Favorites",
            title_key="row-favorites",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=5,
            items=resolved,
        )]
