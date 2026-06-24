import pytest
from httpx import ASGITransport, AsyncClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import (
    Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
)


@pytest.fixture
def cache():
    c = RowCache()
    c.update("games", [Row(
        id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
        items=[
            Item(
                id="g:stream", title="Streamable", type=ItemType.GAME,
                action=Action(type=ActionType.URL, value="placeholder"),
                actions=[
                    ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                    ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
                ],
            ),
            Item(
                id="g:exec", title="Local Only", type=ItemType.APP,
                action=Action(type=ActionType.URL, value="placeholder"),
                actions=[
                    ActionCandidate(type=ActionType.EXEC, value="firefox", requires=Capability.EXEC),
                ],
            ),
        ],
    )])
    return c


@pytest.fixture
def app(cache):
    return create_app(cache=cache)


@pytest.fixture
async def client(app):
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


class TestRowsCapabilities:
    async def test_play_video_only_drops_exec_item(self, client):
        resp = await client.get("/rows", headers={"X-Client-Capabilities": "play_video"})
        data = resp.json()
        assert len(data) == 1
        ids = [i["id"] for i in data[0]["items"]]
        assert ids == ["g:stream"]
        assert data[0]["items"][0]["action"] == {"type": "url", "value": "u"}

    async def test_output_never_contains_candidate_list(self, client):
        resp = await client.get("/rows", headers={"X-Client-Capabilities": "play_video"})
        item = resp.json()[0]["items"][0]
        assert "actions" not in item

    async def test_full_capabilities_prefers_moonlight(self, client):
        resp = await client.get(
            "/rows", headers={"X-Client-Capabilities": "play_video,exec,dbus,moonlight"}
        )
        stream = next(i for i in resp.json()[0]["items"] if i["id"] == "g:stream")
        assert stream["action"] == {"type": "moonlight", "value": "m"}

    async def test_missing_header_is_legacy_full_set(self, client):
        resp = await client.get("/rows")
        ids = [i["id"] for i in resp.json()[0]["items"]]
        assert ids == ["g:stream", "g:exec"]

    async def test_row_by_id_respects_capabilities(self, client):
        resp = await client.get(
            "/rows/games", headers={"X-Client-Capabilities": "play_video"}
        )
        data = resp.json()
        ids = [i["id"] for i in data["items"]]
        assert ids == ["g:stream"]
        assert data["items"][0]["action"] == {"type": "url", "value": "u"}

    async def test_row_by_id_emptied_returns_404(self, client):
        # capabilities that match nothing in a single-exec-item row -> row hidden
        c2 = RowCache()
        c2.update("apps", [Row(
            id="apps", title="Apps", card_style=CardStyle.POSTER, priority=80,
            items=[Item(
                id="a:1", title="A", type=ItemType.APP,
                action=Action(type=ActionType.URL, value="x"),
                actions=[ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC)],
            )],
        )])
        app2 = create_app(cache=c2)
        transport = ASGITransport(app=app2)
        async with AsyncClient(transport=transport, base_url="http://test") as cl:
            resp = await cl.get("/rows/apps", headers={"X-Client-Capabilities": "play_video"})
        assert resp.status_code == 404
        assert resp.json()["detail"] == "Row not found"

    async def test_row_by_id_never_contains_candidate_list(self, client):
        resp = await client.get("/rows/games", headers={"X-Client-Capabilities": "play_video"})
        item = resp.json()["items"][0]
        assert "actions" not in item
