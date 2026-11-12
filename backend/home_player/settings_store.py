"""Household-wide UI settings (currently the display language)."""

from __future__ import annotations

import contextlib
import json
import os
import tempfile
from pathlib import Path

DEFAULT_LANGUAGE = "sv"


class SettingsStore:
    def __init__(self, path: Path) -> None:
        self._path = path

    def _read(self) -> dict:
        try:
            data = json.loads(self._path.read_text())
        except (OSError, ValueError):
            return {}
        return data if isinstance(data, dict) else {}

    def language(self) -> str:
        value = self._read().get("language")
        return value if isinstance(value, str) and value else DEFAULT_LANGUAGE

    def set_language(self, tag: str) -> None:
        data = self._read()
        data["language"] = tag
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
