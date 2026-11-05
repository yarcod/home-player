"""Tests for GET /system/activity: is anyone using the TV right now."""
from unittest.mock import AsyncMock, MagicMock

import httpx
import pytest

from home_player.config import AppConfig
from home_player.main import create_app
from home_player.providers import ProviderRegistry


class Clock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now


class StubHost:
    def __init__(self, busy=False):
        self.is_busy = busy

    async def busy(self, vm_host):
        return self.is_busy


@pytest.fixture
def clock():
    return Clock()


@pytest.fixture
def host():
    return StubHost()


@pytest.fixture
def provider():
    p = MagicMock(spec=["id", "report_playback"])
    p.id = "jellyfin"
    p.report_playback = AsyncMock(return_value=None)
    return p


@pytest.fixture
def app(clock, host, provider):
    registry = ProviderRegistry()
    registry._providers[provider.id] = provider
    app = create_app(config=AppConfig(), registry=registry, sunshine_host=host)
    app.state.clock = clock
    return app


@pytest.fixture
def client(app):
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test")


def report(event, session="s1", paused=False):
    return {
        "event": event,
        "play_session_id": session,
        "media_source_id": "m",
        "is_paused": paused,
    }


async def activity(client):
    return (await client.get("/system/activity")).json()


async def test_idle_when_nothing_has_happened(client):
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_started_playback_is_busy(client):
    await client.post("/play/jellyfin/abc/report", json=report("started"))
    assert await activity(client) == {"busy": True, "reasons": ["playback"]}


async def test_paused_playback_is_still_busy(client):
    await client.post("/play/jellyfin/abc/report", json=report("progress", paused=True))
    assert (await activity(client))["busy"] is True


async def test_stopped_playback_is_idle(client):
    await client.post("/play/jellyfin/abc/report", json=report("started"))
    await client.post("/play/jellyfin/abc/report", json=report("stopped"))
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_silent_session_expires(client, clock):
    await client.post("/play/jellyfin/abc/report", json=report("started"))
    clock.now += 301
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_progress_keeps_session_alive(client, clock):
    await client.post("/play/jellyfin/abc/report", json=report("started"))
    clock.now += 200
    await client.post("/play/jellyfin/abc/report", json=report("progress"))
    clock.now += 200
    assert (await activity(client))["busy"] is True


async def test_one_stopped_session_leaves_the_other_busy(client):
    await client.post("/play/jellyfin/a/report", json=report("started", session="a"))
    await client.post("/play/jellyfin/b/report", json=report("started", session="b"))
    await client.post("/play/jellyfin/a/report", json=report("stopped", session="a"))
    assert (await activity(client))["busy"] is True


async def test_running_stream_is_busy(app, client, host):
    app.state.stream["app"] = "Steam"
    app.state.stream["vm_host"] = "gaming.example"
    host.is_busy = True
    assert await activity(client) == {"busy": True, "reasons": ["stream"]}


async def test_unreachable_sunshine_is_not_busy(app, client, host):
    app.state.stream["app"] = "Steam"
    app.state.stream["vm_host"] = "gaming.example"
    host.is_busy = False
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_sunshine_is_not_asked_when_nothing_was_streamed(client, host):
    host.busy = AsyncMock(return_value=True)
    assert await activity(client) == {"busy": False, "reasons": []}
    host.busy.assert_not_awaited()


async def test_report_counts_even_if_upstream_fails(client, provider):
    provider.report_playback.side_effect = httpx.ConnectError("down")
    resp = await client.post("/play/jellyfin/abc/report", json=report("started"))
    assert resp.status_code == 502
    assert await activity(client) == {"busy": True, "reasons": ["playback"]}
