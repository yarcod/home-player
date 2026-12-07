"""POST /wishes: ask Seerr for a title as the TV user."""
import asyncio
import json

import httpx
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.providers.jellyseerr import JellyseerrProvider


class Registry:
    def __init__(self, *providers):
        self._p = {p.id: p for p in providers}

    def get(self, pid):
        return self._p.get(pid)

    def all(self):
        return list(self._p.values())


async def _seerr(handler, wish_user_id=7):
    p = JellyseerrProvider()
    await p.setup({"url": "http://seerr", "api_token": "k", "wish_user_id": wish_user_id})
    await p._client.aclose()
    p._client = httpx.AsyncClient(base_url="http://seerr", transport=httpx.MockTransport(handler),
                                  headers={"X-Api-Key": "k"})
    return p


def _app(seerr=None):
    registry = Registry(seerr) if seerr else Registry()
    return create_app(cache=RowCache(), registry=registry)


async def _post(app, body):
    """In-loop ASGI call, so tasks the endpoint spawns run on this loop."""
    transport = httpx.ASGITransport(app=app)
    async with httpx.AsyncClient(transport=transport, base_url="http://t") as c:
        return await c.post("/wishes", json=body)


async def test_wish_posts_as_tv_user():
    seen = []

    def handler(req):
        seen.append(req)
        return httpx.Response(201, json={"id": 42})

    s = await _seerr(handler)
    r = TestClient(_app(s)).post("/wishes", json={"media_type": "tv", "tmdb_id": 1399})
    assert r.status_code == 200
    assert r.json() == {"request_id": 42, "state": "requested"}
    req = seen[0]
    assert req.method == "POST" and req.url.path == "/api/v1/request"
    assert req.headers["x-api-key"] == "k"
    assert req.headers["x-api-user"] == "7"
    assert json.loads(req.content) == {"mediaType": "tv", "mediaId": 1399, "seasons": "all"}


async def test_wish_without_wish_user_is_503_and_never_calls_seerr():
    seen = []

    def handler(req):
        seen.append(req)
        return httpx.Response(201, json={"id": 5})

    s = await _seerr(handler, wish_user_id=None)
    r = TestClient(_app(s)).post("/wishes", json={"media_type": "movie", "tmdb_id": 603})
    assert r.status_code == 503
    assert r.json()["detail"] == "wishes not configured"
    assert seen == []


async def test_wish_movie_has_no_seasons():
    seen = []

    def handler(req):
        seen.append(req)
        return httpx.Response(201, json={"id": 5})

    s = await _seerr(handler)
    r = TestClient(_app(s)).post("/wishes", json={"media_type": "movie", "tmdb_id": 603})
    assert r.status_code == 200
    assert json.loads(seen[0].content) == {"mediaType": "movie", "mediaId": 603}


async def test_wish_twice_is_one_request():
    def handler(req):
        if req.method == "POST":
            return httpx.Response(409, json={"message": "Request for this media already exists."})
        assert req.url.path == "/api/v1/movie/603"
        return httpx.Response(200, json={"mediaInfo": {"requests": [{"id": 9}, {"id": 12}]}})

    s = await _seerr(handler)
    r = TestClient(_app(s)).post("/wishes", json={"media_type": "movie", "tmdb_id": 603})
    assert r.status_code == 200
    assert r.json() == {"request_id": 12, "state": "requested"}


async def test_wish_repolls_upcoming():
    s = await _seerr(lambda req: httpx.Response(201, json={"id": 3}))
    polls = []

    async def poll():
        polls.append(1)
        return []

    s.poll = poll
    r = await _post(_app(s), {"media_type": "movie", "tmdb_id": 1})
    assert r.status_code == 200
    assert polls


async def test_wish_sends_no_notification():
    """Approval lives in Home Assistant + Seerr: the wish makes no HA call."""
    from home_player.config import AppConfig
    from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig
    from tests.ha_fake import TOKEN, FakeHA

    ha = FakeHA([])
    ha_cfg = HomeAssistantConfig(url="http://ha.local:8123", token=TOKEN)
    ha_client = HomeAssistantClient(ha_cfg, httpx.AsyncClient(transport=httpx.MockTransport(ha)))
    seen = []

    def handler(req):
        seen.append(req)
        return httpx.Response(201, json={"id": 3})

    s = await _seerr(handler)
    app = create_app(cache=RowCache(), registry=Registry(s), config=AppConfig(home_assistant=ha_cfg),
                     home_assistant=ha_client)
    r = await _post(app, {"media_type": "movie", "tmdb_id": 1})
    await asyncio.sleep(0.05)
    assert r.status_code == 200
    assert ha.requests == []
    assert not hasattr(app.state, "wish_notifier")


async def test_wish_without_seerr_is_404():
    r = TestClient(_app()).post("/wishes", json={"media_type": "movie", "tmdb_id": 1})
    assert r.status_code == 404


async def test_wish_seerr_down_is_503():
    s = await _seerr(lambda req: httpx.Response(500))
    r = TestClient(_app(s)).post("/wishes", json={"media_type": "movie", "tmdb_id": 1})
    assert r.status_code == 503


async def test_wish_bad_body_is_422():
    s = await _seerr(lambda req: httpx.Response(201, json={"id": 1}))
    c = TestClient(_app(s))
    assert c.post("/wishes", json={"media_type": "game", "tmdb_id": 1}).status_code == 422
    assert c.post("/wishes", json={"media_type": "movie"}).status_code == 422
