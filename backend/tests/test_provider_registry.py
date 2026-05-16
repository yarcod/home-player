import pytest

from home_player.models import Action, ActionType, CardStyle, Item, ItemType, Row
from home_player.providers import Provider, ProviderRegistry


class FakeProvider(Provider):
    id = "fake"
    poll_interval = 60

    async def setup(self, config: dict) -> None:
        self.was_setup = True

    async def poll(self) -> list[Row]:
        return [
            Row(
                id="fake-row",
                title="Fake",
                card_style=CardStyle.POSTER,
                priority=50,
                items=[
                    Item(
                        id="fake:1",
                        title="Fake Item",
                        type=ItemType.MOVIE,
                        action=Action(type=ActionType.URL, value="fake://1"),
                    )
                ],
            )
        ]


class TestProvider:
    def test_abstract_methods(self):
        with pytest.raises(TypeError):
            Provider()


class TestProviderRegistry:
    async def test_register_and_setup(self):
        registry = ProviderRegistry()
        provider = FakeProvider()
        registry.register(provider)
        await registry.setup_all({"fake": {"key": "value"}})
        assert provider.was_setup

    async def test_poll_all(self):
        registry = ProviderRegistry()
        registry.register(FakeProvider())
        await registry.setup_all({"fake": {}})
        rows = await registry.poll_all()
        assert len(rows) == 1
        assert rows[0].id == "fake-row"

    def test_get_provider(self):
        registry = ProviderRegistry()
        provider = FakeProvider()
        registry.register(provider)
        assert registry.get("fake") is provider
        assert registry.get("nonexistent") is None
