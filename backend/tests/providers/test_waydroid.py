import pytest
from pathlib import Path

from home_player.models import ActionType
from home_player.providers.waydroid import WaydroidProvider


WAYDROID_DESKTOP = """\
[Desktop Entry]
Type=Application
Name=Netflix
Exec=waydroid app launch com.netflix.mediaclient
Icon=/home/user/.local/share/waydroid/icons/com.netflix.mediaclient.png
Categories=X-WayDroid-App;
"""


class TestWaydroidProvider:
    @pytest.fixture
    async def provider(self, tmp_path: Path):
        apps_dir = tmp_path / "applications"
        apps_dir.mkdir()
        (apps_dir / "waydroid.netflix.desktop").write_text(WAYDROID_DESKTOP)
        p = WaydroidProvider()
        await p.setup({"enabled": True, "_scan_dirs": [str(apps_dir)]})
        return p

    async def test_discovers_waydroid_apps(self, provider):
        rows = await provider.poll()
        assert len(rows) == 1
        assert rows[0].items[0].title == "Netflix"

    async def test_action_launches_waydroid(self, provider):
        rows = await provider.poll()
        item = rows[0].items[0]
        assert item.action.type == ActionType.EXEC
        assert "waydroid app launch com.netflix.mediaclient" in item.action.value

    async def test_disabled_returns_empty(self, tmp_path: Path):
        p = WaydroidProvider()
        await p.setup({"enabled": False})
        rows = await p.poll()
        assert rows == []
