import asyncio
import json

import httpx
import pytest

from home_player.gpu_manager import GpuManagerClient

STATE = {
    "seq": 3,
    "gpu": {"layout_profile": "Q-8C", "slices": []},
    "vms": [],
    "claims": [{"vm": "gaming-1", "profile": "Q-8C", "tier": "game", "status": "satisfied"}],
}


def make_client(handler) -> GpuManagerClient:
    transport = httpx.MockTransport(handler)
    http = httpx.AsyncClient(transport=transport, base_url="http://gm")
    return GpuManagerClient("http://gm", client=http)


async def test_put_claim_sends_body_and_returns_doc():
    seen = {}

    def handler(request: httpx.Request) -> httpx.Response:
        seen["method"] = request.method
        seen["path"] = request.url.path
        seen["body"] = json.loads(request.content)
        return httpx.Response(200, json=STATE)

    client = make_client(handler)
    doc = await client.put_claim("gaming-1", "Q-12C", preempt_active=True)
    assert seen == {
        "method": "PUT",
        "path": "/v1/claims/gaming-1",
        "body": {"profile": "Q-12C", "tier": "game", "preempt_active": True},
    }
    assert doc["seq"] == 3
    await client.aclose()


async def test_watch_events_updates_state_and_notifies():
    body = f"id: 3\ndata: {json.dumps(STATE)}\n\n"

    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(200, content=body, headers={"content-type": "text/event-stream"})

    client = make_client(handler)
    q = client.subscribe()
    task = asyncio.create_task(client.watch_events())
    doc = await asyncio.wait_for(q.get(), timeout=2)
    assert doc["claims"][0]["vm"] == "gaming-1"
    assert client.state["seq"] == 3
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    client.unsubscribe(q)
    await client.aclose()


async def test_watch_events_backs_off_on_clean_eof(monkeypatch):
    calls = {"n": 0}

    def handler(request: httpx.Request) -> httpx.Response:
        calls["n"] += 1
        return httpx.Response(200, content="", headers={"content-type": "text/event-stream"})

    client = make_client(handler)

    sleeps: list[float] = []
    real_sleep = asyncio.sleep

    async def fake_sleep(t):
        sleeps.append(t)
        await real_sleep(0)  # Yield control but don't actually sleep

    monkeypatch.setattr("home_player.gpu_manager.asyncio.sleep", fake_sleep)
    task = asyncio.create_task(client.watch_events())
    # Give the task time to make multiple connections
    for _ in range(20):
        await real_sleep(0)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    assert calls["n"] >= 2, f"should have reconnected (calls={calls['n']})"
    assert 5 in sleeps, f"clean EOF must back off before reconnecting (sleeps={sleeps})"
    await client.aclose()
