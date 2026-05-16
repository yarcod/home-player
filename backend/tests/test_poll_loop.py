import asyncio
from unittest.mock import AsyncMock

from home_player.cache import RowCache
from home_player.main import poll_provider
from home_player.models import CardStyle, Row


class FakeProvider:
    id = "fake"
    poll_interval = 1

    def __init__(self, rows):
        self._rows = rows

    async def poll(self):
        return self._rows


async def test_poll_provider_updates_cache():
    cache = RowCache()
    row = Row(id="r1", title="R1", card_style=CardStyle.POSTER, priority=10, items=[])
    provider = FakeProvider([row])
    on_update = AsyncMock()

    task = asyncio.create_task(poll_provider(provider, cache, on_update))
    await asyncio.sleep(0.1)
    task.cancel()
    try:
        await task
    except asyncio.CancelledError:
        pass

    assert cache.get("r1") is not None
    on_update.assert_called()
