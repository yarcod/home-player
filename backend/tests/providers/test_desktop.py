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


class TestRegistration:
    def _registered(self, tmp_path: Path, config_yaml: str) -> set[str]:
        from home_player.main import build_app
        config_file = tmp_path / "config.yaml"
        config_file.write_text(config_yaml)
        return {p.id for p in build_app(config_file).state.registry.all()}

    def test_desktop_not_registered_unless_configured(self, tmp_path: Path):
        assert self._registered(tmp_path, "providers: {}\n") == set()

    def test_waydroid_still_registers_from_config(self, tmp_path: Path):
        assert self._registered(tmp_path, "providers:\n  waydroid: {}\n") == {"waydroid"}


class TestDesktopProvider:
    @pytest.fixture
    async def provider(self, tmp_path: Path):
        apps_dir = tmp_path / "applications"
        apps_dir.mkdir()
        (apps_dir / "firefox.desktop").write_text(FIREFOX_DESKTOP)
        (apps_dir / "plasmashell.desktop").write_text(HIDDEN_DESKTOP)
        p = DesktopProvider()
        await p.setup({"apps": ["firefox", "plasmashell"], "_scan_dirs": [str(apps_dir)]})
        return p

    async def test_shows_nothing_without_an_allowlist(self, tmp_path: Path):
        (tmp_path / "firefox.desktop").write_text(FIREFOX_DESKTOP)
        p = DesktopProvider()
        await p.setup({"_scan_dirs": [str(tmp_path)]})
        assert await p.poll() == []

    async def test_shows_only_allowlisted_apps(self, tmp_path: Path):
        (tmp_path / "firefox.desktop").write_text(FIREFOX_DESKTOP)
        (tmp_path / "other.desktop").write_text(FIREFOX_DESKTOP.replace("Firefox", "Other"))
        p = DesktopProvider()
        await p.setup({"apps": ["firefox"], "_scan_dirs": [str(tmp_path)]})
        rows = await p.poll()
        assert [i.title for i in rows[0].items] == ["Firefox"]

    async def test_finds_apps_under_xdg_data_dirs(self, tmp_path: Path, monkeypatch):
        # NixOS has no /usr/share/applications; a system package's entries sit
        # under /run/current-system/sw/share, which only XDG_DATA_DIRS names.
        apps = tmp_path / "sw/share/applications"
        apps.mkdir(parents=True)
        # A name no real machine has, so the host's own entries cannot pass it.
        (apps / "hp-test-chat.desktop").write_text(FIREFOX_DESKTOP.replace("Firefox", "Chat"))
        monkeypatch.setenv("XDG_DATA_DIRS", f"/nonexistent:{tmp_path / 'sw/share'}")
        p = DesktopProvider()
        await p.setup({"apps": ["hp-test-chat"]})
        rows = await p.poll()
        assert [i.title for i in rows[0].items] == ["Chat"]

    async def test_waydroid_entries_stay_with_their_own_provider(self, tmp_path: Path):
        (tmp_path / "netflix.desktop").write_text(
            FIREFOX_DESKTOP.replace("Network;WebBrowser;", "X-WayDroid-App;")
        )
        p = DesktopProvider()
        await p.setup({"apps": ["netflix"], "_scan_dirs": [str(tmp_path)]})
        assert await p.poll() == []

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

    async def test_app_has_exec_then_details_candidate(self, provider):
        from home_player.models import Capability
        rows = await provider.poll()
        item = next(i for i in rows[0].items if i.title == "Firefox")
        reqs = [c.requires for c in item.actions]
        assert reqs == [Capability.EXEC, Capability.DETAILS]
        assert item.actions[0].type == "exec"
        assert "firefox" in item.actions[0].value
        assert item.actions[1].type == "details"
        assert item.actions[1].value == item.id
