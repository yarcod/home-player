import pytest
from httpx import ASGITransport, AsyncClient

from home_player.cache import RowCache
from home_player.main import create_app


@pytest.fixture
async def client():
    app = create_app(cache=RowCache())
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


class TestCors:
    async def test_loopback_origin_is_allowed(self, client):
        resp = await client.get("/health", headers={"Origin": "http://127.0.0.1:8085"})
        assert resp.headers.get("access-control-allow-origin") == "http://127.0.0.1:8085"

    async def test_localhost_origin_is_allowed(self, client):
        resp = await client.get("/health", headers={"Origin": "http://localhost:1234"})
        assert resp.headers.get("access-control-allow-origin") == "http://localhost:1234"

    async def test_tauri_origin_is_allowed(self, client):
        resp = await client.get("/health", headers={"Origin": "tauri://localhost"})
        assert resp.headers.get("access-control-allow-origin") == "tauri://localhost"

    async def test_arbitrary_external_origin_is_rejected(self, client):
        resp = await client.get("/health", headers={"Origin": "http://evil.example.com"})
        # Disallowed origins get no allow-origin header (browser blocks the read).
        assert "access-control-allow-origin" not in resp.headers
