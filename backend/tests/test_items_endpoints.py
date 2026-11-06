"""POST/DELETE /items/{id}/played and POST /items/{id}/resume/reset."""
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app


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
    assert c.post("/items/jellyfin:movie:abc/played").status_code == 204
    assert c.delete("/items/jellyfin:episode:def/played").status_code == 204
    assert jf.calls == [("set_played", "abc", True), ("set_played", "def", False)]
    # Each write is followed by a re-poll, not waited out behind the debounce.
    assert jf.polls == 2
    assert c.post("/items/waydroid:app:abc/played").status_code == 404
    assert c.delete("/items/waydroid:app:abc/played").status_code == 404
    assert c.post("/items/waydroid:app:abc/resume/reset").status_code == 404


def test_resume_reset_route():
    jf = FakeJellyfin()
    c = _client(jf)
    assert c.post("/items/jellyfin:movie:abc/resume/reset").status_code == 204
    assert jf.calls == [("reset_position", "abc")]
    assert jf.polls == 1


def test_without_jellyfin_configured_it_is_404():
    c = TestClient(create_app(cache=RowCache(), registry=StubRegistry([])))
    assert c.post("/items/jellyfin:movie:abc/played").status_code == 404
