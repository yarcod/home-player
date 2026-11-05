import pytest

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
