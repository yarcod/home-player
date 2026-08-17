"""Lifespan wiring: gpu_client.watch_events() must be started on app startup
and gpu_client.aclose() must be called on shutdown - this was promised
coverage that never landed when the gpu_client plumbing was added to
create_app's lifespan context manager."""

import asyncio

from home_player.main import create_app
from home_player.launch import LaunchManager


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


async def test_lifespan_closes_launch_manager_before_gpu_client():
    """LaunchManager.aclose() must run before gpu_client.aclose() so a live
    session's `_run` can't be destroyed pending, or its timeout-path
    delete_claim fire, against an already-closed client."""
    order: list[str] = []

    class FakeGpuClientOrdered(FakeGpuClient):
        async def aclose(self) -> None:
            order.append("gpu_client")
            await super().aclose()

    fake = FakeGpuClientOrdered()
    broadcast_calls: list[dict] = []
    launch_manager = LaunchManager(None, broadcast_calls.append, vm_map={}, default_profile="Q-8C")
    real_aclose = launch_manager.aclose

    async def tracked_aclose() -> None:
        order.append("launch_manager")
        await real_aclose()

    launch_manager.aclose = tracked_aclose  # type: ignore[method-assign]
    app = create_app(gpu_client=fake, launch_manager=launch_manager)

    async with app.router.lifespan_context(app):
        pass

    assert order == ["launch_manager", "gpu_client"]
