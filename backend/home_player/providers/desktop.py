from __future__ import annotations

import configparser
import logging
import os
import re
from pathlib import Path

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

# XDG field codes: %f, %F, %u, %U, %d, %D, %n, %N, %i, %c, %k, %v, %m
_XDG_FIELD_CODES = re.compile(r"\s*%[fFuUdDnNickvm]")

logger = logging.getLogger(__name__)


def default_scan_dirs() -> list[str]:
    """Where .desktop entries live: the user's own, then each XDG data dir.

    XDG_DATA_DIRS is what finds a NixOS system package's entries, under
    /run/current-system/sw/share; the /usr dirs cover everyone else.
    """
    xdg = os.environ.get("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
    dirs = [str(Path.home() / ".local/share/applications")]
    dirs += [str(Path(d) / "applications") for d in xdg.split(":") if d]
    dirs += ["/usr/local/share/applications", "/usr/share/applications"]
    return list(dict.fromkeys(dirs))


class DesktopProvider(Provider):
    id = "desktop"
    poll_interval = 60

    async def setup(self, config: dict) -> None:
        # An allowlist: a machine's .desktop entries are mostly tools nobody wants
        # on a TV, so an entry shows only when named here, by file name sans suffix.
        self._apps = set(config.get("apps", []))
        self._scan_dirs = config.get("_scan_dirs") or default_scan_dirs()

    async def poll(self) -> list[Row]:
        items = []
        seen = set()
        for dir_path in self._scan_dirs:
            d = Path(dir_path)
            if not d.is_dir():
                continue
            for f in sorted(d.glob("*.desktop")):
                if f.stem in seen or f.stem not in self._apps:
                    continue
                seen.add(f.stem)
                item = self._parse_desktop(f)
                if item:
                    items.append(item)

        if not items:
            return []
        return [Row(
            id="apps",
            title="Apps",
            title_key="row-apps",
            card_style=CardStyle.POSTER,
            priority=80,
            items=items,
        )]

    def _parse_desktop(self, path: Path) -> Item | None:
        try:
            cp = configparser.ConfigParser(interpolation=None)
            cp.read(str(path), encoding="utf-8")
            entry = cp["Desktop Entry"]
        except (KeyError, configparser.Error):
            return None

        if entry.get("Type") != "Application":
            return None
        if entry.get("NoDisplay", "false").lower() == "true":
            return None

        name = entry.get("Name", path.stem)
        exec_cmd = _XDG_FIELD_CODES.sub("", entry.get("Exec", "")).strip()
        icon = entry.get("Icon")

        app_id = path.stem

        categories = entry.get("Categories", "")
        if "X-WayDroid-App" in categories:
            return None

        full_id = f"desktop:{app_id}"
        actions = [
            ActionCandidate(type=ActionType.EXEC, value=exec_cmd, requires=Capability.EXEC),
            ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
        ]
        return Item(
            id=full_id,
            title=name,
            type=ItemType.APP,
            poster_url=f"icon://{icon}" if icon else None,
            actions=actions,
            action=Action(type=ActionType.EXEC, value=exec_cmd),
        )
