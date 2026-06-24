from __future__ import annotations

import configparser
import logging
from pathlib import Path

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)

_DEFAULT_DIRS = [str(Path.home() / ".local/share/applications")]


class WaydroidProvider(Provider):
    id = "waydroid"
    poll_interval = 30

    async def setup(self, config: dict) -> None:
        self._enabled = config.get("enabled", True)
        self._scan_dirs = config.get("_scan_dirs", _DEFAULT_DIRS)

    async def poll(self) -> list[Row]:
        if not self._enabled:
            return []

        items = []
        for dir_path in self._scan_dirs:
            d = Path(dir_path)
            if not d.is_dir():
                continue
            for f in sorted(d.glob("*.desktop")):
                item = self._parse_waydroid_desktop(f)
                if item:
                    items.append(item)

        if not items:
            return []
        return [Row(
            id="apps",
            title="Apps",
            card_style=CardStyle.POSTER,
            priority=80,
            items=items,
        )]

    def _parse_waydroid_desktop(self, path: Path) -> Item | None:
        try:
            cp = configparser.ConfigParser(interpolation=None)
            cp.read(str(path), encoding="utf-8")
            entry = cp["Desktop Entry"]
        except (KeyError, configparser.Error):
            return None

        categories = entry.get("Categories", "")
        if "X-WayDroid-App" not in categories:
            return None

        if entry.get("NoDisplay", "false").lower() == "true":
            return None

        name = entry.get("Name", path.stem)
        exec_cmd = entry.get("Exec", "")
        icon = entry.get("Icon")

        full_id = f"waydroid:{path.stem}"
        actions = [
            ActionCandidate(type=ActionType.EXEC, value=exec_cmd, requires=Capability.EXEC),
            ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
        ]
        return Item(
            id=full_id,
            title=name,
            type=ItemType.APP,
            poster_url=icon,
            actions=actions,
            action=Action(type=ActionType.EXEC, value=exec_cmd),
        )
