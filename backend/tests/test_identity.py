import pytest
from httpx import ASGITransport, AsyncClient

from home_player.cache import RowCache
from home_player.identity import read_caller_identity
from home_player.main import create_app


class TestReadCallerIdentity:
    def test_reads_header(self):
        assert read_caller_identity("did:ip:abc123") == "did:ip:abc123"

    def test_trims_whitespace(self):
        assert read_caller_identity("  did:ip:abc123  ") == "did:ip:abc123"

    def test_absent_is_none(self):
        assert read_caller_identity(None) is None
        assert read_caller_identity("") is None
        assert read_caller_identity("   ") is None


@pytest.fixture
async def client():
    app = create_app(cache=RowCache())
    transport = ASGITransport(app=app)
    async with AsyncClient(transport=transport, base_url="http://test") as c:
        yield c


class TestWhoami:
    async def test_surfaces_verified_identity(self, client):
        resp = await client.get("/whoami", headers={"X-IPID-Identity": "did:ip:abc123"})
        assert resp.status_code == 200
        assert resp.json() == {"identity": "did:ip:abc123"}

    async def test_no_identity_returns_null(self, client):
        resp = await client.get("/whoami")
        assert resp.status_code == 200
        assert resp.json() == {"identity": None}
