from __future__ import annotations

import logging
import re
from pathlib import Path

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)

_PACKAGE = re.compile(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$")
# Android keeps each app's icon in the kiosk user's home; a root service copies
# them here, as `<package>.png`, for this service to read.
DEFAULT_ICON_DIR = "/var/lib/waydroid-icons"
# Next to the icons, the same service lists every app Android's launcher has,
# one "package<TAB>name" line each, so an app shows up once it is installed.
APP_LIST = "apps.tsv"
# Android's own apps (Settings, Contacts, Clock and the like), left off the TV
# unless configured by name.
DEFAULT_HIDE = ("com.android.", "org.lineageos.")


def icon_path(icon_dir: str | Path, package: str) -> Path | None:
    """The icon file for `package`, or None for a name that isn't a package
    (so can't climb out of `icon_dir`) or an app with no icon."""
    if not _PACKAGE.match(package):
        return None
    path = Path(icon_dir) / f"{package}.png"
    return path if path.is_file() else None


class WaydroidProvider(Provider):
    id = "waydroid"
    poll_interval = 300

    async def setup(self, config: dict) -> None:
        # Named apps come first, in this order and under these names; every
        # other installed app follows, unless its package starts with a hidden
        # prefix.
        self._apps = config.get("apps", [])
        self._icon_dir = Path(config.get("icon_dir", DEFAULT_ICON_DIR))
        self._discover = config.get("discover", True)
        self._hide = tuple(config.get("hide", DEFAULT_HIDE))

    async def poll(self) -> list[Row]:
        apps = list(self._apps)
        if self._discover:
            named = {app.get("package") for app in apps}
            found = [
                app for app in self._installed()
                if app["package"] not in named and not app["package"].startswith(self._hide)
            ]
            apps += sorted(found, key=lambda app: app["name"].casefold())
        items = [item for app in apps if (item := self._item(app))]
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

    def _installed(self) -> list[dict]:
        """The apps in Android's launcher, as the android role last listed them.
        Read on every poll, which is how a new app appears."""
        try:
            text = (self._icon_dir / APP_LIST).read_text(encoding="utf-8", errors="replace")
        except OSError:
            return []
        apps = []
        for line in text.splitlines():
            package, _, name = line.partition("\t")
            if _PACKAGE.match(package) and name.strip():
                apps.append({"name": name.strip(), "package": package})
        return apps

    def _item(self, app: dict) -> Item | None:
        name, package = app.get("name"), app.get("package")
        if not name or not package or not _PACKAGE.match(package):
            logger.warning("Skipping Android app with no usable name or package: %s", app)
            return None

        full_id = f"waydroid:{package}"
        command = f"android-launch {package}"
        return Item(
            id=full_id,
            title=name,
            type=ItemType.APP,
            # Only once Android has made one, or the card would show a hole.
            poster_url=f"/waydroid-icon/{package}" if icon_path(self._icon_dir, package) else None,
            actions=[
                ActionCandidate(type=ActionType.EXEC, value=command, requires=Capability.EXEC),
                ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
            ],
            action=Action(type=ActionType.EXEC, value=command),
        )
