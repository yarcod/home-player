"""Game art has to outlive the gaming VM, which is off most of the time.

These run against a fake game-sync: an httpx MockTransport standing in for the
VM, switched on and off per test.
"""

import asyncio
import os
import time

import httpx
import pytest
from httpx import ASGITransport, AsyncClient

from home_player.art_cache import REFRESH_AFTER, ArtCache
from home_player.config import AppConfig
from home_player.main import MAX_PROXY_SIZE, create_app
from home_player.providers import ProviderRegistry
from home_player.providers.gamesync import GameSyncProvider

JPEG = {"content-type": "image/jpeg"}
GAMESYNC_ONLY = {"gamesync": {"url": "http://vm:9766"}}


class FakeVM:
    def __init__(self):
        self.online = True
        self.files: dict[str, bytes] = {}
        self.requests: list[httpx.Request] = []
        self.gate: asyncio.Event | None = None
        self.in_flight = 0
        self.peak = 0

    async def __call__(self, request: httpx.Request) -> httpx.Response:
        self.requests.append(request)
        if not self.online:
            raise httpx.ConnectError("no route to host", request=request)
        self.in_flight += 1
        self.peak = max(self.peak, self.in_flight)
        try:
            if self.gate is not None:
                await self.gate.wait()
            else:
                await asyncio.sleep(0)
        finally:
            self.in_flight -= 1
        body = self.files.get(request.url.path)
        if body is None:
            return httpx.Response(404, content=b'{"detail":"Not Found"}',
                                  headers={"content-type": "application/json"})
        return httpx.Response(200, content=body, headers=JPEG)

    @property
    def paths(self) -> list[str]:
        return [r.url.path for r in self.requests]

    def client(self) -> httpx.AsyncClient:
        return httpx.AsyncClient(transport=httpx.MockTransport(self))


@pytest.fixture
def vm():
    return FakeVM()


def _art_files(directory):
    return [p for p in directory.rglob("*") if p.is_file()] if directory.exists() else []


def _app(vm, art_dir, **kwargs):
    config = AppConfig(providers={**GAMESYNC_ONLY, "jellyfin": {"url": "http://jellyfin:8096"}})
    return create_app(config=config, proxy_client=vm.client(), art_cache_dir=art_dir, **kwargs)


def _app_answering(handler, art_dir):
    return create_app(
        config=AppConfig(providers=GAMESYNC_ONLY),
        proxy_client=httpx.AsyncClient(transport=httpx.MockTransport(handler)),
        art_cache_dir=art_dir,
    )


async def _get(app, path):
    async with AsyncClient(transport=ASGITransport(app=app), base_url="http://test") as c:
        return await c.get(path)


