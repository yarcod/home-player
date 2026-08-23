"""Which arrived titles have already had their send-off.

The row announces an arrival exactly once and then drops it. "Exactly once"
has to outlive the page, so the client reports the celebration it played and
this remembers it — otherwise every reload would replay the same goodbye for
a film that landed weeks ago.

Keyed by `upcoming.identity`, so the record follows the title rather than
whichever provider happened to mention it.
"""

from __future__ import annotations

import contextlib
import json
import os
import tempfile
from datetime import datetime, timezone
from pathlib import Path


class ArrivalStore:
    def __init__(self, path: Path) -> None:
        self._path = path

    def _read(self) -> dict[str, str]:
        try:
            return json.loads(self._path.read_text())
        except (OSError, ValueError):
            # Worst case is one replayed celebration, which is a far better
            # failure than refusing to serve the rows at all.
            return {}

    def celebrated(self) -> set[str]:
        return set(self._read())

    def mark(self, key: str) -> None:
        data = self._read()
        data[key] = datetime.now(timezone.utc).isoformat()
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
