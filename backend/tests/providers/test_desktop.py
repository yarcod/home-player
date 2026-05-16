import pytest
from pathlib import Path

from home_player.models import ActionType, CardStyle
from home_player.providers.desktop import DesktopProvider


FIREFOX_DESKTOP = """\
[Desktop Entry]
Type=Application
Name=Firefox
Exec=firefox %u
Icon=firefox
Categories=Network;WebBrowser;
"""

HIDDEN_DESKTOP = """\
[Desktop Entry]
Type=Application
Name=Plasma Shell
Exec=plasmashell
NoDisplay=true
"""


class TestDesktopProvider:
    @pytest.fixture
    async def provider(self, tmp_path: Path):
        apps_dir = tmp_path / "applications"
        apps_dir.mkdir()
        (apps_dir / "firefox.desktop").write_text(FIREFOX_DESKTOP)
        (apps_dir / "plasmashell.desktop").write_text(HIDDEN_DESKTOP)
        p = DesktopProvider()
        await p.setup({"hidden_apps": [], "_scan_dirs": [str(apps_dir)]})
        return p

    async def test_finds_visible_apps(self, provider):
        rows = await provider.poll()
        assert len(rows) == 1
        row = rows[0]
        assert row.id == "apps"
        assert row.card_style == CardStyle.POSTER
        names = [i.title for i in row.items]
        assert "Firefox" in names

    async def test_hides_nodisplay_apps(self, provider):
        rows = await provider.poll()
        names = [i.title for i in rows[0].items]
        assert "Plasma Shell" not in names

    async def test_action_is_exec(self, provider):
        rows = await provider.poll()
        item = rows[0].items[0]
        assert item.action.type == ActionType.EXEC
        assert "firefox" in item.action.value
