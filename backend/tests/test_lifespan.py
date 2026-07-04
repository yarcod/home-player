"""Lifespan wiring: gpu_client.watch_events() must be started on app startup
and gpu_client.aclose() must be called on shutdown - this was promised
coverage that never landed when the gpu_client plumbing was added to
create_app's lifespan context manager."""

import asyncio

from home_player.main import create_app


class FakeGpuClient:
    def __init__(self):
        self.watch_started = asyncio.Event()
        self.closed = False

    async def watch_events(self) -> None:
        self.watch_started.set()
        # Simulate a long-lived streaming connection until cancelled at shutdown.
        await asyncio.Event().wait()

    async def aclose(self) -> None:
        self.closed = True


async def test_lifespan_starts_watch_events_and_closes_gpu_client():
    fake = FakeGpuClient()
    app = create_app(gpu_client=fake)

    async with app.router.lifespan_context(app):
        await asyncio.wait_for(fake.watch_started.wait(), timeout=2)
        assert fake.closed is False

    assert fake.closed is True
