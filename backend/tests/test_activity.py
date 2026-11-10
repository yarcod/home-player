"""Tests for GET /system/activity: is anyone using the TV right now."""
from unittest.mock import AsyncMock, MagicMock

import httpx
import pytest

from home_player.config import AppConfig
from home_player.main import create_app
from home_player.providers import ProviderRegistry

JF_A = "0123456789abcdef0123456789abcdef"
JF_B = "fedcba9876543210fedcba9876543210"


class Clock:
    def __init__(self):
        self.now = 1000.0

    def __call__(self):
        return self.now


class StubHost:
    def __init__(self, busy=False):
        self.is_busy = busy

    async def busy(self, vm_host):
        return self.is_busy is True

    async def answer(self, vm_host):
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
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    assert await activity(client) == {"busy": True, "reasons": ["playback"]}


async def test_paused_playback_is_still_busy(client):
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress", paused=True))
    assert (await activity(client))["busy"] is True


async def test_playback_paused_for_ten_minutes_is_idle(client, clock):
    # A film left paused is not someone watching. The player keeps reporting,
    # so only how long it has been paused can say so.
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    for _ in range(61):
        await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress", paused=True))
        clock.now += 10
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_resuming_after_a_long_pause_is_busy_again(client, clock):
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress", paused=True))
    clock.now += 601
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress", paused=True))
    assert (await activity(client))["busy"] is False
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress"))
    assert (await activity(client))["busy"] is True


async def test_stopped_playback_is_idle(client):
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("stopped"))
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_silent_session_expires(client, clock):
    # Progress comes every 10 s; two minutes of silence is a player that is gone.
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    clock.now += 121
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_progress_keeps_session_alive(client, clock):
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    clock.now += 100
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("progress"))
    clock.now += 100
    assert (await activity(client))["busy"] is True


async def test_one_stopped_session_leaves_the_other_busy(client):
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started", session="a"))
    await client.post(f"/play/jellyfin/{JF_B}/report", json=report("started", session="b"))
    await client.post(f"/play/jellyfin/{JF_A}/report", json=report("stopped", session="a"))
    assert (await activity(client))["busy"] is True


def streaming(app):
    app.state.stream.update(item_id="g1", title="A Game", app="Steam",
                            vm_host="gaming.example", live=True)


async def test_running_stream_is_busy(app, client, host):
    streaming(app)
    host.is_busy = True
    assert await activity(client) == {"busy": True, "reasons": ["stream"]}


async def test_free_sunshine_is_not_busy(app, client, host):
    streaming(app)
    host.is_busy = False
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_unreachable_sunshine_keeps_the_stream_live(app, client, host):
    # No reply is not an answer: a blip must not mark a real session idle for
    # good and let an update switch under the player.
    streaming(app)
    host.is_busy = None
    assert await activity(client) == {"busy": True, "reasons": ["stream"]}
    assert app.state.stream["live"] is True
    host.is_busy = True
    assert await activity(client) == {"busy": True, "reasons": ["stream"]}


async def test_ended_stream_is_idle_with_the_game_still_running(app, client, host):
    # Moonlight closed on this box; the game stays up on the gaming VM.
    streaming(app)
    host.is_busy = True
    assert (await client.post("/system/stream-ended")).status_code == 204
    assert await activity(client) == {"busy": False, "reasons": []}
    # What ran is remembered, so launching it again resumes it.
    assert app.state.stream["app"] == "Steam"


async def test_stream_seen_ended_stays_ended(app, client, host):
    # Sunshine free once means this box's stream is over, even if the shell
    # never said so; a later app on the VM is someone else's.
    streaming(app)
    host.is_busy = False
    await activity(client)
    host.is_busy = True
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_a_launch_alone_does_not_mark_the_stream_live(app, client, host):
    # Opening a game's page starts its launch, to wake the PC; nobody is
    # playing until Moonlight's stream is up, so nightly updates go ahead.
    host.is_busy = False
    app.state.stream["live"] = False
    await app.state.start_stream("g1", "A Game", "gaming.example", "Steam", None, False)
    host.is_busy = True
    assert await activity(client) == {"busy": False, "reasons": []}
    # Still remembered, so Play on it resumes rather than asks.
    assert app.state.stream["app"] == "Steam"


async def test_a_started_stream_is_live(app, client, host):
    await app.state.start_stream("g1", "A Game", "gaming.example", "Steam", None, False)
    host.is_busy = True
    assert (await client.post("/system/stream-started")).status_code == 204
    assert await activity(client) == {"busy": True, "reasons": ["stream"]}
    # Moonlight stopped by the box (Back on a launch) says it ended too.
    assert (await client.post("/system/stream-ended")).status_code == 204
    assert await activity(client) == {"busy": False, "reasons": []}


async def test_sunshine_is_not_asked_when_nothing_was_streamed(client, host):
    host.answer = AsyncMock(return_value=True)
    assert await activity(client) == {"busy": False, "reasons": []}
    host.answer.assert_not_awaited()


async def test_report_counts_even_if_upstream_fails(client, provider):
    provider.report_playback.side_effect = httpx.ConnectError("down")
    resp = await client.post(f"/play/jellyfin/{JF_A}/report", json=report("started"))
    assert resp.status_code == 502
    assert await activity(client) == {"busy": True, "reasons": ["playback"]}


async def test_playback_stats_are_logged(client, caplog):
    with caplog.at_level("INFO"):
        resp = await client.post("/system/playback-stats", json={"dropped": 7, "displayed": 720})
    assert resp.status_code == 204
    line = " ".join(r.getMessage() for r in caplog.records)
    assert "dropped=7" in line and "displayed=720" in line
