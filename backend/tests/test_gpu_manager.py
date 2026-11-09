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


async def test_watch_events_skips_malformed_json_line_and_continues():
    # A single connection whose body has a corrupt SSE data line followed by a
    # valid one - the daemon shouldn't be able to wedge the watcher by sending
    # one bad frame; the next valid doc must still get published without a
    # reconnect.
    body = "data: not-json\n" + f"data: {json.dumps(STATE)}\n"
    calls = {"n": 0}

    def handler(request: httpx.Request) -> httpx.Response:
        calls["n"] += 1
        return httpx.Response(200, content=body, headers={"content-type": "text/event-stream"})

    client = make_client(handler)
    q = client.subscribe()
    task = asyncio.create_task(client.watch_events())
    doc = await asyncio.wait_for(q.get(), timeout=2)
    assert doc["seq"] == 3
    assert calls["n"] == 1, "malformed line must not trigger a reconnect"
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    client.unsubscribe(q)
    await client.aclose()


class _FakeEventStream:
    """A stand-in for the async context manager httpx.AsyncClient.stream()
    returns, so tests can force an exception mid-iteration (after some lines
    have already been yielded) rather than only at connect time."""

    def __init__(self, lines, exc=None):
        self._lines = lines
        self._exc = exc

    async def __aenter__(self):
        return self

    async def __aexit__(self, exc_type, exc, tb):
        return False

    async def aiter_lines(self):
        for line in self._lines:
            yield line
        if self._exc is not None:
            raise self._exc


async def test_watch_events_reconnects_after_mid_stream_exception(monkeypatch):
    client = make_client(lambda request: httpx.Response(200))
    calls = {"n": 0}

    def fake_stream(method, url, timeout=None):
        calls["n"] += 1
        if calls["n"] == 1:
            return _FakeEventStream([f"data: {json.dumps(STATE)}"], exc=RuntimeError("boom"))
        return _FakeEventStream([])

    monkeypatch.setattr(client._client, "stream", fake_stream)

    sleeps: list[float] = []
    real_sleep = asyncio.sleep

    async def fake_sleep(t):
        sleeps.append(t)
        await real_sleep(0)

    monkeypatch.setattr("home_player.gpu_manager.asyncio.sleep", fake_sleep)

    q = client.subscribe()
    task = asyncio.create_task(client.watch_events())
    doc = await asyncio.wait_for(q.get(), timeout=2)
    assert doc["seq"] == 3
    for _ in range(20):
        await real_sleep(0)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    assert calls["n"] >= 2, "must reconnect after the mid-stream exception"
    assert 5 in sleeps
    client.unsubscribe(q)
    await client.aclose()


async def test_watch_events_replaces_a_stream_that_went_silent(monkeypatch):
    """The TV box sleeps: the daemon drops the connection meanwhile, and the
    box wakes to a socket that still looks open but will never carry data."""
    connections = {"n": 0}
    release = asyncio.Event()

    async def serve(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        connections["n"] += 1
        doc = {**STATE, "seq": connections["n"]}
        writer.write(
            b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
            + f"data: {json.dumps(doc)}\n\n".encode()
        )
        await writer.drain()
        await release.wait()  # open, and silent, for as long as the test runs
        writer.close()

    server = await asyncio.start_server(serve, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    client = GpuManagerClient(f"http://127.0.0.1:{port}", event_silence=0.1)

    real_sleep = asyncio.sleep

    async def no_backoff(t):
        await real_sleep(0)

    monkeypatch.setattr("home_player.gpu_manager.asyncio.sleep", no_backoff)

    q = client.subscribe()
    task = asyncio.create_task(client.watch_events())
    try:
        assert (await asyncio.wait_for(q.get(), timeout=2))["seq"] == 1
        # Only a new connection can produce this one.
        assert (await asyncio.wait_for(q.get(), timeout=2))["seq"] == 2
    finally:
        task.cancel()
        release.set()
        with pytest.raises(asyncio.CancelledError):
            await task
        client.unsubscribe(q)
        await client.aclose()
        server.close()
        await server.wait_closed()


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
