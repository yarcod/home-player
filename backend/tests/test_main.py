import pytest
from httpx import ASGITransport, AsyncClient

from home_player.main import create_app


@pytest.fixture
def app(populated_cache):
    return create_app(cache=populated_cache)


@pytest.fixture
async def client(app):
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


class TestGetRows:
    async def test_returns_all_rows(self, client):
        resp = await client.get("/rows")
        assert resp.status_code == 200
        data = resp.json()
        assert len(data) == 1
        assert data[0]["id"] == "continue-watching"

    async def test_row_contains_items(self, client):
        resp = await client.get("/rows")
        row = resp.json()[0]
        assert len(row["items"]) == 1
        assert row["items"][0]["title"] == "Test Movie"


class TestGetRowById:
    async def test_found(self, client):
        resp = await client.get("/rows/continue-watching")
        assert resp.status_code == 200
        assert resp.json()["id"] == "continue-watching"

    async def test_not_found(self, client):
        resp = await client.get("/rows/nonexistent")
        assert resp.status_code == 404


class TestHealth:
    async def test_health(self, client):
        resp = await client.get("/health")
        assert resp.status_code == 200
