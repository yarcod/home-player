"""POST/DELETE /items/{id}/played and POST /items/{id}/resume/reset."""
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app

# Jellyfin ids, as it writes them: 32 hex digits, or a UUID.
ABC = "0123456789abcdef0123456789abcdef"
DEF = "fedcba9876543210fedcba9876543210"
UUID = "01234567-89ab-cdef-0123-456789abcdef"


class FakeJellyfin:
    id = "jellyfin"
    poll_interval = 900

    def __init__(self):
        self.calls = []
        self.polls = 0

    async def setup(self, config):
        pass

    async def poll(self):
        self.polls += 1
        return []

    async def set_played(self, item_id, played):
        self.calls.append(("set_played", item_id, played))

    async def reset_position(self, item_id):
        self.calls.append(("reset_position", item_id))


class StubRegistry:
    def __init__(self, providers):
        self._providers = providers

    def get(self, provider_id):
        return next((p for p in self._providers if p.id == provider_id), None)

    def all(self):
        return list(self._providers)


def _client(jf):
    return TestClient(create_app(cache=RowCache(), registry=StubRegistry([jf])))


def test_played_routes():
    jf = FakeJellyfin()
    c = _client(jf)
    assert c.post(f"/items/jellyfin:movie:{ABC}/played").status_code == 204
    assert c.delete(f"/items/jellyfin:episode:{DEF}/played").status_code == 204
    assert jf.calls == [("set_played", ABC, True), ("set_played", DEF, False)]
    # Each write is followed by a re-poll, not waited out behind the debounce.
    assert jf.polls == 2
    assert c.post("/items/waydroid:app:abc/played").status_code == 404
    assert c.delete("/items/waydroid:app:abc/played").status_code == 404
    assert c.post("/items/waydroid:app:abc/resume/reset").status_code == 404


def test_resume_reset_route():
    jf = FakeJellyfin()
    c = _client(jf)
    assert c.post(f"/items/jellyfin:movie:{ABC}/resume/reset").status_code == 204
    assert jf.calls == [("reset_position", ABC)]
    assert jf.polls == 1


def test_without_jellyfin_configured_it_is_404():
    c = TestClient(create_app(cache=RowCache(), registry=StubRegistry([])))
    assert c.post(f"/items/jellyfin:movie:{ABC}/played").status_code == 404


def test_an_id_that_is_not_jellyfins_is_404_before_any_write():
    # The id ends up in a Jellyfin URL path: only a Jellyfin id may get there.
    jf = FakeJellyfin()
    c = _client(jf)
    for bad in ["..%2F..%2FUsers", "abc", "a" * 31, "g" * 32, "0123456789abcdef0123456789abcdef?x=1"]:
        assert c.post(f"/items/jellyfin:movie:{bad}/played").status_code == 404, bad
        assert c.delete(f"/items/jellyfin:movie:{bad}/played").status_code == 404, bad
        assert c.post(f"/items/jellyfin:movie:{bad}/resume/reset").status_code == 404, bad
    assert jf.calls == []
    # Both of Jellyfin's spellings are fine.
    assert c.post(f"/items/jellyfin:movie:{UUID}/played").status_code == 204
    assert c.post(f"/items/jellyfin:movie:{UUID.upper()}/resume/reset").status_code == 204
    assert jf.calls == [("set_played", UUID, True), ("reset_position", UUID.upper())]
