"""Game art kept on disk, because the only other copy is on the gaming VM.

That VM being off is normal, so a request never waits on it for art we already
hold. Requests only ever fill gaps; keeping art current happens in `mirror`,
which is driven by successful library polls and so only runs while the VM is
known to be up.
"""

from __future__ import annotations

import asyncio
import contextlib
import hashlib
import logging
import os
import tempfile
import time
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from email.utils import formatdate
from pathlib import Path

import httpx

logger = logging.getLogger(__name__)

MAX_PROXY_SIZE = 20 * 1024 * 1024  # 20MB

# A screenful of cards misses at once, so the wait for a dead VM has to be short.
UPSTREAM_TIMEOUT = httpx.Timeout(5, connect=2)
# How long to stop asking after failing to reach the VM. Any successful library
# poll ends this early.
BACKOFF = 30.0
# How long before asking again whether a piece of art has changed. The question
# is a cheap conditional GET, and only asked in a mirror pass.
REFRESH_AFTER = 6 * 60 * 60
MIRROR_CONCURRENCY = 4


@dataclass(frozen=True)
class Art:
    status: int
    content: bytes = b""
    media_type: str | None = None


UNAVAILABLE = Art(502, b"Upstream unavailable")
TOO_LARGE = Art(502, b"Upstream response too large")


class ArtCache:
    def __init__(
        self,
        directory: Path,
        base_url: str,
        headers: dict[str, str],
        client: Callable[[], httpx.AsyncClient],
        *,
        backoff: float = BACKOFF,
    ) -> None:
        self.directory = directory
        self._base_url = base_url
        self._headers = headers
        self._client = client
        self._backoff = backoff
        self._skip_until = 0.0
        # When a mirror pass last got an answer about a path, whatever it was.
        # Without this, art the VM can't supply would be requested on every poll.
        self._attempted: dict[str, float] = {}
        self._mirror_task: asyncio.Task | None = None

    async def get(self, path: str) -> Art:
        cached = await asyncio.to_thread(self._read, path)
        if cached is not None:
            return cached
        if time.monotonic() < self._skip_until:
            return UNAVAILABLE
        return await self._fetch(path)

    def mirror(self, paths: Iterable[str]) -> None:
        """Bring `paths` up to date in the background, in the order given.

        Called having just reached the VM, which ends any pause. A pass already
        running is left to finish; the next poll picks up whatever it missed.
        """
        self._skip_until = 0.0
        if self._mirror_task is None or self._mirror_task.done():
            self._mirror_task = asyncio.create_task(self._mirror(list(paths)))

    async def aclose(self) -> None:
        if self._mirror_task is not None:
            self._mirror_task.cancel()
            with contextlib.suppress(asyncio.CancelledError):
                await self._mirror_task

    def _file_for(self, path: str) -> Path:
        # Hashed because the path comes from the request URL: it can't name
        # anything outside the directory this way, however it's spelled.
        return self.directory / hashlib.sha256(path.encode()).hexdigest()

    def _read(self, path: str) -> Art | None:
        """The file is the media type, a newline, then the image, so that the
        two can't get out of step with one another."""
        try:
            raw = self._file_for(path).read_bytes()
        except OSError:
            return None
        media_type, newline, content = raw.partition(b"\n")
        if not newline or not content:
            return None
        return Art(200, content, media_type.decode("ascii", "replace"))

    def _write(self, path: str, art: Art) -> None:
        tmp = None
        try:
            self.directory.mkdir(parents=True, exist_ok=True)
            # A unique name: a request and a mirror pass can fetch the same art
            # at once. Synced, as this box loses power rather than shutting down.
            fd, tmp = tempfile.mkstemp(dir=self.directory, prefix=".tmp-")
            with os.fdopen(fd, "wb") as f:
                f.write(art.media_type.encode("ascii", "replace") + b"\n" + art.content)
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp, self._file_for(path))
        except OSError as exc:
            logger.warning("could not save game art %s: %s", path, exc)
            if tmp is not None:
                Path(tmp).unlink(missing_ok=True)

    async def _fetch(self, path: str, known_since: float | None = None) -> Art:
        headers = dict(self._headers)
        if known_since is not None:
            headers["If-Modified-Since"] = formatdate(known_since, usegmt=True)
        try:
            async with self._client().stream(
                "GET", f"{self._base_url}/{path}", headers=headers, timeout=UPSTREAM_TIMEOUT
            ) as upstream:
                if upstream.status_code != 200:
                    self._skip_until = 0.0
                    return Art(upstream.status_code)
                chunks = []
                total = 0
                async for chunk in upstream.aiter_bytes():
                    total += len(chunk)
                    if total > MAX_PROXY_SIZE:
                        return TOO_LARGE
                    chunks.append(chunk)
                media_type = upstream.headers.get("content-type", "image/jpeg")
        except httpx.HTTPError:
            self._skip_until = time.monotonic() + self._backoff
            return UNAVAILABLE

        self._skip_until = 0.0
        art = Art(200, b"".join(chunks), media_type)
        if art.content and media_type.startswith("image/"):
            await asyncio.to_thread(self._write, path, art)
        return art

    def _due(self, path: str) -> bool:
        attempted = self._attempted.get(path)
        if attempted is not None and time.monotonic() - attempted < REFRESH_AFTER:
            return False
        try:
            return time.time() - self._file_for(path).stat().st_mtime >= REFRESH_AFTER
        except OSError:
            return True

    async def _refresh(self, path: str) -> None:
        file = self._file_for(path)
        try:
            known_since = file.stat().st_mtime
        except OSError:
            known_since = None

        art = await self._fetch(path, known_since)
        if art is UNAVAILABLE:
            return  # Says nothing about the art. Worth asking again next pass.

        self._attempted[path] = time.monotonic()
        try:
            if art.status == 304:
                os.utime(file)
            elif art.status in (404, 410):
                file.unlink(missing_ok=True)
        except OSError as exc:
            logger.warning("could not update game art %s: %s", path, exc)

    async def _mirror(self, paths: list[str]) -> None:
        try:
            queue = iter(await asyncio.to_thread(lambda: [p for p in paths if self._due(p)]))

            async def worker() -> None:
                for path in queue:
                    # The VM went away mid-pass. The remaining hundreds of games
                    # would each only find that out for themselves.
                    if time.monotonic() < self._skip_until:
                        return
                    await self._refresh(path)

            async with asyncio.TaskGroup() as group:
                for _ in range(MIRROR_CONCURRENCY):
                    group.create_task(worker())
        except Exception:
            logger.exception("mirroring game art failed")
