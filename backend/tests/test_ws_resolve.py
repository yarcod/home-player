import json

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import (
    Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
)


class _FakeWS:
    def __init__(self):
        self.sent = []

    async def send_json(self, data):
        self.sent.append(data)


def _make_cache():
    c = RowCache()
    c.update("games", [Row(
        id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
        items=[Item(
            id="g:stream", title="S", type=ItemType.GAME,
            action=Action(type=ActionType.URL, value="placeholder"),
            actions=[
                ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
            ],
        )],
    )])
    return c


async def test_broadcast_emits_signal_only_no_payload():
    cache = _make_cache()
    app = create_app(cache=cache)
    ws = _FakeWS()
    app.state.ws_manager._connections.append(ws)
    # The app exposes the broadcast builder for testing.
    await app.state.broadcast_rows()
    assert len(ws.sent) == 1
    payload = ws.sent[0]
    # Lightweight refetch signal: type only, no row payload.
    assert payload == {"type": "rows_updated"}
    assert "rows" not in payload
    # serializable
    json.dumps(payload)


async def test_broadcast_deduped_on_unchanged_cache():
    cache = _make_cache()
    app = create_app(cache=cache)
    ws = _FakeWS()
    app.state.ws_manager._connections.append(ws)
    await app.state.broadcast_rows()
    await app.state.broadcast_rows()  # no cache change -> suppressed
    assert len(ws.sent) == 1
