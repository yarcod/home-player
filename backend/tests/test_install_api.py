"""Install endpoints: thin proxies onto game-sync's install API.

Status codes are forwarded rather than reinterpreted, so the UI deals with
one vocabulary regardless of which layer decided.
"""
import httpx
import pytest
from fastapi.testclient import TestClient

from home_player.main import create_app


class StubProvider:
    """A gamesync provider whose HTTP calls are scripted."""

    id = "gamesync"

    def __init__(self, *, start=None, cancel=None, jobs=None):
        self._start = start or (lambda gid: {"job_id": "j1"})
        self._cancel = cancel or (lambda jid: None)
        self._jobs = jobs or []
        self.started = []
        self.cancelled = []

    def catalogue(self):
        return []

    async def start_install(self, game_id):
        self.started.append(game_id)
        result = self._start(game_id)
        if isinstance(result, Exception):
            raise result
        return result

    async def cancel_install(self, job_id):
        self.cancelled.append(job_id)
        result = self._cancel(job_id)
        if isinstance(result, Exception):
            raise result

    async def list_jobs(self):
        return list(self._jobs)


class StubRegistry:
    def __init__(self, provider):
        self._provider = provider

    def get(self, provider_id):
        return self._provider if provider_id == "gamesync" else None


def _client(provider):
    return TestClient(create_app(registry=StubRegistry(provider)))


def _http_error(status: int):
    request = httpx.Request("POST", "http://gs/install/x")
    response = httpx.Response(status, request=request, json={"detail": "nope"})
    return httpx.HTTPStatusError("boom", request=request, response=response)


# --- start ------------------------------------------------------------------

def test_start_returns_the_job_id():
    client = _client(StubProvider())
    resp = client.post("/games/gamesync:steam-400/install")
    assert resp.status_code == 202
    assert resp.json()["job_id"] == "j1"


def test_provider_receives_the_id_without_the_gamesync_prefix():
    provider = StubProvider()
    _client(provider).post("/games/gamesync:steam-400/install")
    assert provider.started == ["steam-400"]


def test_unknown_game_forwards_404():
    client = _client(StubProvider(start=lambda gid: _http_error(404)))
    assert client.post("/games/gamesync:steam-nope/install").status_code == 404


def test_conflict_forwards_409():
    client = _client(StubProvider(start=lambda gid: _http_error(409)))
    assert client.post("/games/gamesync:steam-400/install").status_code == 409


def test_installs_disabled_upstream_forwards_503():
    client = _client(StubProvider(start=lambda gid: _http_error(503)))
    assert client.post("/games/gamesync:steam-400/install").status_code == 503


def test_a_non_gamesync_game_cannot_be_installed():
    resp = _client(StubProvider()).post("/games/jellyfin:1/install")
    assert resp.status_code == 404
    assert resp.json()["detail"]["code"] == "not_installable"


def test_unreachable_worker_is_503_not_500():
    # The install worker being asleep is an expected condition, not a bug.
    err = httpx.ConnectError("no route", request=httpx.Request("POST", "http://gs/x"))
    client = _client(StubProvider(start=lambda gid: err))
    resp = client.post("/games/gamesync:steam-400/install")
    assert resp.status_code == 503
    assert resp.json()["detail"]["code"] == "gaming_vm_off"
    assert "gaming vm is off" in resp.json()["detail"]["message"].lower()


def test_no_gamesync_provider_is_503():
    client = TestClient(create_app(registry=StubRegistry(None)))
    resp = client.post("/games/gamesync:steam-400/install")
    assert resp.status_code == 503
    assert resp.json()["detail"]["code"] == "gamesync_not_configured"


def test_non_gamesync_item_is_404():
    client = _client(StubProvider())
    assert client.post("/games/jellyfin:123/install").status_code == 404


# --- cancel -----------------------------------------------------------------

def test_cancel_returns_204():
    provider = StubProvider()
    resp = _client(provider).delete("/games/gamesync:steam-400/install/j1")
    assert resp.status_code == 204
    assert provider.cancelled == ["j1"]


def test_cancel_unknown_job_forwards_404():
    client = _client(StubProvider(cancel=lambda jid: _http_error(404)))
    assert client.delete("/games/gamesync:steam-400/install/nope").status_code == 404


# --- listing ----------------------------------------------------------------

def test_list_jobs():
    jobs = [{"job_id": "j1", "game_id": "steam-400", "state": "downloading"}]
    resp = _client(StubProvider(jobs=jobs)).get("/installs")
    assert resp.status_code == 200
    assert resp.json()["jobs"] == jobs


def test_list_jobs_when_worker_unreachable_is_503():
    err = httpx.ConnectError("no route", request=httpx.Request("GET", "http://gs/x"))

    class Broken(StubProvider):
        async def list_jobs(self):
            raise err

    assert _client(Broken()).get("/installs").status_code == 503
