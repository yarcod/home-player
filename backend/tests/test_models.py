import pytest
from pydantic import ValidationError

from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row, ActionCandidate, Capability


class TestAction:
    def test_exec_action(self):
        a = Action(type=ActionType.EXEC, value="moonlight stream 192.168.1.50 Elden Ring")
        assert a.type == ActionType.EXEC
        assert a.value == "moonlight stream 192.168.1.50 Elden Ring"

    def test_url_action(self):
        a = Action(type=ActionType.URL, value="jellyfin://play/abc123")
        assert a.type == ActionType.URL


class TestItemType:
    def test_all_types_valid(self):
        for t in ("episode", "movie", "game", "app", "upcoming"):
            assert ItemType(t) == t

    def test_invalid_type_rejected(self):
        with pytest.raises(ValidationError):
            Item(
                id="test:1",
                title="Test",
                type="invalid_type",
                action=Action(type=ActionType.URL, value="test://1"),
            )


class TestItem:
    def test_minimal_item(self):
        item = Item(
            id="jellyfin:movie:abc123",
            title="Dune: Part Two",
            type=ItemType.MOVIE,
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
            subtitle='S2 E7 · "Farewell"',
            type=ItemType.EPISODE,
            image_url="/proxy/jellyfin/Items/xyz/Images/Backdrop",
            poster_url="/proxy/jellyfin/Items/xyz/Images/Primary",
            logo_url="/proxy/jellyfin/Items/xyz/Images/Logo",
            progress=0.45,
            metadata={"runtime_minutes": 52, "year": 2025},
            action=Action(type=ActionType.URL, value="jellyfin://play/xyz"),
        )
        assert item.progress == 0.45
        assert item.metadata["runtime_minutes"] == 52

    def test_progress_out_of_range_rejected(self):
        with pytest.raises(ValidationError):
            Item(
                id="test:1",
                title="Test",
                type=ItemType.MOVIE,
                progress=1.5,
                action=Action(type=ActionType.URL, value="test://1"),
            )


class TestItemActions:
    def test_actions_default_empty(self):
        item = Item(
            id="x:1",
            title="X",
            type=ItemType.MOVIE,
            action=Action(type=ActionType.URL, value="x://1"),
        )
        assert item.actions == []

    def test_actions_ordered_candidates(self):
        item = Item(
            id="g:1",
            title="Game",
            type=ItemType.GAME,
            action=Action(type=ActionType.URL, value="g://1"),
            actions=[
                ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
            ],
        )
        assert len(item.actions) == 2
        assert item.actions[0].requires == "moonlight"
        assert item.actions[1].requires == "play_video"


class TestRow:
    def test_row_with_items(self):
        item = Item(
            id="test:1",
            title="Test",
            type=ItemType.MOVIE,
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


class TestCapability:
    def test_vocabulary_exact(self):
        assert Capability.PLAY_VIDEO == "play_video"
        assert Capability.EXEC == "exec"
        assert Capability.DBUS == "dbus"
        assert Capability.MOONLIGHT == "moonlight"
        assert Capability.DETAILS == "details"

    def test_all_returns_full_set(self):
        assert Capability.all() == {
            "play_video", "exec", "dbus", "moonlight", "details"
        }


class TestActionCandidate:
    def test_url_candidate_requires_play_video(self):
        c = ActionCandidate(
            type=ActionType.URL,
            value="https://jf/stream.m3u8",
            requires=Capability.PLAY_VIDEO,
        )
        assert c.type == ActionType.URL
        assert c.requires == "play_video"

    def test_moonlight_candidate(self):
        c = ActionCandidate(
            type=ActionType.MOONLIGHT,
            value="moonlight stream gaming Elden Ring",
            requires=Capability.MOONLIGHT,
        )
        assert c.type == "moonlight"
        assert c.requires == "moonlight"

    def test_details_candidate(self):
        c = ActionCandidate(
            type=ActionType.DETAILS,
            value="jellyfin:movie:abc",
            requires=Capability.DETAILS,
        )
        assert c.type == "details"
        assert c.requires == "details"
