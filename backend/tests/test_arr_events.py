"""Radarr/Sonarr SignalR events become prompt, coalesced refreshes."""
import asyncio
import json

from home_player.arr_events import ArrEvents, event_names, messages

SEP = "\x1e"


def frame(*names):
    return "".join(
        json.dumps({"type": 1, "target": "receiveMessage",
                    "arguments": [{"name": n, "body": {"action": "sync"}}]}) + SEP
        for n in names
    )


class FakeSocket:
    def __init__(self, frames, hold=0.0):
        self._frames = list(frames)
        self._hold = hold
        self.sent = []
        self.url = None
        self.headers = {}

    async def __aenter__(self):
        return self

    async def __aexit__(self, *exc):
        return False

    async def send(self, text):
        self.sent.append(text)

    def __aiter__(self):
        return self._iter()

    async def _iter(self):
        for f in self._frames:
            yield f
        await asyncio.sleep(self._hold)


def _events(socket, calls):
    async def on_queue():
        calls.append("queue")

    async def on_library():
        calls.append("library")

    async def negotiate():
        return "tok123"

    def connect(url, headers):
        socket.url = url
        socket.headers = headers
        return socket

    return ArrEvents("sonarr", "http://sonarr:8989/", "key", on_queue=on_queue, on_library=on_library,
                     settle=0.01, negotiate=negotiate, connect=connect)


def test_a_frame_can_hold_several_messages():
    assert len(messages(frame("queue", "episodefile"))) == 2


def test_only_receive_message_invocations_have_names():
    assert event_names({"type": 1, "target": "receiveMessage", "arguments": [{"name": "queue"}]}) == ["queue"]
    assert event_names({"type": 6}) == []


async def test_connects_with_the_negotiated_id_and_handshakes():
    socket = FakeSocket([])
    await _events(socket, []).listen_once()
    assert socket.url == "ws://sonarr:8989/signalr/messages?id=tok123"
    assert socket.headers == {"X-Api-Key": "key"}
    assert socket.sent[0] == '{"protocol": "json", "version": 1}' + SEP


async def test_queue_messages_tick_the_downloads_once_per_burst():
    calls = []
    socket = FakeSocket([frame("queue", "queue/details"), frame("queue")], hold=0.05)
    await _events(socket, calls).listen_once()
    await asyncio.sleep(0.03)
    # The tick on connecting lands in the same quiet period.
    assert calls == ["queue"]


async def test_an_import_is_a_library_change():
    calls = []
    events = _events(FakeSocket([]), calls)
    await events.handle(None, frame("episodefile", "episode"))
    await asyncio.sleep(0.03)
    assert calls == ["library"]


async def test_unrelated_messages_are_ignored():
    calls = []
    events = _events(FakeSocket([]), calls)
    await events.handle(None, frame("system/task", "command", "version"))
    await events.handle(None, "garbage" + SEP)
    await asyncio.sleep(0.03)
    assert calls == []


async def test_answers_pings():
    socket = FakeSocket([])
    events = _events(socket, [])
    await events.handle(socket, json.dumps({"type": 6}) + SEP)
    assert socket.sent == ['{"type": 6}' + SEP]


async def test_a_close_message_ends_the_connection():
    events = _events(FakeSocket([]), [])
    assert await events.handle(None, json.dumps({"type": 7}) + SEP) is False
