from home_player.models import (
    Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
)
from home_player.resolve import resolve_item, resolve_rows


def _item(item_id, candidates):
    return Item(
        id=item_id,
        title=item_id,
        type=ItemType.GAME,
        action=Action(type=ActionType.URL, value="placeholder"),
        actions=candidates,
    )


class TestResolveItem:
    def test_picks_first_matching_candidate(self):
        item = _item("g", [
            ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
            ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
        ])
        out = resolve_item(item, {"play_video"})
        assert out is not None
        assert out.action.type == ActionType.URL
        assert out.action.value == "u"

    def test_prefers_higher_priority_candidate(self):
        item = _item("g", [
            ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
            ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
        ])
        out = resolve_item(item, {"moonlight", "play_video"})
        assert out.action.type == ActionType.MOONLIGHT
        assert out.action.value == "m"

    def test_drops_item_with_no_matching_candidate(self):
        item = _item("app", [
            ActionCandidate(type=ActionType.EXEC, value="firefox", requires=Capability.EXEC),
        ])
        assert resolve_item(item, {"play_video"}) is None

    def test_clears_candidate_list_in_output(self):
        item = _item("g", [
            ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
        ])
        out = resolve_item(item, {"play_video"})
        assert out.actions == []

    def test_legacy_item_without_candidates_passes_through(self):
        item = Item(
            id="legacy",
            title="legacy",
            type=ItemType.MOVIE,
            action=Action(type=ActionType.URL, value="jellyfin://play/x"),
        )
        out = resolve_item(item, {"play_video"})
        assert out is item

    def test_input_not_mutated_with_multiple_candidates(self):
        """Verify original item is untouched after resolution."""
        item = _item("g", [
            ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
            ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
        ])
        original_action_len = len(item.actions)
        original_action_value = item.action

        resolve_item(item, {"play_video"})

        # Original item must be unchanged
        assert len(item.actions) == original_action_len
        assert item.action == original_action_value


class TestResolveRows:
    def _row(self, items):
        return Row(id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET,
                   priority=50, items=items)

    def test_drops_unmatched_items(self):
        row = self._row([
            _item("playable", [
                ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
            ]),
            _item("exec_only", [
                ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
            ]),
        ])
        out = resolve_rows([row], {"play_video"})
        assert len(out) == 1
        assert [i.id for i in out[0].items] == ["playable"]

    def test_hides_emptied_rows(self):
        row = self._row([
            _item("exec_only", [
                ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
            ]),
        ])
        out = resolve_rows([row], {"play_video"})
        assert out == []

    def test_full_capabilities_keep_everything(self):
        row = self._row([
            _item("exec_only", [
                ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
            ]),
        ])
        out = resolve_rows([row], Capability.all())
        assert len(out) == 1
        assert out[0].items[0].action.type == ActionType.EXEC

    def test_resolve_rows_success_with_minimal_capabilities(self):
        """Verify row is returned with resolved item under minimal capability set."""
        row = self._row([
            _item("video", [
                ActionCandidate(type=ActionType.URL, value="jellyfin://play/123", requires=Capability.PLAY_VIDEO),
                ActionCandidate(type=ActionType.DETAILS, value="details", requires=Capability.DETAILS),
            ]),
        ])
        # Minimal cap set: only PLAY_VIDEO
        out = resolve_rows([row], {"play_video"})

        # Row should be returned (not hidden)
        assert len(out) == 1
        # Item should be present and resolved
        assert len(out[0].items) == 1
        resolved_item = out[0].items[0]
        # Should pick the first matching candidate (PLAY_VIDEO)
        assert resolved_item.action.type == ActionType.URL
        assert resolved_item.action.value == "jellyfin://play/123"
