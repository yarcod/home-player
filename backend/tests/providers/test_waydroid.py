from pathlib import Path

import pytest
from httpx import ASGITransport, AsyncClient

from home_player.config import AppConfig
from home_player.main import create_app
from home_player.models import ActionType, Capability, ItemType
from home_player.providers.waydroid import WaydroidProvider


class TestWaydroidProvider:
    @pytest.fixture
    async def provider(self):
        p = WaydroidProvider()
        await p.setup({"apps": [
            {"name": "Netflix", "package": "com.netflix.mediaclient"},
            {"name": "SVT Play", "package": "se.svt.android.svtplay"},
        ]})
        return p

    async def test_lists_the_configured_apps_in_order(self, provider):
        rows = await provider.poll()
        assert len(rows) == 1
        assert rows[0].id == "apps"
        assert [i.title for i in rows[0].items] == ["Netflix", "SVT Play"]
        assert rows[0].items[0].type == ItemType.APP

    async def test_action_opens_the_app_by_package(self, provider):
        rows = await provider.poll()
        item = rows[0].items[0]
        assert item.action.type == ActionType.EXEC
        assert item.action.value == "android-launch com.netflix.mediaclient"

    async def test_app_has_exec_then_details_candidate(self, provider):
        rows = await provider.poll()
        item = rows[0].items[0]
        assert [c.requires for c in item.actions] == [Capability.EXEC, Capability.DETAILS]
        assert item.actions[1].value == item.id

    async def test_no_apps_means_no_row(self):
        p = WaydroidProvider()
        await p.setup({})
        assert await p.poll() == []

    async def test_an_unusable_entry_is_skipped_not_fatal(self):
        p = WaydroidProvider()
        await p.setup({"apps": [{"name": "Broken"}, {"name": "Ok", "package": "a.b"}]})
        rows = await p.poll()
        assert [i.title for i in rows[0].items] == ["Ok"]

    async def test_a_package_that_could_smuggle_arguments_is_skipped(self):
        p = WaydroidProvider()
        await p.setup({"apps": [{"name": "Bad", "package": "a.b --evil"}]})
        assert await p.poll() == []


class TestWaydroidDiscovery:
    """Apps installed in Android show up without being configured: the
    android role writes `apps.tsv` ("package<TAB>name" lines) next to the
    icons."""

    async def _provider(self, tmp_path, lines, **config):
        (tmp_path / "apps.tsv").write_text("".join(f"{line}\n" for line in lines))
        p = WaydroidProvider()
        await p.setup({"icon_dir": str(tmp_path), **config})
        return p

    async def test_installed_apps_follow_the_configured_ones_by_name(self, tmp_path):
        p = await self._provider(tmp_path, [
            "se.svt.android.svtplay\tSVT Play",
            "com.aurora.store\tAurora Store",
            "com.example.app\tAnother App",
        ], apps=[{"name": "Aurora", "package": "com.aurora.store"}])
        items = (await p.poll())[0].items
        assert [i.title for i in items] == ["Aurora", "Another App", "SVT Play"]
        assert items[2].action.value == "android-launch se.svt.android.svtplay"

    async def test_androids_own_apps_are_hidden(self, tmp_path):
        p = await self._provider(tmp_path, [
            "com.android.settings\tSettings",
            "org.lineageos.jelly\tBrowser",
            "se.svt.android.svtplay\tSVT Play",
        ])
        assert [i.title for i in (await p.poll())[0].items] == ["SVT Play"]

    async def test_hidden_prefixes_can_be_set(self, tmp_path):
        p = await self._provider(tmp_path, [
            "com.android.settings\tSettings",
            "se.svt.android.svtplay\tSVT Play",
        ], hide=["se.svt."])
        assert [i.title for i in (await p.poll())[0].items] == ["Settings"]

    async def test_a_configured_app_is_shown_even_if_hidden(self, tmp_path):
        p = await self._provider(tmp_path, ["com.android.settings\tSettings"],
                                 apps=[{"name": "Android settings", "package": "com.android.settings"}])
        assert [i.title for i in (await p.poll())[0].items] == ["Android settings"]

    async def test_bad_lines_are_skipped(self, tmp_path):
        p = await self._provider(tmp_path, [
            "no-tab-here",
            "a.b --evil\tEvil",
            "se.svt.android.svtplay\t",
            "com.example.ok\tOk",
        ])
        assert [i.title for i in (await p.poll())[0].items] == ["Ok"]

    async def test_discovery_can_be_turned_off(self, tmp_path):
        p = await self._provider(tmp_path, ["com.example.ok\tOk"], discover=False)
        assert await p.poll() == []

    async def test_no_list_means_only_the_configured_apps(self, tmp_path):
        p = WaydroidProvider()
        await p.setup({"icon_dir": str(tmp_path), "apps": [{"name": "Ok", "package": "a.b"}]})
        assert [i.title for i in (await p.poll())[0].items] == ["Ok"]

    async def test_a_newly_installed_app_appears_on_the_next_poll(self, tmp_path):
        p = await self._provider(tmp_path, ["com.example.ok\tOk"])
        (tmp_path / "apps.tsv").write_text("com.example.ok\tOk\nse.svt.android.svtplay\tSVT Play\n")
        assert [i.title for i in (await p.poll())[0].items] == ["Ok", "SVT Play"]


PNG = b"\x89PNG\r\n\x1a\nfake"


class TestWaydroidIcons:
    async def test_item_has_icon_when_present(self, tmp_path):
        (tmp_path / "se.svt.android.svtplay.png").write_bytes(PNG)
        p = WaydroidProvider()
        await p.setup({"icon_dir": str(tmp_path), "apps": [
            {"name": "SVT Play", "package": "se.svt.android.svtplay"},
            {"name": "Aurora", "package": "com.aurora.store"},
        ]})
        svt, aurora = (await p.poll())[0].items
        assert svt.poster_url == "/waydroid-icon/se.svt.android.svtplay"
        assert aurora.poster_url is None

    async def test_icon_dir_defaults_to_where_the_kiosk_copies_them(self):
        p = WaydroidProvider()
        await p.setup({})
        assert p._icon_dir == Path("/var/lib/waydroid-icons")


class TestWaydroidIconRoute:
    async def _client(self, icon_dir):
        app = create_app(config=AppConfig(providers={"waydroid": {"icon_dir": str(icon_dir)}}))
        return AsyncClient(transport=ASGITransport(app=app), base_url="http://test")

    async def test_waydroid_icon_route(self, tmp_path):
        (tmp_path / "se.svt.android.svtplay.png").write_bytes(PNG)
        (tmp_path.parent / "etc.png").write_bytes(PNG)
        async with await self._client(tmp_path) as c:
            ok = await c.get("/waydroid-icon/se.svt.android.svtplay")
            assert ok.status_code == 200
            assert ok.headers["content-type"] == "image/png"
            assert ok.content == PNG
            assert (await c.get("/waydroid-icon/..%2Fetc")).status_code == 404
            assert (await c.get("/waydroid-icon/../etc")).status_code == 404
            assert (await c.get("/waydroid-icon/com.aurora.store")).status_code == 404
