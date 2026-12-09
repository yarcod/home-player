"""Voice search: record the remote's microphone, transcribe with whisper.cpp.

arecord streams raw 16 kHz mono PCM; it is read in 100 ms chunks so the
recording can end itself once someone has spoken and then gone quiet. The WAV
header is added here, when the recording stops.
"""

from __future__ import annotations

import array
import asyncio
import io
import logging
import math
import re
import wave
from collections.abc import Callable
from typing import Any

import httpx

from home_player.config import VoiceConfig

logger = logging.getLogger(__name__)

SAMPLE_RATE = 16000
CHUNK_SECONDS = 0.1
CHUNK_BYTES = int(SAMPLE_RATE * 2 * CHUNK_SECONDS)  # S16_LE mono
# RMS (of 32768) above which a chunk counts as speech.
SPEECH_RMS = 500

_CARD_LINE = re.compile(r"^\s*\d+\s+\[(\S+)\s*\]:(.*)$")


class VoiceUnavailable(Exception):
    """The transcription service cannot be reached or refused."""


def find_capture_device(name: str, cards_text: str) -> str | None:
    """The ALSA device of the card whose name mentions `name` (not its index).

`plughw:` rather than `hw:`, so ALSA converts to the 16 kHz mono S16_LE the
recorder asks for when the dongle does not do that natively.
"""
    needle = name.lower()
    card: str | None = None
    block: list[str] = []

    def hit() -> str | None:
        if card is not None and needle in " ".join(block).lower():
            return f"plughw:CARD={card}"
        return None

    for line in cards_text.splitlines():
        m = _CARD_LINE.match(line)
        if m:
            if (found := hit()) is not None:
                return found
            card, block = m.group(1), [m.group(2)]
        else:
            block.append(line)
    return hit()


def _rms(chunk: bytes) -> float:
    samples = array.array("h")
    samples.frombytes(chunk[: len(chunk) // 2 * 2])
    if not samples:
        return 0.0
    return math.sqrt(sum(s * s for s in samples) / len(samples))


async def _spawn_arecord(device: str) -> Any:
    return await asyncio.create_subprocess_exec(
        "arecord", "-D", device, "-f", "S16_LE", "-r", str(SAMPLE_RATE), "-c", "1", "-t", "raw",
        stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.DEVNULL,
    )


class Recorder:
    def __init__(self, spawn: Callable[[str], Any] | None = None, *, max_s: float = 8,
                 silence_s: float = 1, no_speech_s: float = 4):
        self._spawn = spawn or _spawn_arecord
        self.max_s = max_s
        self.silence_s = silence_s
        self.no_speech_s = no_speech_s
        self.done = asyncio.Event()
        self.recording = False
        self._proc: Any = None
        self._task: asyncio.Task | None = None
        self._pcm = bytearray()
        # Whether any chunk of this recording crossed SPEECH_RMS.
        self._heard = False
        # start and stop touch the process across awaits; one at a time.
        self._lock = asyncio.Lock()

    async def _kill(self) -> None:
        task, proc = self._task, self._proc
        self._task = self._proc = None
        if task is not None and task is not asyncio.current_task():
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
        if proc is not None:
            try:
                proc.kill()
            except ProcessLookupError:
                pass
            await proc.wait()

    async def start(self, device: str) -> None:
        """Begin recording, ending any recording in progress first."""
        async with self._lock:
            await self._kill()
            self.recording = False
            pcm = self._pcm = bytearray()
            self._heard = False
            done = self.done = asyncio.Event()
            try:
                proc = self._spawn(device)
                if asyncio.iscoroutine(proc):
                    proc = await proc
            except OSError as e:
                logger.warning("Could not start arecord: %s", e)
                raise VoiceUnavailable(str(e)) from e
            self._proc = proc
            self.recording = True
            self._task = asyncio.create_task(self._read(proc, done, pcm))

    async def _read(self, proc: Any, done: asyncio.Event, pcm: bytearray) -> None:
        heard = False
        quiet = 0.0
        elapsed = 0.0
        try:
            while True:
                try:
                    chunk = await proc.stdout.readexactly(CHUNK_BYTES)
                except asyncio.IncompleteReadError as e:
                    pcm.extend(e.partial)
                    break
                pcm.extend(chunk)
                elapsed += CHUNK_SECONDS
                if _rms(chunk) >= SPEECH_RMS:
                    heard, quiet = True, 0.0
                    self._heard = True
                else:
                    quiet += CHUNK_SECONDS
                if (
                    elapsed >= self.max_s - 1e-9
                    or (heard and quiet >= self.silence_s - 1e-9)
                    or (not heard and elapsed >= self.no_speech_s - 1e-9)
                ):
                    break
        finally:
            done.set()
            try:
                proc.kill()
            except ProcessLookupError:
                pass

    def finish(self) -> None:
        """End the recording now, as if silence had been detected.

        What was captured is kept and `recording` stays true, so the next
        `stop()` returns it. Takes no lock: it never awaits, and killing arecord
        makes the reader see EOF, keep its partial chunk and set `done`. A no-op
        when nothing is recording (including while a `start` is still spawning).
        """
        if not self.recording or self._proc is None:
            return
        try:
            self._proc.kill()
        except ProcessLookupError:
            pass
        self.done.set()

    async def stop(self) -> bytes:
        """End the recording and return it as WAV; b"" if nothing was recorded."""
        async with self._lock:
            return await self._stop()

    async def _stop(self) -> bytes:
        if not self.recording:
            return b""
        self.recording = False
        await self._kill()
        pcm = bytes(self._pcm)
        heard = self._heard
        self._pcm = bytearray()
        self._heard = False
        # Whisper invents text for silence: never hand it a recording nobody
        # spoke in.
        if not pcm or not heard:
            return b""
        buf = io.BytesIO()
        with wave.open(buf, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(SAMPLE_RATE)
            w.writeframes(pcm)
        return buf.getvalue()


_NON_SPEECH = re.compile(r"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*")
_EDGE_PUNCT = " \t\r\n.!?…,;:\"'«»“”„‘’-–—"


def clean_transcript(text: str) -> str:
    """What was said, without whisper's non-speech tags and sentence dressing."""
    text = _NON_SPEECH.sub(" ", text)
    return " ".join(text.strip(_EDGE_PUNCT).split())


async def transcribe(client: httpx.AsyncClient, cfg: VoiceConfig, wav: bytes) -> str:
    try:
        resp = await client.post(
            f"{cfg.whisper_url.rstrip('/')}/inference",
            data={"response_format": "json"},
            files={"file": ("voice.wav", wav, "audio/wav")},
            timeout=cfg.timeout_s,
        )
        resp.raise_for_status()
        body = resp.json()
        text = body.get("text") if isinstance(body, dict) else None
        if not isinstance(text, str):
            raise ValueError("whisper reply has no text")
        return clean_transcript(text)
    except (httpx.HTTPError, ValueError) as e:
        logger.warning("Transcription failed: %s", e)
        raise VoiceUnavailable(str(e)) from e