class TestProxy:
    async def test_a_miss_is_fetched_stored_and_returned(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        resp = await _get(_app(vm, tmp_path), "/proxy/gamesync/covers/a.jpg")
        assert resp.status_code == 200
        assert resp.content == b"art"
        assert resp.headers["content-type"] == "image/jpeg"
        assert len(_art_files(tmp_path)) == 1

    async def test_cached_art_is_served_with_the_vm_off(self, vm, tmp_path):
        vm.files["/logos/a.png"] = b"logo"
        await _get(_app(vm, tmp_path), "/proxy/gamesync/logos/a.png")
        vm.online = False
        vm.requests.clear()

        # A fresh app: the cache has to outlive a backend restart too.
        resp = await _get(_app(vm, tmp_path), "/proxy/gamesync/logos/a.png")

        assert resp.status_code == 200
        assert resp.content == b"logo"
        assert resp.headers["content-type"] == "image/jpeg"
        assert vm.requests == []

    async def test_a_hit_does_not_touch_a_running_vm_either(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        app = _app(vm, tmp_path)
        await _get(app, "/proxy/gamesync/covers/a.jpg")
        vm.requests.clear()
        await _get(app, "/proxy/gamesync/covers/a.jpg")
        assert vm.requests == []

    async def test_a_404_is_passed_on_and_not_cached(self, vm, tmp_path):
        app = _app(vm, tmp_path)
        assert (await _get(app, "/proxy/gamesync/covers/a.jpg")).status_code == 404
        assert _art_files(tmp_path) == []

        vm.files["/covers/a.jpg"] = b"art"
        assert (await _get(app, "/proxy/gamesync/covers/a.jpg")).content == b"art"

    async def test_a_page_that_is_not_an_image_is_not_cached(self, tmp_path):
        async def handler(request):
            return httpx.Response(200, content=b"<html>", headers={"content-type": "text/html"})

        resp = await _get(_app_answering(handler, tmp_path), "/proxy/gamesync/covers/a.jpg")
        assert resp.content == b"<html>"
        assert _art_files(tmp_path) == []

    async def test_oversized_art_is_refused_and_not_cached(self, vm, tmp_path):
        vm.files["/covers/huge.jpg"] = b"x" * (MAX_PROXY_SIZE + 1)
        resp = await _get(_app(vm, tmp_path), "/proxy/gamesync/covers/huge.jpg")
        assert resp.status_code == 502
        assert b"too large" in resp.content
        assert _art_files(tmp_path) == []

    async def test_art_cut_off_mid_download_leaves_nothing_behind(self, tmp_path):
        class Dropped(httpx.AsyncByteStream):
            async def __aiter__(self):
                yield b"half of"
                raise httpx.ReadError("connection reset")

        async def handler(request):
            return httpx.Response(200, stream=Dropped(), headers=JPEG)

        resp = await _get(_app_answering(handler, tmp_path), "/proxy/gamesync/covers/a.jpg")
        assert resp.status_code == 502
        assert _art_files(tmp_path) == []

    async def test_failing_to_write_still_serves_the_image(self, vm, tmp_path, monkeypatch):
        vm.files["/covers/a.jpg"] = b"art"

        def no_space(*args):
            raise OSError("no space left on device")

        monkeypatch.setattr(os, "replace", no_space)
        resp = await _get(_app(vm, tmp_path), "/proxy/gamesync/covers/a.jpg")
        assert resp.content == b"art"
        assert _art_files(tmp_path) == []

    async def test_a_damaged_cache_file_counts_as_a_miss(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        cache = ArtCache(tmp_path, "http://vm:9766", {}, vm.client)
        await cache.get("covers/a.jpg")
        cache._file_for("covers/a.jpg").write_bytes(b"no header")
        assert (await cache.get("covers/a.jpg")).content == b"art"

    def test_a_path_cannot_escape_the_cache_directory(self, vm, tmp_path):
        cache = ArtCache(tmp_path, "http://vm:9766", {}, vm.client)
        for path in ("/etc/passwd", "../../secret.jpg", "a/b/../../../c"):
            assert cache._file_for(path).parent == tmp_path

    async def test_other_providers_are_not_cached(self, vm, tmp_path):
        vm.files["/Items/1"] = b"poster"
        app = _app(vm, tmp_path)
        await _get(app, "/proxy/jellyfin/Items/1")
        vm.online = False
        assert (await _get(app, "/proxy/jellyfin/Items/1")).status_code == 502
        assert _art_files(tmp_path) == []

    async def test_other_providers_keep_their_longer_timeout(self, vm, tmp_path):
        vm.files["/Items/1"] = b"poster"
        client = vm.client()
        client.timeout = httpx.Timeout(30)
        config = AppConfig(providers={"jellyfin": {"url": "http://jellyfin:8096"}})
        app = create_app(config=config, proxy_client=client, art_cache_dir=tmp_path)
        await _get(app, "/proxy/jellyfin/Items/1")
        assert vm.requests[0].extensions["timeout"]["connect"] == 30


class TestDeadVm:
    async def test_the_connection_timeout_is_short(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        await _get(_app(vm, tmp_path), "/proxy/gamesync/covers/a.jpg")
        assert vm.requests[0].extensions["timeout"]["connect"] <= 2

    async def test_an_unreachable_vm_is_a_502_and_is_left_alone_for_a_while(self, vm, tmp_path):
        vm.online = False
        app = _app(vm, tmp_path)
        assert (await _get(app, "/proxy/gamesync/covers/a.jpg")).status_code == 502
        assert (await _get(app, "/proxy/gamesync/covers/b.jpg")).status_code == 502
        assert vm.paths == ["/covers/a.jpg"]

    async def test_it_is_tried_again_once_the_pause_is_over(self, vm, tmp_path):
        vm.online = False
        vm.files["/covers/a.jpg"] = b"art"
        cache = ArtCache(tmp_path, "http://vm:9766", {}, vm.client, backoff=0.01)
        assert (await cache.get("covers/a.jpg")).status == 502
        vm.online = True
        await asyncio.sleep(0.02)
        assert (await cache.get("covers/a.jpg")).content == b"art"

    async def test_a_404_does_not_count_as_the_vm_being_down(self, vm, tmp_path):
        vm.files["/covers/b.jpg"] = b"art"
        app = _app(vm, tmp_path)
        assert (await _get(app, "/proxy/gamesync/covers/a.jpg")).status_code == 404
        assert (await _get(app, "/proxy/gamesync/covers/b.jpg")).status_code == 200


def _cache(vm, tmp_path):
    return ArtCache(tmp_path, "http://vm:9766", {}, vm.client)


async def _mirrored(cache, paths):
    cache.mirror(paths)
    await cache._mirror_task


def _make_stale(cache, path):
    old = time.time() - REFRESH_AFTER - 1
    os.utime(cache._file_for(path), (old, old))
    cache._attempted.clear()


class TestMirror:
    async def test_it_does_not_block_the_caller(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        vm.gate = asyncio.Event()
        cache = _cache(vm, tmp_path)
        cache.mirror(["covers/a.jpg"])  # Returns with the VM stuck.
        assert _art_files(tmp_path) == []
        vm.gate.set()
        await cache._mirror_task
        assert len(_art_files(tmp_path)) == 1

    async def test_order_is_kept_and_concurrency_limited(self, vm, tmp_path):
        paths = [f"covers/{i}.jpg" for i in range(40)]
        for p in paths:
            vm.files[f"/{p}"] = b"art"
        await _mirrored(_cache(vm, tmp_path), paths)
        assert vm.paths == [f"/{p}" for p in paths]
        assert 1 < vm.peak <= 4
        assert len(_art_files(tmp_path)) == 40

    async def test_only_one_pass_runs_at_a_time(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        vm.gate = asyncio.Event()
        cache = _cache(vm, tmp_path)
        cache.mirror(["covers/a.jpg"])
        first = cache._mirror_task
        await asyncio.sleep(0)
        cache.mirror(["covers/a.jpg"])
        assert cache._mirror_task is first
        vm.gate.set()
        await first
        assert vm.paths == ["/covers/a.jpg"]

    async def test_a_pass_gives_up_when_the_vm_goes_away(self, vm, tmp_path):
        vm.online = False
        await _mirrored(_cache(vm, tmp_path), [f"covers/{i}.jpg" for i in range(380)])
        assert len(vm.requests) <= 4

    async def test_a_successful_poll_ends_the_pause(self, vm, tmp_path):
        vm.online = False
        cache = _cache(vm, tmp_path)
        await cache.get("covers/a.jpg")
        vm.online = True
        vm.files["/covers/a.jpg"] = b"art"
        await _mirrored(cache, ["covers/a.jpg"])
        assert len(_art_files(tmp_path)) == 1

    async def test_fresh_art_is_not_fetched_again(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"art"
        cache = _cache(vm, tmp_path)
        await _mirrored(cache, ["covers/a.jpg"])
        vm.requests.clear()
        await _mirrored(cache, ["covers/a.jpg"])
        assert vm.requests == []

    async def test_art_the_vm_lacks_is_not_asked_for_on_every_poll(self, vm, tmp_path):
        cache = _cache(vm, tmp_path)
        await _mirrored(cache, ["covers/a.jpg"])
        await _mirrored(cache, ["covers/a.jpg"])
        assert vm.paths == ["/covers/a.jpg"]

    async def test_art_missed_because_the_vm_was_down_is_retried_next_poll(self, vm, tmp_path):
        vm.online = False
        cache = _cache(vm, tmp_path)
        await _mirrored(cache, ["covers/a.jpg"])
        vm.online = True
        vm.files["/covers/a.jpg"] = b"art"
        await _mirrored(cache, ["covers/a.jpg"])
        assert len(_art_files(tmp_path)) == 1


class TestRefresh:
    async def _stale(self, vm, tmp_path):
        vm.files["/covers/a.jpg"] = b"old"
        cache = _cache(vm, tmp_path)
        await _mirrored(cache, ["covers/a.jpg"])
        _make_stale(cache, "covers/a.jpg")
        vm.requests.clear()
        return cache

    async def test_changed_art_replaces_the_copy_on_a_later_pass(self, vm, tmp_path):
        cache = await self._stale(vm, tmp_path)
        vm.files["/covers/a.jpg"] = b"new"
        await _mirrored(cache, ["covers/a.jpg"])
        assert (await cache.get("covers/a.jpg")).content == b"new"

    async def test_it_asks_whether_the_art_changed_rather_than_downloading_it(self, vm, tmp_path):
        cache = await self._stale(vm, tmp_path)
        await _mirrored(cache, ["covers/a.jpg"])
        assert "if-modified-since" in vm.requests[0].headers

    async def test_unchanged_art_is_kept_and_not_asked_about_again(self, tmp_path):
        answers = iter([
            httpx.Response(200, content=b"art", headers=JPEG),
            httpx.Response(304),
        ])
        seen = []

        async def handler(request):
            seen.append(request)
            return next(answers)

        client = httpx.AsyncClient(transport=httpx.MockTransport(handler))
        cache = ArtCache(tmp_path, "http://vm:9766", {}, lambda: client)
        await _mirrored(cache, ["covers/a.jpg"])
        _make_stale(cache, "covers/a.jpg")
        await _mirrored(cache, ["covers/a.jpg"])
        assert (await cache.get("covers/a.jpg")).content == b"art"

        cache._attempted.clear()
        await _mirrored(cache, ["covers/a.jpg"])
        assert len(seen) == 2

    async def test_art_removed_upstream_is_dropped(self, vm, tmp_path):
        cache = await self._stale(vm, tmp_path)
        del vm.files["/covers/a.jpg"]
        await _mirrored(cache, ["covers/a.jpg"])
        assert _art_files(tmp_path) == []

    async def test_a_dead_vm_keeps_the_stale_copy(self, vm, tmp_path):
        cache = await self._stale(vm, tmp_path)
        vm.online = False
        await _mirrored(cache, ["covers/a.jpg"])
        assert (await cache.get("covers/a.jpg")).content == b"old"

    async def test_stale_art_is_never_refreshed_by_a_request(self, vm, tmp_path):
        cache = await self._stale(vm, tmp_path)
        await cache.get("covers/a.jpg")
        assert vm.requests == []


LIBRARY = {
    "vm_hostname": "gaming",
    "games": [
        {"id": "a", "name": "Not installed", "state": "not_installed",
         "cover_url": "/covers/a.jpg", "backdrop_url": "/backdrops/a.jpg"},
        {"id": "b", "name": "Installed", "state": "installed", "sunshine_app_name": "B",
         "cover_url": "/covers/b.jpg", "backdrop_url": "/backdrops/b.jpg", "logo_url": "/logos/b.png"},
        {"id": "c", "name": "Installing", "state": "not_installed",
         "install": {"state": "downloading"}, "cover_url": "/covers/c.jpg"},
        {"id": "d", "name": "Elsewhere", "state": "not_installed",
         "cover_url": "https://cdn.example/d.jpg", "logo_url": None},
    ],
}


class RecordingArt:
    def __init__(self):
        self.mirrored: list[list[str]] = []

    def mirror(self, paths):
        self.mirrored.append(list(paths))


class TestProviderMirrors:
    async def _provider(self, tmp_path, get):
        provider = GameSyncProvider()
        await provider.setup({"url": "http://vm:9766"})
        provider.use_snapshot(tmp_path / "gamesync.json")
        art = RecordingArt()
        provider.use_art_cache(art)
        provider._get = get
        return provider, art

    async def test_a_successful_poll_mirrors_the_homescreen_games_first(self, tmp_path):
        async def get():
            return LIBRARY

        provider, art = await self._provider(tmp_path, get)
        await provider.poll()
        assert art.mirrored == [[
            "covers/b.jpg", "backdrops/b.jpg", "logos/b.png",
            "covers/c.jpg",
            "covers/a.jpg", "backdrops/a.jpg",
        ]]

    async def test_a_poll_answered_from_the_snapshot_does_not(self, tmp_path):
        answers = [LIBRARY]

        async def get():
            if answers:
                return answers.pop()
            raise httpx.ConnectError("off")

        provider, art = await self._provider(tmp_path, get)
        await provider.poll()
        art.mirrored.clear()
        await provider.poll()
        assert art.mirrored == []

    async def test_a_provider_with_no_cache_still_polls(self):
        provider = GameSyncProvider()
        await provider.setup({"url": "http://vm:9766"})

        async def get():
            return LIBRARY

        provider._get = get
        assert await provider.poll()


class TestLifespan:
    def _registry(self, monkeypatch, tmp_path):
        # The snapshot path comes from the home directory; keep it out of the real one.
        monkeypatch.setenv("HOME", str(tmp_path / "home"))

        async def get(self, path="/games"):
            return LIBRARY

        async def list_jobs(self):
            return []

        monkeypatch.setattr(GameSyncProvider, "_get", get)
        monkeypatch.setattr(GameSyncProvider, "list_jobs", list_jobs)
        registry = ProviderRegistry()
        registry.register(GameSyncProvider())
        return registry

    async def test_polling_fills_the_cache_in_the_background(self, vm, tmp_path, monkeypatch):
        vm.files["/covers/b.jpg"] = b"art"
        art_dir = tmp_path / "art"
        app = _app(vm, art_dir, registry=self._registry(monkeypatch, tmp_path))
        async with app.router.lifespan_context(app):
            # The first poll hands the cache every cover; wait for the pass that
            # mirrors them to finish rather than for the first file to appear,
            # which can be a different cover than the one asserted on below.
            cache = app.state.art_cache
            while cache._mirror_task is None:
                await asyncio.sleep(0)
            await cache._mirror_task
            vm.online = False
            resp = await _get(app, "/proxy/gamesync/covers/b.jpg")
        assert resp.content == b"art"

    async def test_shutdown_stops_a_pass_in_flight(self, vm, tmp_path, monkeypatch):
        vm.files["/covers/b.jpg"] = b"art"
        vm.gate = asyncio.Event()  # Never set: the pass hangs until cancelled.
        app = _app(vm, tmp_path / "art", registry=self._registry(monkeypatch, tmp_path))
        async with app.router.lifespan_context(app):
            for _ in range(200):
                if vm.requests:
                    break
                await asyncio.sleep(0.01)
            assert vm.requests
        assert vm.in_flight == 0

    def test_the_default_location_is_the_cache_under_home(self, tmp_path, monkeypatch):
        # Under the NixOS module, home is the state directory: the one place
        # ProtectSystem=strict and ProtectHome leave writable.
        monkeypatch.setenv("HOME", str(tmp_path))
        app = create_app(config=AppConfig(providers=GAMESYNC_ONLY))
        assert app.state.art_cache.directory == tmp_path / ".cache" / "home-player" / "gamesync-art"
