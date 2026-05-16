from home_player.cache import RowCache
from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row


def _make_row(id: str, priority: int = 50, items: list | None = None) -> Row:
    return Row(
        id=id, title=id, card_style=CardStyle.POSTER, priority=priority,
        items=items or [],
    )


def _make_item(id: str, title: str = "Test") -> Item:
    return Item(
        id=id, title=title, type=ItemType.APP,
        action=Action(type=ActionType.EXEC, value="test"),
    )


class TestRowCache:
    def test_update_and_get_all(self):
        cache = RowCache()
        cache.update("provider-a", [_make_row("row-1", 20), _make_row("row-2", 10)])
        rows = cache.get_all()
        assert len(rows) == 2
        assert rows[0].id == "row-2"
        assert rows[1].id == "row-1"

    def test_get_by_id(self):
        cache = RowCache()
        cache.update("p", [_make_row("my-row")])
        assert cache.get("my-row") is not None
        assert cache.get("missing") is None

    def test_update_replaces_provider_rows(self):
        cache = RowCache()
        cache.update("p", [_make_row("old")])
        cache.update("p", [_make_row("new")])
        assert cache.get("old") is None
        assert cache.get("new") is not None

    def test_multiple_providers_merge(self):
        cache = RowCache()
        cache.update("a", [_make_row("row-a", 10)])
        cache.update("b", [_make_row("row-b", 20)])
        rows = cache.get_all()
        assert len(rows) == 2
        assert rows[0].id == "row-a"

    def test_ordering_by_config(self):
        cache = RowCache()
        cache.update("a", [_make_row("games", 50)])
        cache.update("b", [_make_row("continue-watching", 50)])
        rows = cache.get_all(order=["continue-watching", "games"])
        assert rows[0].id == "continue-watching"
        assert rows[1].id == "games"

    def test_empty_rows_filtered(self):
        cache = RowCache()
        cache.update("a", [_make_row("empty")])
        rows = cache.get_all(hide_empty=True)
        assert len(rows) == 0

    def test_wildcard_ordering(self):
        """I4: Wildcard patterns like 'genre:*' should match rows with that prefix."""
        cache = RowCache()
        cache.update("a", [_make_row("genre:action", 100)])
        cache.update("b", [_make_row("genre:comedy", 100)])
        cache.update("c", [_make_row("apps", 80)])
        rows = cache.get_all(order=["apps", "genre:*"])
        assert rows[0].id == "apps"
        assert rows[1].id in ("genre:action", "genre:comedy")
        assert rows[2].id in ("genre:action", "genre:comedy")

    def test_same_id_rows_merged(self):
        """I2: Two providers emitting same row ID should merge items."""
        cache = RowCache()
        cache.update("desktop", [_make_row("apps", 80, [_make_item("desktop:firefox", "Firefox")])])
        cache.update("waydroid", [_make_row("apps", 80, [_make_item("waydroid:netflix", "Netflix")])])
        rows = cache.get_all()
        # Should merge into one row
        apps_rows = [r for r in rows if r.id == "apps"]
        assert len(apps_rows) == 1
        assert len(apps_rows[0].items) == 2
        titles = {i.title for i in apps_rows[0].items}
        assert titles == {"Firefox", "Netflix"}

    def test_merged_row_accessible_by_get(self):
        """I2: get() should return merged row."""
        cache = RowCache()
        cache.update("a", [_make_row("apps", 80, [_make_item("a:1")])])
        cache.update("b", [_make_row("apps", 80, [_make_item("b:1")])])
        row = cache.get("apps")
        assert row is not None
        assert len(row.items) == 2
