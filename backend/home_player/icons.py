"""Freedesktop icon lookup for the /icon/{name} endpoint.

The desktop provider emits `icon://<name>` poster URLs; browsers cannot read
the system icon theme, so the backend resolves the name to a concrete file.
A full icon-theme-spec walk (inheritance, index.theme) is overkill here — we
index every icon file under the search dirs once and pick the best candidate:
SVG beats PNG, larger raster sizes beat smaller ones.
"""
from __future__ import annotations

import logging
import os
import re
from pathlib import Path

logger = logging.getLogger(__name__)


def default_icon_dirs() -> list[Path]:
    """Icon search dirs: XDG data dirs plus user/nix/flatpak/snap locations."""
    dirs = [
        Path.home() / ".local/share/icons",
        Path.home() / ".nix-profile/share/icons",
        Path.home() / ".local/share/flatpak/exports/share/icons",
        Path("/var/lib/flatpak/exports/share/icons"),
        Path("/var/lib/snapd/desktop/icons"),
    ]
    xdg = os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
    dirs += [Path(d) / "icons" for d in xdg.split(":") if d]
    dirs += [Path("/usr/share/icons"), Path("/usr/share/pixmaps")]
    seen: set[Path] = set()
    return [d for d in dirs if not (d in seen or seen.add(d))]

MEDIA_TYPES = {
    ".svg": "image/svg+xml",
    ".svgz": "image/svg+xml",
    ".png": "image/png",
    ".xpm": "image/x-xpixmap",
}

_SIZE_SEGMENT = re.compile(r"^(\d+)(?:x\1)?(?:@\dx)?$")

# name -> (score, path), cached per search-dir tuple
_index_cache: dict[tuple[Path, ...], dict[str, tuple[int, Path]]] = {}


def _score(path: Path) -> int:
    suffix = path.suffix.lower()
    if suffix in (".svg", ".svgz"):
        return 1_000_000
    if suffix == ".xpm":
        return 1
    size = 0
    for part in path.parts:
        m = _SIZE_SEGMENT.match(part)
        if m:
            size = max(size, int(m.group(1)))
    return size


def _build_index(dirs: tuple[Path, ...]) -> dict[str, tuple[int, Path]]:
    index: dict[str, tuple[int, Path]] = {}
    for d in dirs:
        if not d.is_dir():
            continue
        # followlinks: nix/flatpak profiles are symlink trees into their stores.
        for root, _subdirs, files in os.walk(d, followlinks=True):
            for f in files:
                p = Path(root) / f
                if p.suffix.lower() not in MEDIA_TYPES or not p.is_file():
                    continue
                score = _score(p)
                current = index.get(p.stem)
                if current is None or score > current[0]:
                    index[p.stem] = (score, p)
    return index


def find_icon(name: str, search_dirs: list[Path] | None = None) -> Path | None:
    """Resolve an icon name to the best available file, or None."""
    if "/" in name or ".." in name:
        return None
    dirs = tuple(search_dirs if search_dirs is not None else default_icon_dirs())
    index = _index_cache.get(dirs)
    if index is None:
        index = _build_index(dirs)
        _index_cache[dirs] = index
        logger.info("Indexed %d icons from %s", len(index), [str(d) for d in dirs])
    entry = index.get(name)
    return entry[1] if entry else None
