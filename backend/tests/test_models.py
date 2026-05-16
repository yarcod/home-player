from home_player.models import Action, ActionType, CardStyle, Item, Row


class TestAction:
    def test_exec_action(self):
        a = Action(type=ActionType.EXEC, value="moonlight stream 192.168.1.50 Elden Ring")
        assert a.type == ActionType.EXEC
        assert a.value == "moonlight stream 192.168.1.50 Elden Ring"

    def test_url_action(self):
        a = Action(type=ActionType.URL, value="jellyfin://play/abc123")
        assert a.type == ActionType.URL


class TestItem:
    def test_minimal_item(self):
        item = Item(
            id="jellyfin:movie:abc123",
            title="Dune: Part Two",
            type="movie",
            action=Action(type=ActionType.URL, value="jellyfin://play/abc123"),
        )
        assert item.id == "jellyfin:movie:abc123"
        assert item.subtitle is None
        assert item.progress is None
        assert item.metadata == {}

    def test_full_item(self):
        item = Item(
            id="jellyfin:episode:xyz",
            title="Severance",
            subtitle='S2 E7 \u00b7 "Farewell"',
            type="episode",
            image_url="/proxy/jellyfin/Items/xyz/Images/Backdrop",
            poster_url="/proxy/jellyfin/Items/xyz/Images/Primary",
            logo_url="/proxy/jellyfin/Items/xyz/Images/Logo",
            progress=0.45,
            metadata={"runtime_minutes": 52, "year": 2025},
            action=Action(type=ActionType.URL, value="jellyfin://play/xyz"),
        )
        assert item.progress == 0.45
        assert item.metadata["runtime_minutes"] == 52


class TestRow:
    def test_row_with_items(self):
        item = Item(
            id="test:1",
            title="Test",
            type="movie",
            action=Action(type=ActionType.URL, value="test://1"),
        )
        row = Row(
            id="continue-watching",
            title="Continue Watching",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=10,
            items=[item],
        )
        assert row.id == "continue-watching"
        assert row.card_style == CardStyle.LANDSCAPE_INSET
        assert len(row.items) == 1

    def test_empty_row(self):
        row = Row(id="empty", title="Empty", card_style=CardStyle.POSTER, priority=99, items=[])
        assert len(row.items) == 0
