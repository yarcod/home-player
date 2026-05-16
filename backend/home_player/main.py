from __future__ import annotations

import asyncio
import logging
from contextlib import asynccontextmanager
from pathlib import Path
from typing import TYPE_CHECKING

import httpx
from fastapi import FastAPI, HTTPException, WebSocket, WebSocketDisconnect
from fastapi.responses import Response

from home_player.cache import RowCache
from home_player.config import AppConfig, load_config

if TYPE_CHECKING:
    from home_player.providers import ProviderRegistry

logger = logging.getLogger(__name__)

DEFAULT_CONFIG_PATH = Path.home() / ".config" / "home-player" / "config.yaml"


class ConnectionManager:
    def __init__(self):
        self._connections: list[WebSocket] = []

    async def connect(self, ws: WebSocket) -> None:
        await ws.accept()
        self._connections.append(ws)

    def disconnect(self, ws: WebSocket) -> None:
        try:
            self._connections.remove(ws)
        except ValueError:
            pass  # Already removed by broadcast error handling

    async def broadcast(self, data: dict) -> None:
        for ws in list(self._connections):
            try:
                await ws.send_json(data)
            except Exception:
                try:
                    self._connections.remove(ws)
                except ValueError:
                    pass


async def poll_provider(provider, cache: RowCache, on_update=None) -> None:
    """Poll a single provider in a loop, updating cache and notifying on change."""
    while True:
        try:
            rows = await provider.poll()
            cache.update(provider.id, rows)
            if on_update:
                await on_update()
        except asyncio.CancelledError:
            raise
        except Exception:
            logger.exception("Poll failed for provider %s", provider.id)
        await asyncio.sleep(provider.poll_interval)


def create_app(
    *,
    cache: RowCache | None = None,
    config: AppConfig | None = None,
    registry: ProviderRegistry | None = None,
) -> FastAPI:
    _cache = cache or RowCache()
    _config = config or AppConfig()
    _ws_manager = ConnectionManager()
    _poll_tasks: list[asyncio.Task] = []

    # Shared httpx client for proxy requests (connection pooling)
    _proxy_client: httpx.AsyncClient | None = None

    @asynccontextmanager
    async def lifespan(app: FastAPI):
        nonlocal _proxy_client
        _proxy_client = httpx.AsyncClient(timeout=10, follow_redirects=True)

        # Start provider poll loops
        if registry is not None:
            await registry.setup_all(_config.providers)
            for provider in registry.all():
                async def make_notify(prov=provider):
                    async def notify():
                        rows = _cache.get_all(
                            order=_config.rows.order, hide_empty=True
                        )
                        await _ws_manager.broadcast(
                            {"type": "rows_updated", "rows": [r.model_dump() for r in rows]}
                        )
                    return notify
                callback = await make_notify(provider)
                task = asyncio.create_task(poll_provider(provider, _cache, callback))
                _poll_tasks.append(task)

        yield

        # Shutdown: cancel poll loops, teardown providers, close proxy client
        for task in _poll_tasks:
            task.cancel()
        await asyncio.gather(*_poll_tasks, return_exceptions=True)
        if registry is not None:
            await registry.teardown_all()
        await _proxy_client.aclose()

    app = FastAPI(title="Home Player Backend", lifespan=lifespan)
    app.state.cache = _cache
    app.state.config = _config
    app.state.ws_manager = _ws_manager
    app.state.registry = registry

    @app.get("/health")
    async def health():
        return {"status": "ok"}

    @app.get("/rows")
    async def get_rows():
        rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
        return [row.model_dump() for row in rows]

    @app.get("/rows/{row_id}")
    async def get_row(row_id: str):
        row = _cache.get(row_id)
        if row is None:
            raise HTTPException(status_code=404, detail="Row not found")
        return row.model_dump()

    @app.websocket("/ws")
    async def websocket_endpoint(ws: WebSocket):
        await _ws_manager.connect(ws)
        try:
            while True:
                await ws.receive_text()
        except WebSocketDisconnect:
            _ws_manager.disconnect(ws)

    @app.get("/proxy/{provider_id}/{path:path}")
    async def proxy_image(provider_id: str, path: str):
        # SSRF protection: reject path traversal
        if ".." in path.split("/"):
            raise HTTPException(status_code=400, detail="Invalid path")

        provider_config = _config.providers.get(provider_id, {})
        base_url = provider_config.get("url")
        if not base_url:
            raise HTTPException(status_code=404, detail=f"No URL for provider {provider_id}")

        target = f"{base_url}/{path}"
        headers = {}
        api_token = provider_config.get("api_token")
        if api_token:
            headers["X-Emby-Token"] = api_token  # Jellyfin
            headers["X-Api-Key"] = api_token      # Sonarr/Radarr

        upstream = await _proxy_client.get(target, headers=headers)

        if upstream.status_code != 200:
            return Response(status_code=upstream.status_code)

        return Response(
            content=upstream.content,
            media_type=upstream.headers.get("content-type", "image/jpeg"),
            headers={"Cache-Control": "public, max-age=86400"},
        )

    return app


def build_app(config_path: Path = DEFAULT_CONFIG_PATH) -> FastAPI:
    """Build a fully-wired app with all providers registered."""
    from home_player.providers import ProviderRegistry
    from home_player.providers.desktop import DesktopProvider
    from home_player.providers.favorites import FavoritesProvider
    from home_player.providers.gamesync import GameSyncProvider
    from home_player.providers.jellyfin import JellyfinProvider
    from home_player.providers.radarr import RadarrProvider
    from home_player.providers.sonarr import SonarrProvider
    from home_player.providers.waydroid import WaydroidProvider

    config = load_config(config_path)
    cache = RowCache()
    registry = ProviderRegistry()

    # Register providers that have config or are always-on
    always_on = {"desktop"}
    for ProviderClass in [
        JellyfinProvider, SonarrProvider, RadarrProvider,
        DesktopProvider, WaydroidProvider, GameSyncProvider,
    ]:
        if ProviderClass.id in config.providers or ProviderClass.id in always_on:
            registry.register(ProviderClass())

    # Favorites needs the cache reference injected during setup
    fav_config = config.providers.get("favorites", {})
    if fav_config.get("items"):
        fav_provider = FavoritesProvider()
        registry.register(fav_provider)
        # Inject cache into favorites config so setup() can access it
        config.providers.setdefault("favorites", {})["_cache"] = cache

    return create_app(cache=cache, config=config, registry=registry)


def cli():
    import uvicorn
    app = build_app()
    uvicorn.run(app, host=app.state.config.backend.host, port=app.state.config.backend.port)
