"""Voice: finding the remote's mic, recording until speech ends, transcribing."""

from __future__ import annotations

import asyncio
import io
import wave

import httpx
import pytest

from home_player.cache import RowCache
from home_player.config import AppConfig, VoiceConfig
from home_player.main import create_app
from home_player.voice import CHUNK_BYTES, Recorder, VoiceUnavailable, find_capture_device, transcribe

CARDS = """\
 0 [Remote         ]: USB-Audio - BLE Remote
                      ZhenYe Tech BLE Remote at usb-0000:00:14.0-12, full speed
 1 [BT600          ]: USB-Audio - Plantronics BT600
                      Plantronics Plantronics BT600 at usb-0000:00:14.0-3, full speed
"""
CARDS_MOVED = """\
 0 [PCH            ]: HDA-Intel - HDA Intel PCH
                      HDA Intel PCH at 0x1 irq 130
 3 [Remote         ]: USB-Audio - BLE Remote
                      ZhenYe Tech BLE Remote at usb-0000:00:14.0-12, full speed
"""

LOUD = (b"\xff\x3f" * (CHUNK_BYTES // 2))
QUIET = b"\x00\x00" * (CHUNK_BYTES // 2)


class FakeProc:
    def __init__(self):
        self.stdout = asyncio.StreamReader()
        self.killed = False

    def kill(self):
        self.killed = True
        self.stdout.feed_eof()

    async def wait(self):
        return 0


def make_spawn(procs):
    def spawn(dev):
        p = FakeProc()
        p.dev = dev
        procs.append(p)
        return p

    return spawn


def test_find_device_by_name_not_index():
    assert find_capture_device("BLE Remote", CARDS) == "plughw:CARD=Remote"
    assert find_capture_device("BLE Remote", CARDS_MOVED) == "plughw:CARD=Remote"
    assert find_capture_device("Nope", CARDS) is None


async def test_start_twice_restarts():
    procs = []
    r = Recorder(spawn=make_spawn(procs))
    await r.start("hw:CARD=Remote")
    await r.start("hw:CARD=Remote")
    assert len(procs) == 2
    assert procs[0].killed and not procs[1].killed
    await r.stop()
    assert procs[1].killed


async def test_stop_without_start_is_empty():
    assert await Recorder(spawn=make_spawn([])).stop() == b""


async def test_stop_builds_wav():
    procs = []
    r = Recorder(spawn=make_spawn(procs))
    await r.start("d")
    procs[0].stdout.feed_data(LOUD * 3)
    await asyncio.sleep(0.05)
    wav = await r.stop()
    with wave.open(io.BytesIO(wav)) as w:
        assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, 16000)
        assert w.getnframes() == 3 * CHUNK_BYTES // 2


async def test_silence_ends_recording():
    procs = []
    r = Recorder(spawn=make_spawn(procs), silence_s=1.0)
    await r.start("d")
    procs[0].stdout.feed_data(LOUD * 3 + QUIET * 10)
    await asyncio.wait_for(r.done.wait(), 1)
    assert procs[0].killed


async def test_leading_silence_does_not_end_recording():
    procs = []
    r = Recorder(spawn=make_spawn(procs), silence_s=1.0, max_s=100)
    await r.start("d")
    procs[0].stdout.feed_data(QUIET * 30)
    await asyncio.sleep(0.05)
    assert not r.done.is_set()
    await r.stop()


async def test_max_s_ends_recording():
    procs = []
    r = Recorder(spawn=make_spawn(procs), max_s=1.0)
    await r.start("d")
    procs[0].stdout.feed_data(QUIET * 10)
    await asyncio.wait_for(r.done.wait(), 1)


async def test_no_speech_ends_recording():
    procs = []
    r = Recorder(spawn=make_spawn(procs), max_s=10, no_speech_s=1.0)
    await r.start("d")
    procs[0].stdout.feed_data(QUIET * 9)
    await asyncio.sleep(0.05)
    assert not r.done.is_set()
    procs[0].stdout.feed_data(QUIET)
    await asyncio.wait_for(r.done.wait(), 1)
    assert procs[0].killed


async def test_finish_keeps_audio():
    procs = []
    r = Recorder(spawn=make_spawn(procs), max_s=100)
    await r.start("d")
    procs[0].stdout.feed_data(LOUD * 3)
    await asyncio.sleep(0.05)
    r.finish()
    assert r.done.is_set() and r.recording
    wav = await r.stop()
    with wave.open(io.BytesIO(wav)) as w:
        assert w.getnframes() == 3 * CHUNK_BYTES // 2


async def test_a_recording_nobody_spoke_in_is_empty():
    procs = []
    r = Recorder(spawn=make_spawn(procs), max_s=100)
    await r.start("d")
    procs[0].stdout.feed_data(QUIET * 5)
    await asyncio.sleep(0.05)
    assert await r.stop() == b""


async def test_a_silent_recording_stays_empty_after_finish():
    procs = []
    r = Recorder(spawn=make_spawn(procs), max_s=100)
    await r.start("d")
    procs[0].stdout.feed_data(QUIET * 5)
    await asyncio.sleep(0.05)
    r.finish()
    assert await r.stop() == b""


async def test_silent_stop_route_never_calls_whisper():
    calls = []

    def handler(req):
        calls.append(req)
        return httpx.Response(200, json={"text": "Tack för att ni tittade"})

    app, procs = _app(handler=handler)
    await _call(app, "/voice/start")
    procs[0].stdout.feed_data(QUIET * 5)
    await asyncio.sleep(0.05)
    r = await _call(app, "/voice/stop")
    assert r.json() == {"text": ""} and not calls


@pytest.mark.parametrize("heard, said", [
    ("Frost.", "Frost"),
    ("[BLANK_AUDIO]", ""),
    ("(musik)", ""),
    (" Pippi Långstrump! ", "Pippi Långstrump"),
    ("[MUSIC] Frost…", "Frost"),
    ("\"Frost?\"", "Frost"),
    ("- Frost", "Frost"),
    ("Mr. Bean", "Mr. Bean"),
])
async def test_transcribe_cleans_whispers_dressing(heard, said):
    h = lambda r: httpx.Response(200, json={"text": heard})
    async with httpx.AsyncClient(transport=httpx.MockTransport(h)) as c:
        assert await transcribe(c, _cfg(), b"x") == said


async def test_finish_without_recording_is_noop():
    r = Recorder(spawn=make_spawn([]))
    r.finish()
    assert not r.done.is_set() and not r.recording
    assert await r.stop() == b""


def test_voice_defaults():
    c = _cfg()
    assert (c.max_s, c.silence_s, c.no_speech_s) == (8, 1, 4)


def _cfg(**kw):
    return VoiceConfig(whisper_url="http://gw", **kw)


async def test_transcribe_posts_to_whisper_inference():
    seen = {}

    def handler(req: httpx.Request):
        seen["url"] = str(req.url)
        seen["body"] = req.content
        return httpx.Response(200, json={"text": " hej "})

    async with httpx.AsyncClient(transport=httpx.MockTransport(handler)) as c:
        assert await transcribe(c, _cfg(), b"RIFFxx") == "hej"
    assert seen["url"] == "http://gw/inference"
    assert b'name="file"; filename="voice.wav"' in seen["body"]
    assert b"audio/wav" in seen["body"]
    assert b'name="response_format"' in seen["body"] and b"json" in seen["body"]


async def test_transcribe_strips_text():
    h = lambda r: httpx.Response(200, json={"text": " Pindelmannen\n"})
    async with httpx.AsyncClient(transport=httpx.MockTransport(h)) as c:
        assert await transcribe(c, _cfg(), b"x") == "Pindelmannen"


def test_config_with_gateway_url_still_loads():
    c = VoiceConfig(gateway_url="http://old", language="sv")
    assert c.whisper_url == "http://127.0.0.1:8091"


async def test_whisper_error_is_voice_unavailable():
    async with httpx.AsyncClient(transport=httpx.MockTransport(lambda r: httpx.Response(503))) as c:
        with pytest.raises(VoiceUnavailable):
            await transcribe(c, _cfg(), b"x")


async def test_gateway_timeout_is_voice_unavailable():
    def handler(req):
        raise httpx.ReadTimeout("slow")

    async with httpx.AsyncClient(transport=httpx.MockTransport(handler)) as c:
        with pytest.raises(VoiceUnavailable):
            await transcribe(c, _cfg(), b"x")


def _app(voice=True, handler=None, cards=CARDS):
    procs = []
    cfg = AppConfig(voice=_cfg(max_s=1.0) if voice else None)
    client = httpx.AsyncClient(
        transport=httpx.MockTransport(handler or (lambda r: httpx.Response(200, json={"text": "hej"})))
    )
    app = create_app(
        cache=RowCache(),
        config=cfg,
        voice_recorder=Recorder(spawn=make_spawn(procs), max_s=1.0),
        voice_client=client,
        voice_cards=lambda: cards,
    )
    return app, procs


async def _call(app, path):
    async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://t") as c:
        return await c.post(path)


async def test_routes_503_without_config():
    app, _ = _app(voice=False)
    assert (await _call(app, "/voice/start")).status_code == 503
    assert (await _call(app, "/voice/stop")).status_code == 503


async def test_not_configured_says_so():
    app, _ = _app(voice=False)
    r = await _call(app, "/voice/start")
    assert r.json() == {"detail": "voice not configured"}


async def test_start_503_without_device():
    app, _ = _app(cards=" 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n")
    assert (await _call(app, "/voice/start")).status_code == 503


async def test_start_then_stop_returns_text():
    app, procs = _app()
    assert (await _call(app, "/voice/start")).status_code == 204
    assert procs[0].dev == "plughw:CARD=Remote"
    procs[0].stdout.feed_data(LOUD)
    await asyncio.sleep(0.05)
    r = await _call(app, "/voice/stop?to=android")
    assert r.status_code == 200 and r.json() == {"text": "hej"}


async def test_stop_wait_true_waits_for_done():
    app, procs = _app()
    await _call(app, "/voice/start")
    procs[0].stdout.feed_data(LOUD + QUIET * 10)
    r = await _call(app, "/voice/stop?wait=true")
    assert r.json() == {"text": "hej"}


async def test_stop_nothing_recorded_skips_gateway():
    calls = []

    def handler(req):
        calls.append(req)
        return httpx.Response(200, json={"text": "x"})

    app, _ = _app(handler=handler)
    r = await _call(app, "/voice/stop")
    assert r.json() == {"text": ""} and not calls


async def test_stop_gateway_down_is_503():
    app, procs = _app(handler=lambda r: httpx.Response(503))
    await _call(app, "/voice/start")
    procs[0].stdout.feed_data(LOUD)
    await asyncio.sleep(0.05)
    r = await _call(app, "/voice/stop")
    assert r.status_code == 503 and r.json() == {"detail": "voice unavailable"}


async def test_concurrent_starts_leave_one_live_process():
    procs = []

    async def slow_spawn(dev):
        await asyncio.sleep(0.01)
        p = FakeProc()
        procs.append(p)
        return p

    r = Recorder(spawn=slow_spawn)
    await asyncio.gather(r.start("d"), r.start("d"))
    assert len(procs) == 2
    assert procs[0].killed and not procs[1].killed
    await r.stop()
    assert procs[1].killed


async def test_stop_racing_start_does_not_lose_the_recording():
    procs = []

    async def slow_spawn(dev):
        await asyncio.sleep(0.01)
        p = FakeProc()
        procs.append(p)
        return p

    r = Recorder(spawn=slow_spawn)
    start = asyncio.create_task(r.start("d"))
    await asyncio.sleep(0)
    stop = asyncio.create_task(r.stop())
    await start
    assert await stop == b""  # stop ran after start finished, nothing heard
    assert not r.recording and procs[0].killed


async def test_missing_arecord_is_503_and_resets():
    def spawn(dev):
        raise FileNotFoundError("arecord")

    app, _ = _app()
    rec = Recorder(spawn=spawn, max_s=1.0)
    app2 = create_app(cache=RowCache(), config=AppConfig(voice=_cfg()), voice_recorder=rec,
                      voice_client=httpx.AsyncClient(), voice_cards=lambda: CARDS)
    assert (await _call(app2, "/voice/start")).status_code == 503
    assert not rec.recording


@pytest.mark.parametrize("payload", [[1], {"nope": 1}, {"text": 5}, "x"])
async def test_odd_gateway_reply_is_voice_unavailable(payload):
    h = lambda r: httpx.Response(200, json=payload)
    async with httpx.AsyncClient(transport=httpx.MockTransport(h)) as c:
        with pytest.raises(VoiceUnavailable):
            await transcribe(c, _cfg(), b"x")


async def test_wait_route_returns_when_done():
    app, procs = _app()
    await _call(app, "/voice/start")
    waiting = asyncio.create_task(_call(app, "/voice/wait"))
    await asyncio.sleep(0.05)
    assert not waiting.done()
    procs[0].stdout.feed_data(LOUD + QUIET * 10)
    assert (await asyncio.wait_for(waiting, 2)).status_code == 204


async def test_wait_route_returns_at_once_when_not_recording():
    app, _ = _app()
    assert (await asyncio.wait_for(_call(app, "/voice/wait"), 1)).status_code == 204


async def test_finish_route():
    app, procs = _app()
    await _call(app, "/voice/start")
    procs[0].stdout.feed_data(LOUD)
    await asyncio.sleep(0.05)
    assert (await _call(app, "/voice/finish")).status_code == 204
    r = await _call(app, "/voice/stop")
    assert r.json() == {"text": "hej"}
