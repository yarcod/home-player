from __future__ import annotations

import logging
import re

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)

_PACKAGE = re.compile(r"^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z][A-Za-z0-9_]*)+$")


class WaydroidProvider(Provider):
    id = "waydroid"
    poll_interval = 300

    async def setup(self, config: dict) -> None:
        # An allowlist, as Android also lists Contacts, Clock and the like. The
        # backend can't discover apps anyway: Waydroid's entries live in the
        # kiosk user's home, which this service can't read.
        self._apps = config.get("apps", [])

    async def poll(self) -> list[Row]:
        items = [item for app in self._apps if (item := self._item(app))]
        if not items:
            return []
        return [Row(
            id="apps",
            title="Apps",
            card_style=CardStyle.POSTER,
            priority=80,
            items=items,
        )]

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
            actions=[
                ActionCandidate(type=ActionType.EXEC, value=command, requires=Capability.EXEC),
                ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
            ],
            action=Action(type=ActionType.EXEC, value=command),
        )
