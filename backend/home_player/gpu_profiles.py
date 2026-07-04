"""Server-side per-game GPU profile overrides (replaces the shell-local store)."""

from __future__ import annotations

import contextlib
import json
import os
import tempfile
from pathlib import Path

VALID_PROFILES = ("Q-8C", "Q-12C", "Q-24C")


class GpuProfileStore:
    def __init__(self, path: Path) -> None:
        self._path = path

    def _read(self) -> dict[str, str]:
        try:
            return json.loads(self._path.read_text())
        except (OSError, ValueError):
            return {}

    def get(self, item_id: str) -> str | None:
        return self._read().get(item_id)

    def set(self, item_id: str, profile: str) -> None:
        if profile not in VALID_PROFILES:
            raise ValueError(f"invalid profile {profile!r}")
        data = self._read()
        data[item_id] = profile
        self._path.parent.mkdir(parents=True, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=self._path.parent)
        try:
            with os.fdopen(fd, "w") as f:
                json.dump(data, f)
            os.replace(tmp, self._path)
        except BaseException:
            with contextlib.suppress(OSError):
                os.unlink(tmp)
            raise
