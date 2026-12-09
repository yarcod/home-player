from __future__ import annotations

import argparse
import asyncio
from dataclasses import asdict
import hashlib
import json
import logging
import re
import socket
import time
from collections.abc import Callable
from contextlib import asynccontextmanager
from datetime import datetime, timedelta
from pathlib import Path
from typing import TYPE_CHECKING, Literal
from urllib.parse import urlencode

import httpx
from fastapi import FastAPI, Header, HTTPException, Query, Request, WebSocket, WebSocketDisconnect
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse, Response, StreamingResponse
from pydantic import BaseModel, Field

from home_player.activity import PlaybackActivity
from home_player.arrivals import ArrivalStore
from home_player.art_cache import MAX_PROXY_SIZE, ArtCache
from home_player.cache import RowCache
from home_player.capabilities import parse_client_capabilities
from home_player.cec import CecError, CecTv
from home_player.voice import Recorder, VoiceUnavailable, find_capture_device, transcribe
from home_player.config import AppConfig, load_config
from home_player.downloads import DownloadWatcher, WakeWatcher
from home_player.arr_events import ArrEvents
from home_player.gpu_manager import GpuManagerClient
from home_player.gpu_profiles import GpuProfileStore
from home_player.home_assistant import (
    HomeAssistantClient,
    HomeAssistantError,
    ReceiverVolume,
    UnknownEntity,
    VolumeAboveLimit,
    VolumeTooFast,
)
from home_player.evening_lights import EveningLights, Kind
from home_player.home_control import (
    Device,
    DeviceKind,
    HomeControl,
    HomeControlError,
    UnknownDevice,
)
from home_player.icons import MEDIA_TYPES, find_icon
from home_player.identity import read_caller_identity
from home_player.game_state import GameStateRelay
from home_player.installs import InstallRelay
from home_player.launch import LaunchManager
from home_player.letters import letter_starts, sort_key
from home_player.models import ActionType, Item, ItemType
from home_player.providers.waydroid import DEFAULT_ICON_DIR as DEFAULT_WAYDROID_ICON_DIR
from home_player.providers.waydroid import icon_path
from home_player.providers.jellyseerr import wish_item
from home_player.search import certification_allows, fold, match_tier, rank_local, wish_score
from home_player.settings_store import SettingsStore
from home_player.resolve import resolve_item, resolve_rows
from home_player.sunshine import (
    PinRejected,
    SunshineHost,
    SunshinePairer,
    generate_pin,
    needs_pairing,
)
from home_player.upcoming import compose_upcoming, identity, requested_only

if TYPE_CHECKING:
    from home_player.providers import ProviderRegistry

logger = logging.getLogger(__name__)

DEFAULT_CONFIG_PATH = Path.home() / ".config" / "home-player" / "config.yaml"

# Holds strong references to fire-and-forget tasks; without this the event loop
# is free to garbage-collect them mid-flight.
_background_tasks: set[asyncio.Task] = set()
# Shortest gap between honoured /refresh calls. A device waking, a tab
# regaining focus and a first keypress can all land at once; upstreams
# should see one poll, not three.
REFRESH_FLOOR_SECONDS = 30.0

# A Jellyfin item id, as Jellyfin writes it: 32 hex digits, or the same as a
# UUID. Only such an id may be put into a Jellyfin URL path.
_JELLYFIN_ID = re.compile(
    r"[0-9a-fA-F]{32}|[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"
)


def is_jellyfin_id(item_id: str) -> bool:
    return _JELLYFIN_ID.fullmatch(item_id) is not None


class SettingsBody(BaseModel):
    language: str = Field(pattern=r"^[a-z]{2,3}(-[A-Z]{2})?$")


class GpuProfileBody(BaseModel):
    profile: Literal["Q-8C", "Q-12C", "Q-24C"]


class WishBody(BaseModel):
    media_type: Literal["movie", "tv"]
    tmdb_id: int


class CelebratedBody(BaseModel):
    id: str


class LaunchBody(BaseModel):
    profile: Literal["Q-8C", "Q-12C", "Q-24C"] | None = None
    # End whatever is running first, once the user has said to.
    replace: bool = False


class LevelBody(BaseModel):
    pct: int = Field(ge=0, le=100)


class UnlockBody(BaseModel):
    confirmed: Literal[True]


class VolumeBody(BaseModel):
    step: Literal["up", "down", "mute"]


class PlaybackReport(BaseModel):
    event: Literal["started", "progress", "stopped"]
    position_ticks: int = 0
    play_session_id: str
    media_source_id: str
    play_method: str = "direct"
    is_paused: bool = False
    runtime_ticks: int = 0
    # Only the TV's own player dims the room; a phone watching does not.
    from_tv: bool = False


class StreamBody(BaseModel):
    from_tv: bool = False


class EveningBody(BaseModel):
    following: bool


def _dump_for_client(items: list[Item], caps: set[str]) -> list[dict]:
    """Items as a client receives them: one resolved action, no candidates."""
    resolved = (resolve_item(i, caps) for i in items)
    return [i.model_dump(exclude={"actions"}) for i in resolved if i is not None]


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


def _upstream_detail(response: httpx.Response) -> str:
    """Prefer game-sync's own explanation over a generic one.

    Its failures are the ones worth showing — "Steam login expired, reseed the
    token" is actionable in a way that "409 Conflict" is not.
    """
    try:
        body = response.json()
    except ValueError:
        return response.text or "install request failed"
    return body.get("detail") or "install request failed"


async def refresh_watched(provider, app, interval: float = 900.0) -> None:
    """Keep `app.state.watched_ids` current, off the request path.

    /rows must never wait on Jellyfin to decide what has already been
    watched, so this runs on its own loop and the endpoint reads whatever
    was last seen.
    """
    while True:
        try:
            app.state.watched_ids = await provider.watched_ids()
        except asyncio.CancelledError:
            raise
        except Exception:
            logger.exception("watched refresh failed")
        await asyncio.sleep(interval)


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


def with_downloads(rows: list, snapshot: dict[str, dict]) -> list:
    """Stamp each incoming title with its download progress.

    The WebSocket keeps it live; this is so a page that has just loaded shows
    the bar at once instead of after the next change.
    """
    if not snapshot:
        return rows
    out = []
    for row in rows:
        items = []
        for item in row.items:
            progress = snapshot.get(identity(item) or "") if item.type == ItemType.UPCOMING else None
            if progress is not None:
                item = item.model_copy(update={"metadata": {**item.metadata, "download": progress}})
            items.append(item)
        out.append(row.model_copy(update={"items": items}))
    return out


_STALE_SECONDS = 3 * 24 * 3600


def _notice(code: str, message: str) -> dict[str, str]:
    """A notice: a stable code the UI translates, and English text as the fallback."""
    return {"code": code, "message": message}


def _update_notice(path: Path) -> dict[str, str] | None:
    """Read the updater's state file. Anything unreadable means no notice."""
    try:
        state = json.loads(path.read_text())
    except (OSError, ValueError):
        return None
    if not isinstance(state, dict):
        return None
    # Still on the revision it rejected, and waiting for a person.
    if state.get("reason") == "rollback-failed":
        return _notice("rollback-failed", "Update failed and could not be rolled back")
    if state.get("reason") == "bad" or state.get("rolled_back_at"):
        return _notice("rolled-back", "Latest update was rolled back")
    for key, code, message in (
        ("build_age_seconds", "no-new-builds", "No new updates for 3 nights"),
        ("age_seconds", "waiting", "Update waiting for 3 nights"),
    ):
        age = state.get(key)
        if isinstance(age, (int, float)) and age >= _STALE_SECONDS:
            return _notice(code, message)
    return None


def _upstream_auth(provider_config: dict) -> dict[str, str]:
    api_token = provider_config.get("api_token")
    if not api_token:
        return {}
    return {
        # Jellyfin. 12.x answers 401 to the older X-Emby-Token.
        "Authorization": f'MediaBrowser Token="{api_token}"',
        "X-Api-Key": api_token,  # Sonarr/Radarr
    }


# The only query a proxied image request may carry upstream: Jellyfin's image
# sizing, as plain numbers. Anything else (a credential above all) is dropped.
IMAGE_SIZING_PARAMS = ("maxWidth", "maxHeight", "fillWidth", "fillHeight", "width", "height", "quality")


def _image_sizing(params) -> str:
    return urlencode([(k, params[k]) for k in IMAGE_SIZING_PARAMS if params.get(k, "").isdigit()])


# The name Sunshine lists this box under once paired; how a launch tells
# whether it still has to pair.
PAIR_DEVICE_NAME = f"home-player-{socket.gethostname()}"

# The store app on the gaming PC (game-sync's `store_apps`) a game's source
# goes back to when it quits. Retro systems and ports both live in ES-DE.
_GAME_LIBRARIES = {"steam": "steam", "epic": "epic", "retroarch": "retro", "port": "retro"}
# What a library is called on the TV, shorter than its Sunshine app name.
_LIBRARY_NAMES = {"steam": "Steam", "epic": "Heroic", "retro": "ES-DE"}


def _submit_pin_later(sunshine, pin: str, device_name: str) -> None:
    """Feed `pin` to Sunshine in the background while Moonlight opens its pair
    request; submission retries, so either side may get there first."""
    pairer = SunshinePairer(sunshine)

    async def _submit():
        try:
            await pairer.submit_pin(pin, device_name)
        except PinRejected as exc:
            logger.error("Sunshine pairing failed: %s", exc)
        except Exception:
            logger.exception("Sunshine pairing raised unexpectedly")

    _spawn(_submit())


def _spawn(coro) -> None:
    """Run `coro` unawaited, keeping it alive and logging how it fails."""
    task = asyncio.create_task(coro)
    _background_tasks.add(task)

    def _done(t: asyncio.Task) -> None:
        _background_tasks.discard(t)
        if not t.cancelled() and t.exception() is not None:
            logger.error("background task failed", exc_info=t.exception())

    task.add_done_callback(_done)


def create_app(
    *,
    cache: RowCache | None = None,
    config: AppConfig | None = None,
    registry: ProviderRegistry | None = None,
    proxy_client: httpx.AsyncClient | None = None,
    icon_dirs: list[Path] | None = None,
    gpu_profile_store: GpuProfileStore | None = None,
    settings_store: SettingsStore | None = None,
    arrival_store: ArrivalStore | None = None,
    gpu_client: GpuManagerClient | None = None,
    launch_manager: LaunchManager | None = None,
    sunshine_host: SunshineHost | None = None,
    art_cache_dir: Path | None = None,
    home_assistant: HomeAssistantClient | None = None,
    home_control: HomeControl | None = None,
    cec_tv: CecTv | None = None,
    game_states: GameStateRelay | None = None,
    evening_clock: Callable[[], datetime] | None = None,
    voice_recorder: Recorder | None = None,
    voice_client: httpx.AsyncClient | None = None,
    voice_cards: Callable[[], str] | None = None,
) -> FastAPI:
    _cache = cache or RowCache()
    _config = config or AppConfig()
    _gpu_profiles = gpu_profile_store or GpuProfileStore(
        Path.home() / ".config" / "home-player" / "gpu-profiles.json"
    )
    _settings = settings_store or SettingsStore(
        Path.home() / ".config" / "home-player" / "settings.json"
    )
    _arrivals = arrival_store or ArrivalStore(
        Path.home() / ".config" / "home-player" / "arrivals.json"
    )
    _ws_manager = ConnectionManager()
    _sunshine_host = sunshine_host or SunshineHost(_config.sunshine)
    # What this backend last streamed, to tell a resume from a conflict and to
    # name it in the prompt. Empty after a restart, which only loses the name.
    # `live` is whether this box is streaming it now: set when the box says
    # Moonlight's stream started (not by a launch, which a game page starts
    # just to wake the PC), cleared when it says Moonlight ended or stopped, or
    # Sunshine is seen free. The rest is kept after that, so launching the same
    # game again still resumes it.
    _stream: dict[str, str | bool | None] = {
        "item_id": None, "title": None, "app": None, "vm_host": None, "live": False,
    }
    _playback = PlaybackActivity()
    _poll_tasks: list[asyncio.Task] = []
    # Made on first use rather than here, so an app built without running its
    # lifespan (as some tests do) still has one, and shutdown closes only what
    # this app made.
    _home_assistant: dict[str, HomeAssistantClient | None] = {"client": home_assistant}
    # Built on the first volume press; it remembers the level the UI was last
    # shown, so the next press can move the bar before HA reports back.
    _receiver_volume: dict[str, ReceiverVolume | None] = {"rv": None}
    async def _pin_if_unpaired(vm_host: str) -> str | None:
        """A PIN for this box to pair with, already on its way to Sunshine, or
        None when it is paired (or Sunshine can't be reached with credentials)."""
        sunshine = _config.sunshine
        if sunshine is None or not sunshine.is_usable():
            return None
        if not await needs_pairing(_sunshine_host, PAIR_DEVICE_NAME):
            return None
        await SunshinePairer(sunshine).cancel_stale()
        pin = generate_pin()
        _submit_pin_later(sunshine, pin, PAIR_DEVICE_NAME)
        logger.info("pairing %s with Sunshine before the stream", PAIR_DEVICE_NAME)
        return pin

    gm_cfg = _config.gpu_manager
    _launch_manager = launch_manager or LaunchManager(
        gpu_client,
        _ws_manager.broadcast,
        vm_map=gm_cfg.vm_map if gm_cfg else {},
        default_profile=gm_cfg.default_profile if gm_cfg else "Q-8C",
        pairing=_pin_if_unpaired,
    )

    # What the streamed game is doing on the PC (starting, on screen, ended),
    # so the TV can hold its transition until the game itself shows.
    _game_states = game_states or GameStateRelay(
        lambda: registry.get("gamesync") if registry else None,
        _ws_manager.broadcast,
        is_live=lambda: bool(_stream["live"]),
    )

    # Shared httpx client for proxy requests (connection pooling)
    _proxy_client: httpx.AsyncClient | None = proxy_client

    # game-sync's art lives on a VM that is usually off, so unlike every other
    # provider's it needs a copy here to be there at all.
    _gamesync_config = _config.providers.get("gamesync", {})
    _art_cache = ArtCache(
        art_cache_dir or Path.home() / ".cache" / "home-player" / "gamesync-art",
        _gamesync_config["url"],
        _upstream_auth(_gamesync_config),
        lambda: _proxy_client,
    ) if _gamesync_config.get("url") else None

    # Mutable container to avoid nonlocal scoping issues across closures.
    _last_broadcast_hash = {"value": ""}

    async def broadcast_rows() -> None:
        # Hash the unresolved cache snapshot only to suppress no-op broadcasts.
        rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
        snapshot = json.dumps([r.model_dump() for r in rows], sort_keys=True)
        h = hashlib.md5(snapshot.encode(), usedforsecurity=False).hexdigest()
        if h == _last_broadcast_hash["value"]:
            return
        _last_broadcast_hash["value"] = h
        # Lightweight refetch signal: clients re-fetch GET /rows with their own
        # X-Client-Capabilities header so resolution is always per-client-correct.
        await _ws_manager.broadcast({"type": "rows_updated"})

    async def repoll(provider_ids: set[str] | None = None) -> None:
        """Poll these providers (all, if None) now, then tell clients.

        One dead upstream must not stop the others refreshing.
        """
        if registry is None:
            return
        for provider in registry.all():
            if provider_ids is not None and provider.id not in provider_ids:
                continue
            try:
                _cache.update(provider.id, await provider.poll())
            except Exception:
                logger.exception("refresh failed for provider %s", provider.id)
        await broadcast_rows()

    # Seerr follows the same downloads, and Jellyfin is where a finished one
    # lands: a title joining or leaving a queue makes all three stale.
    _FOLLOWS_DOWNLOADS = {"jellyfin", "jellyseerr"}

    async def downloads_changed(source_ids: set[str]) -> None:
        await repoll(source_ids | _FOLLOWS_DOWNLOADS)
        catch_up_jellyfin()

    # Jellyfin hears of an import from Radarr/Sonarr and then scans, so the
    # file can take a little while to show up there. Look again a couple of
    # times rather than trusting the first answer. One catch-up at a time: a
    # newer change restarts it.
    _JELLYFIN_CATCH_UP = (10.0, 30.0)
    _catch_up: dict[str, asyncio.Task | None] = {"task": None}

    async def _catch_up_jellyfin() -> None:
        waited = 0.0
        for at in _JELLYFIN_CATCH_UP:
            await asyncio.sleep(at - waited)
            waited = at
            jellyfin = registry.get("jellyfin") if registry else None
            if jellyfin is not None and hasattr(jellyfin, "watched_ids"):
                try:
                    app.state.watched_ids = await jellyfin.watched_ids()
                except Exception:
                    logger.exception("watched refresh after an import failed")
            await repoll({"jellyfin"})

    def catch_up_jellyfin() -> None:
        task = _catch_up["task"]
        if task is not None and not task.done():
            task.cancel()
        _catch_up["task"] = asyncio.create_task(_catch_up_jellyfin())

    def library_changed_by(source_id: str):
        async def changed() -> None:
            await repoll({source_id} | _FOLLOWS_DOWNLOADS)
            await _downloads.tick()
            catch_up_jellyfin()
        return changed

    # Sources are filled in at startup, once providers are set up.
    _downloads = DownloadWatcher([], _ws_manager.broadcast, on_change=downloads_changed)

    async def after_wake() -> None:
        await repoll()
        await _downloads.tick()


    @asynccontextmanager
    async def lifespan(app: FastAPI):
        nonlocal _proxy_client
        if _proxy_client is None:
            _proxy_client = httpx.AsyncClient(
                timeout=30,
                follow_redirects=True,
                limits=httpx.Limits(max_connections=200, max_keepalive_connections=50),
            )

        # Start provider poll loops
        if registry is not None:
            await registry.setup_all(_config.providers)
            gamesync = registry.get("gamesync")
            if gamesync is not None and hasattr(gamesync, "use_snapshot"):
                gamesync.use_snapshot(Path.home() / ".config" / "home-player" / "gamesync.json")
                if _art_cache is not None:
                    gamesync.use_art_cache(_art_cache)
            for provider in registry.all():
                task = asyncio.create_task(
                    poll_provider(provider, _cache, broadcast_rows)
                )
                _poll_tasks.append(task)

            # Progress while titles come down, and a re-poll the moment one
            # is grabbed or lands, rather than waiting out a 15-minute poll.
            _downloads.sources = [p for p in registry.all() if hasattr(p, "queue_progress")]
            if _downloads.sources:
                _poll_tasks.append(asyncio.create_task(_downloads.run()))
            # The poll loops sleep on a clock that stops while the box is
            # suspended; without this, waking shows the rows of last night.
            _poll_tasks.append(asyncio.create_task(WakeWatcher(after_wake).run()))

            # Radarr and Sonarr push their own changes: a grab or an import
            # reaches the TV in seconds instead of on the next poll.
            for source in _downloads.sources:
                source_config = _config.providers.get(source.id) or {}
                if source_config.get("url") and source_config.get("api_token"):
                    _poll_tasks.append(asyncio.create_task(ArrEvents(
                        source.id, source_config["url"], source_config["api_token"],
                        on_queue=_downloads.tick,
                        on_library=library_changed_by(source.id),
                    ).run()))

            jellyfin = registry.get("jellyfin")
            if jellyfin is not None and hasattr(jellyfin, "watched_ids"):
                _poll_tasks.append(asyncio.create_task(refresh_watched(jellyfin, app)))

        if gpu_client is not None:
            _poll_tasks.append(asyncio.create_task(gpu_client.watch_events()))

        # Relay install progress only when there is a game-sync to ask.
        gamesync = registry.get("gamesync") if registry else None
        if gamesync is not None and hasattr(gamesync, "list_jobs"):
            async def refresh_games() -> None:
                _cache.update(gamesync.id, await gamesync.poll())
                await broadcast_rows()

            _poll_tasks.append(
                asyncio.create_task(
                    InstallRelay(
                        gamesync, _ws_manager.broadcast, on_lifecycle=refresh_games
                    ).run()
                )
            )

        # A steady beat for the whole life of the app: EveningLights reads the
        # gap between beats to notice that the box slept.
        if _evening() is not None:
            _poll_tasks.append(asyncio.create_task(_evening_ticker()))

        yield

        # Shutdown: cancel poll loops, teardown providers, close proxy client
        for task in _poll_tasks:
            task.cancel()
        await asyncio.gather(*_poll_tasks, return_exceptions=True)
        await _game_states.aclose()
        if _art_cache is not None:
            await _art_cache.aclose()
        if registry is not None:
            await registry.teardown_all()
        # Close live launch sessions before the GPU client so a `_run` task
        # can't be destroyed mid-await or delete_claim against a closed client.
        await _launch_manager.aclose()
        if gpu_client is not None:
            await gpu_client.aclose()
        if _home_assistant["client"] is not None and home_assistant is None:
            await _home_assistant["client"].aclose()
            _home_assistant["client"] = None
        if _proxy_client and not proxy_client:
            # Only close if we created it (not injected for testing)
            await _proxy_client.aclose()

    app = FastAPI(title="Home Player Backend", lifespan=lifespan)

    # Allow the browser-served web UI (Plan C, a different localhost port under
    # `trunk serve`, or a packaged PWA) to read the API cross-origin. QML never
    # needed this; a browser enforces same-origin. The backend binds locally and
    # trusts the IPID identity boundary, so permitting loopback origins is safe.
    app.add_middleware(
        CORSMiddleware,
        allow_origin_regex=r"^(https?://(127\.0\.0\.1|localhost)(:\d+)?|tauri://localhost|https://tauri\.localhost)$",
        allow_methods=["*"],
        allow_headers=["*"],
    )
    app.state.cache = _cache
    app.state.art_cache = _art_cache
    app.state.config = _config
    app.state.ws_manager = _ws_manager
    app.state.registry = registry
    app.state.broadcast_rows = broadcast_rows
    app.state.downloads = _downloads
    app.state.gpu_profiles = _gpu_profiles
    app.state.launch_manager = _launch_manager
    # Refreshed by the Jellyfin poll loop; /rows must not wait on a
    # network call to decide what has already been watched.
    app.state.watched_ids = set()
    # Injectable so the debounce is testable without sleeping.
    app.state.clock = time.monotonic
    app.state.stream = _stream
    _last_refresh = {"at": None}

    @app.get("/health")
    async def health():
        return {"status": "ok"}

    @app.get("/system/activity")
    async def system_activity() -> dict:
        """Whether the TV is in use, for the updater to hold off on."""
        reasons = []
        if _playback.active(app.state.clock()):
            reasons.append("playback")
        # Only a stream this box started and has not seen end. A game left
        # running on the VM after Moonlight closed is not someone watching.
        # Only a definite "free" ends it: a probe that got no reply (a blip, a
        # VM mid-boot) counts as still streaming, or one timeout would let an
        # update switch under someone playing.
        if _stream["live"] and _stream["app"]:
            running = await _sunshine_host.answer(_stream["vm_host"])
            if running is False:
                _stream["live"] = False
            else:
                reasons.append("stream")
        return {"busy": bool(reasons), "reasons": reasons}

    @app.post("/system/stream-started", status_code=204)
    async def system_stream_started(body: StreamBody | None = None) -> None:
        """The shell's Moonlight is streaming what was last launched."""
        if body is not None and body.from_tv:
            # A start with no end since (Moonlight restarted) closes the old
            # stream first, or it would hold the run dim all night: a game
            # stream never goes silent.
            if old := _stream_seq["id"]:
                _evening_later(lambda e, old=old: e.ended(old))
            # Each stream is its own session; the rules judge an id only once.
            _stream_seq["n"] += 1
            sid = _stream_seq["id"] = f"stream-{_stream_seq['n']}"
            _evening_later(lambda e: e.playing(sid, Kind.GAME, False, started=True))
        if _stream["app"]:
            _stream["live"] = True

    @app.post("/system/stream-ended", status_code=204)
    async def system_stream_ended(body: StreamBody | None = None) -> None:
        """The shell's Moonlight exited: this box is no longer streaming.

        A stream that was up hands its claim to the grace countdown, as Back
        on a game's page does, so the PC stays ready for a while and is then
        let go. One that never came up (Back on its launch) is left to the
        page it was started from, which already kept or cancelled it."""
        if body is not None and body.from_tv and (sid := _stream_seq["id"]):
            _stream_seq["id"] = None
            _evening_later(lambda e: e.ended(sid))
        was_live = bool(_stream["live"])
        _stream["live"] = False
        _game_states.stop()
        if was_live and _stream["item_id"]:
            await _launch_manager.leave(str(_stream["item_id"]))

    @app.post("/gaming/close", status_code=204)
    async def gaming_close() -> None:
        """Quit what runs on the gaming PC, as "Quit game" in the in-game menu.
        Ending the stream itself is the box's to do."""
        vm_host = str(_stream["vm_host"] or "")
        if not await _sunshine_host.close_app(vm_host):
            raise HTTPException(
                status_code=502,
                detail={"code": "close_failed", "message": "Couldn't stop what's running."},
            )
        # Nothing is left there to resume; launching it again starts it afresh.
        _stream["app"] = None

    @app.get("/gaming/stream")
    async def gaming_stream() -> dict:
        """What this box last streamed, for the in-game menu to name, and the
        library on the PC it came from, so quitting it can go back there.
        The library is left out where the PC has no store app for it (a PC
        classic), and for a library itself."""
        item_id = _stream["item_id"]
        store = None
        item = _find_game(str(item_id)) if item_id else None
        source = item.metadata.get("source") if item and isinstance(item.metadata, dict) else None
        library = _GAME_LIBRARIES.get(str(source))
        gamesync = registry.get("gamesync") if registry else None
        if library and gamesync is not None and hasattr(gamesync, "store_apps"):
            app_name = next(
                (a["sunshine_app_name"] for a in gamesync.store_apps() if a["source"] == library),
                None,
            )
            if app_name:
                store = {"source": library, "title": _LIBRARY_NAMES.get(library, app_name)}
        return {"item_id": item_id, "title": _stream["title"], "store": store}

    @app.post("/system/playback-stats", status_code=204)
    async def system_playback_stats(stats: dict) -> None:
        """Frames the TV's player dropped/displayed since its last post."""
        logger.info(
            "playback stats: dropped=%s displayed=%s",
            stats.get("dropped"),
            stats.get("displayed"),
        )

    @app.get("/system/update-status")
    async def system_update_status() -> dict:
        """A line to show when unattended updates have stopped, else null."""
        return {"notice": _update_notice(Path(_config.system.update_state_path))}

    @app.get("/whoami")
    async def whoami(x_ipid_identity: str | None = Header(default=None)):
        return {"identity": read_caller_identity(x_ipid_identity)}

    @app.post("/gaming/pair")
    async def pair_moonlight(device_name: str = PAIR_DEVICE_NAME):
        """Pair this device with Sunshine without anyone typing a PIN.

        Returns immediately with a moonlight_pair action for the client to run.
        The client's `moonlight pair --pin` opens the pair request; meanwhile a
        background task feeds the same PIN to Sunshine's API, which is the half a
        human would otherwise do by hand in the web UI. Submission retries, so it
        does not matter that we answer before the client has even started.
        """
        sunshine = _config.sunshine
        if sunshine is None or not sunshine.is_usable():
            raise HTTPException(
                status_code=503,
                detail="Sunshine is not configured (need sunshine.host/username/password)",
            )

        pin = generate_pin()
        _submit_pin_later(sunshine, pin, device_name)

        return {
            "status": "pairing",
            "host": sunshine.host,
            "action": {
                "type": ActionType.MOONLIGHT_PAIR.value,
                "value": f"{sunshine.host}\t{pin}",
            },
        }
    def _require_home_assistant() -> HomeAssistantClient:
        if _home_assistant["client"] is None:
            if _config.home_assistant is None:
                raise HTTPException(status_code=404, detail="Home Assistant is not configured")
            _home_assistant["client"] = HomeAssistantClient(_config.home_assistant)
        return _home_assistant["client"]

    def _receiver_volume_for(ha: HomeAssistantClient) -> ReceiverVolume:
        if _receiver_volume["rv"] is None:
            limit = ha.config.volume_limit
            _receiver_volume["rv"] = ReceiverVolume(
                ha,
                ha.config.receiver,
                _ws_manager.broadcast,
                limit=None if limit is None else limit / 100,
            )
        return _receiver_volume["rv"]

    # The house, in Home Player's own words. Routes below know only HomeControl.
    def _home() -> HomeControl | None:
        if home_control is not None:
            return home_control
        if _home_assistant["client"] is None and _config.home_assistant is None:
            return None
        return _require_home_assistant()

    def _require_home() -> HomeControl:
        control = _home()
        if control is None:
            raise HTTPException(status_code=404, detail="No smart home is configured")
        return control

    _evening_box: dict[str, EveningLights | None] = {"e": None}
    # The evening session id of the stream the TV has up, if any.
    _stream_seq: dict = {"n": 0, "id": None}

    def _evening() -> EveningLights | None:
        """The evening rules, or None without config or a house to light."""
        if _evening_box["e"] is None and _config.evening_lights is not None:
            control = _home()
            if control is not None:
                _evening_box["e"] = EveningLights(
                    control,
                    _config.evening_lights,
                    evening_clock or datetime.now,
                    _settings.evening_off_until,
                    _settings.set_evening_off_until,
                )
        return _evening_box["e"]

    def _require_evening() -> EveningLights:
        evening = _evening()
        if evening is None:
            raise HTTPException(status_code=404, detail="Evening lights are not configured")
        return evening

    def _evening_later(call) -> None:
        """Tell the evening rules without waiting: they hold a lock while Home
        Assistant answers, and playback reporting must never queue behind it."""
        evening = _evening()
        if evening is not None:
            _spawn(call(evening))

    async def _evening_ticker() -> None:
        evening = _evening()
        while True:
            try:
                await evening.tick()
            except Exception:
                logger.exception("evening tick failed")
            await asyncio.sleep(1)

    # Evening lighting hears about every hand on a light or a mood.
    # Not awaited: a slow Home Assistant must not delay a tile press.
    def _touched(kind: DeviceKind | None) -> None:
        _evening_later(lambda e: e.touched())

    async def _home_call(coro):
        try:
            return await coro
        except UnknownDevice as exc:
            raise HTTPException(status_code=404, detail=str(exc)) from exc
        except ValueError as exc:
            raise HTTPException(status_code=400, detail=str(exc)) from exc
        except HomeControlError as exc:
            raise HTTPException(status_code=502, detail=str(exc)) from exc

    @app.get("/home")
    async def home_overview():
        control = _home()
        if control is None:
            return {"configured": False, "moods": [], "house": [], "rooms": [], "evening": None}
        moods = await _home_call(control.moods())
        house = await _home_call(control.house())
        rooms = await _home_call(control.floor_rooms())
        return {
            "configured": True,
            "moods": [asdict(m) for m in moods],
            "house": [asdict(d) for d in house],
            "rooms": [asdict(r) for r in rooms],
            "evening": evening.status() if (evening := _evening()) else None,
        }

    def _after(device: Device) -> dict:
        if device.kind == "light":
            _touched("light")
        return asdict(device)

    @app.post("/home/devices/{device_id}/activate")
    async def home_activate(device_id: str):
        return _after(await _home_call(_require_home().activate(device_id)))

    @app.post("/home/devices/{device_id}/level")
    async def home_level(device_id: str, body: LevelBody):
        return _after(await _home_call(_require_home().set_level(device_id, body.pct)))

    @app.post("/home/devices/{device_id}/lock")
    async def home_lock(device_id: str):
        return asdict(await _home_call(_require_home().lock(device_id)))

    # A JSON body forces a CORS preflight, so a foreign page cannot open the
    # door with a bare cross-origin POST; the explicit flag is the server-side yes.
    @app.post("/home/devices/{device_id}/unlock")
    async def home_unlock(device_id: str, body: UnlockBody):
        return asdict(await _home_call(_require_home().unlock(device_id)))

    @app.post("/home/moods/{mood_id}/run", status_code=204)
    async def home_mood_run(mood_id: str):
        control = _require_home()
        # Only what the screen offers runs: the household's moods and the
        # evening's own. Any other scene or script (one that unlocks the
        # door, say) is unknown here.
        allowed = {m.id for m in await _home_call(control.moods())}
        if (evening := _config.evening_lights) is not None:
            allowed |= {evening.film, evening.pause, evening.goodnight}
        if mood_id not in allowed:
            raise HTTPException(status_code=404, detail=f"No such mood: {mood_id}")
        await _home_call(control.run_mood(mood_id))
        _touched(None)
        return Response(status_code=204)

    @app.get("/home/evening")
    async def home_evening_status():
        return _require_evening().status()

    @app.post("/home/evening")
    async def home_evening_set(body: EveningBody):
        evening = _require_evening()
        await evening.set_following(body.following)
        return evening.status()

    @app.post("/home/goodnight", status_code=204)
    async def home_goodnight():
        await _home_call(_require_evening().goodnight())
        return Response(status_code=204)

    # The box is about to sleep: the run ends where it stands, nothing restored.
    @app.post("/home/evening/sleeping", status_code=204)
    async def home_evening_sleeping():
        await _require_evening().end_run()
        return Response(status_code=204)

    # Someone said yes on screen to going louder than the safe limit: lift it
    # and take the step that was refused.
    @app.post("/home-assistant/receiver/volume/unlock")
    async def home_assistant_volume_unlock():
        ha = _require_home_assistant()
        if not ha.config.receiver:
            raise HTTPException(status_code=404, detail="No receiver configured")
        rv = _receiver_volume_for(ha)
        rv.unlock()
        try:
            await rv.step("up")
        except VolumeTooFast as exc:
            raise HTTPException(status_code=429, detail="Too many volume steps") from exc
        except (UnknownEntity, HomeAssistantError) as exc:
            raise HTTPException(status_code=502, detail=str(exc)) from exc
        return {"ok": True}

    @app.post("/home-assistant/receiver/volume")
    async def home_assistant_volume(body: VolumeBody):
        ha = _require_home_assistant()
        if not ha.config.receiver:
            raise HTTPException(status_code=404, detail="No receiver configured")
        try:
            await _receiver_volume_for(ha).step(body.step)
        except VolumeAboveLimit as exc:
            raise HTTPException(status_code=409, detail="Above the safe volume limit") from exc
        except VolumeTooFast as exc:
            raise HTTPException(status_code=429, detail="Too many volume steps") from exc
        except UnknownEntity as exc:
            raise HTTPException(
                status_code=502, detail="Home Assistant does not know the receiver"
            ) from exc
        except HomeAssistantError as exc:
            raise HTTPException(status_code=502, detail=str(exc)) from exc
        return {"ok": True}

    _cec_tv = cec_tv or (CecTv(_config.cec) if _config.cec is not None else None)

    # Under /home-assistant for the callers that already use it, but CEC goes
    # first where it is set up: Home Assistant cannot wake every TV from
    # standby, and CEC needs nothing off the box. Home Assistant is still
    # asked when CEC fails, as it may reach a TV CEC cannot.
    # The shell asks this before deciding what Power and the first key after a
    # wake should do. Only CEC can tell; Home Assistant's idea of this TV's
    # state is no better than a guess.
    @app.get("/home-assistant/tv")
    async def home_assistant_tv_state():
        power = await _cec_tv.power_state() if _cec_tv is not None else "unknown"
        return {"power": power, "via": "cec"}

    @app.post("/home-assistant/tv/{action}")
    async def home_assistant_tv(action: Literal["on", "off"]):
        cec_failure: str | None = None
        if _cec_tv is not None:
            try:
                await _cec_tv.power(action)
                return {"ok": True, "via": "cec"}
            except CecError as exc:
                logger.warning("TV %s over CEC failed: %s", action, exc)
                cec_failure = str(exc)
        ha_configured = _home_assistant["client"] is not None or _config.home_assistant is not None
        ha = _require_home_assistant() if ha_configured else None
        if ha is None or not ha.config.tv:
            if cec_failure is not None:
                raise HTTPException(status_code=502, detail=cec_failure)
            if ha is None:
                raise HTTPException(status_code=404, detail="Home Assistant is not configured")
            raise HTTPException(status_code=404, detail="No tv configured")
        try:
            await ha.call("media_player", f"turn_{action}", {"entity_id": ha.config.tv})
        except HomeAssistantError as exc:
            raise HTTPException(status_code=502, detail=str(exc)) from exc
        return {"ok": True, "via": "home_assistant"}

    @app.get("/settings")
    async def get_settings() -> dict:
        return {"language": _settings.language()}

    @app.put("/settings", status_code=204)
    async def put_settings(body: SettingsBody) -> None:
        _settings.set_language(body.language)
        await _ws_manager.broadcast({"type": "settings_updated", "language": body.language})

    @app.get("/games/{item_id}/gpu-profile")
    async def get_gpu_profile(item_id: str) -> dict:
        return {"profile": _gpu_profiles.get(item_id)}

    @app.put("/games/{item_id}/gpu-profile", status_code=204)
    async def put_gpu_profile(item_id: str, body: GpuProfileBody) -> None:
        _gpu_profiles.set(item_id, body.profile)

    def _find_game(item_id: str):
        # Same accessor GET /rows uses so lookup sees the same live cache state.
        for row in _cache.get_all(order=_config.rows.order, hide_empty=True):
            if row.id != "games":
                continue
            for item in row.items:
                if item.id == item_id:
                    return item
        return None

    @app.post("/games/{item_id}/launch", status_code=202)
    async def launch_game(item_id: str, body: LaunchBody | None = None) -> dict:
        item, vm_host, sunshine_app, profile = await _game_to_claim(item_id, body)
        await _start_stream(
            item_id, item.title, vm_host, sunshine_app, profile, bool(body and body.replace)
        )
        return {"status": "started"}

    @app.post("/games/{item_id}/prepare", status_code=202)
    async def prepare_game(item_id: str) -> dict:
        """Claim the GPU and wake the gaming PC for this game, without streaming
        it, so the PC is ready by the time someone picks what to play. Nothing
        runs on the PC yet, so what was last streamed is left as it was."""
        _item, vm_host, sunshine_app, profile = await _game_to_claim(item_id, None)
        await _launch_manager.prepare(item_id, vm_host, sunshine_app, profile)
        return {"status": "started"}

    async def _game_to_claim(item_id: str, body: LaunchBody | None):
        """The game, where it streams from, and the GPU share to claim for it."""
        item = _find_game(item_id)
        if item is None:
            raise HTTPException(status_code=404, detail={"code": "unknown_game", "message": "unknown game"})
        moonlight = next(
            (a for a in item.actions if a.type == ActionType.MOONLIGHT and "\t" in a.value),
            None,
        )
        if moonlight is None:
            raise HTTPException(status_code=409, detail={"code": "game_not_launchable", "message": "game is not launchable"})
        vm_host, sunshine_app = moonlight.value.split("\t", 1)
        chosen = (body.profile if body else None) or _gpu_profiles.get(item_id)
        if chosen and await _installing():
            # A different profile restarts the VM, which would end the download.
            raise HTTPException(
                status_code=409,
                detail={
                    "code": "install_running",
                    "message": "A game is downloading. Changing the GPU profile would stop it.",
                },
            )
        profile = chosen or (
            item.metadata.get("gpu_profile") if isinstance(item.metadata, dict) else None
        )
        return item, vm_host, sunshine_app, profile

    async def _installing() -> bool:
        gamesync = registry.get("gamesync") if registry else None
        if gamesync is None or not hasattr(gamesync, "list_jobs"):
            return False
        try:
            jobs = await gamesync.list_jobs()
        except httpx.HTTPError:
            return False
        return any(j.get("state") in ("queued", "downloading", "verifying") for j in jobs)

    async def _start_stream(
        item_id: str, title: str, vm_host: str, app: str, profile: str | None, replace: bool
    ) -> None:
        """Start a launch, unless something else already holds the stream.

        The same app is fine: Moonlight resumes it. Anything else has to be asked
        about, because Moonlight would hang rather than say so.
        """
        if _stream["app"] != app and await _sunshine_host.busy(vm_host):
            if not replace:
                raise HTTPException(
                    status_code=409,
                    detail={
                        "code": "app_running",
                        "running_item_id": _stream["item_id"],
                        "running_title": _stream["title"],
                    },
                )
            if not await _sunshine_host.close_app(vm_host):
                raise HTTPException(
                    status_code=502,
                    detail={"code": "close_failed", "message": "Couldn't stop what's running."},
                )
        # Not live yet: that waits for the stream itself. Another app means
        # what was streamed before is over (or was just closed).
        live = bool(_stream["live"]) and _stream["app"] == app
        _stream.update(item_id=item_id, title=title, app=app, vm_host=vm_host, live=live)
        await _launch_manager.start(item_id, vm_host, app, profile)
        _game_states.follow(item_id)

    app.state.start_stream = _start_stream

    @app.get("/stores")
    async def list_stores() -> list[dict]:
        gamesync = registry.get("gamesync") if registry else None
        if gamesync is None or not hasattr(gamesync, "store_apps"):
            return []
        return [
            {"source": a["source"], "title": a["sunshine_app_name"]}
            for a in gamesync.store_apps()
        ]

    @app.post("/stores/{source}/launch", status_code=202)
    async def launch_store(source: str, body: LaunchBody | None = None) -> dict:
        gamesync = registry.get("gamesync") if registry else None
        apps = gamesync.store_apps() if gamesync is not None and hasattr(gamesync, "store_apps") else []
        app_name = next((a["sunshine_app_name"] for a in apps if a["source"] == source), None)
        if app_name is None:
            raise HTTPException(status_code=404, detail={"code": "no_such_store", "message": "no such store"})
        await _start_stream(
            f"store:{source}", app_name, gamesync.vm_host, app_name, None, bool(body and body.replace)
        )
        return {"status": "started"}

    def _stop_following_unless_live(item_id: str) -> None:
        """A launch backed out of is no longer followed; a stream that is up
        is, until it ends, whatever becomes of its game's page."""
        if not (_stream["live"] and _stream["item_id"] == item_id):
            _game_states.stop(item_id)

    @app.post("/games/{item_id}/launch/confirm-preempt", status_code=204)
    async def launch_confirm(item_id: str) -> None:
        if not await _launch_manager.confirm(item_id):
            raise HTTPException(status_code=404, detail={"code": "no_launch_session", "message": "no launch session"})

    @app.post("/games/{item_id}/launch/cancel", status_code=204)
    async def launch_cancel(item_id: str) -> None:
        _stop_following_unless_live(item_id)
        if not await _launch_manager.cancel(item_id):
            raise HTTPException(status_code=404, detail={"code": "no_launch_session", "message": "no launch session"})

    @app.post("/games/{item_id}/launch/leave", status_code=204)
    async def launch_leave(item_id: str) -> Response:
        _stop_following_unless_live(item_id)
        if _launch_manager.status(item_id) is None:
            raise HTTPException(status_code=404, detail={"code": "no_launch_session", "message": "no launch session"})
        if await _launch_manager.leave(item_id):
            return Response(status_code=204)
        return JSONResponse({"released": True})

    @app.get("/games/{item_id}/launch")
    async def launch_status(item_id: str) -> dict:
        payload = _launch_manager.status(item_id)
        if payload is None:
            raise HTTPException(status_code=404, detail={"code": "no_launch_session", "message": "no launch session"})
        return payload

    _ITEM_EXCLUDE = {"items": {"__all__": {"actions"}}}

    @app.get("/rows")
    async def get_rows(x_client_capabilities: str | None = Header(default=None)):
        caps = parse_client_capabilities(x_client_capabilities)
        rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
        rows = compose_upcoming(rows, getattr(app.state, "watched_ids", set()),
                                _arrivals.celebrated())
        rows = with_downloads(rows, _downloads.snapshot)
        resolved = resolve_rows(rows, caps)
        return [row.model_dump(exclude=_ITEM_EXCLUDE) for row in resolved]

    def _gamesync_or_503():
        provider = registry.get("gamesync") if registry else None
        if provider is None or not hasattr(provider, "start_install"):
            raise HTTPException(status_code=503, detail={"code": "gamesync_not_configured", "message": "game-sync is not configured"})
        return provider

    async def _forward(coro):
        """Run a game-sync call, mapping transport and status failures.

        Upstream status codes are forwarded rather than reinterpreted so the
        UI sees one vocabulary. A transport error means the install worker is
        asleep or unreachable, which is an expected condition rather than a
        bug, so it becomes 503 instead of a 500.
        """
        try:
            return await coro
        except httpx.HTTPStatusError as exc:
            raise HTTPException(
                status_code=exc.response.status_code,
                detail=_upstream_detail(exc.response),
            ) from exc
        except httpx.HTTPError as exc:
            raise HTTPException(
                status_code=503,
                detail={"code": "gaming_vm_off", "message": "The gaming VM is off. Start a game or open Steam to wake it, then try again."},
            ) from exc

    @app.post("/games/{item_id}/install", status_code=202)
    async def start_install(item_id: str):
        if not item_id.startswith("gamesync:"):
            raise HTTPException(status_code=404, detail={"code": "not_installable", "message": "not an installable game"})
        provider = _gamesync_or_503()
        # game-sync knows nothing about the `gamesync:` prefix; strip it here,
        # at the one boundary that owns the item-id concept.
        return await _forward(provider.start_install(item_id.split(":", 1)[1]))

    @app.delete("/games/{item_id}/install/{job_id}", status_code=204)
    async def cancel_install(item_id: str, job_id: str) -> Response:
        provider = _gamesync_or_503()
        await _forward(provider.cancel_install(job_id))
        return Response(status_code=204)

    @app.get("/downloads")
    async def list_downloads() -> dict:
        """What Radarr and Sonarr are fetching, keyed by title identity."""
        return {"items": _downloads.snapshot}

    @app.get("/installs")
    async def list_installs():
        provider = _gamesync_or_503()
        return {"jobs": await _forward(provider.list_jobs())}

    @app.post("/refresh", status_code=202)
    async def refresh():
        """Re-poll now, unless we just did.

        Debounced rather than rate-limited: a call inside the floor answers
        202 having done nothing, so the caller cannot tell the difference and
        will not retry. Making it visible would only teach clients to retry
        harder.
        """
        now = app.state.clock()
        last = _last_refresh["at"]
        if last is not None and (now - last) < REFRESH_FLOOR_SECONDS:
            return {"status": "debounced"}
        _last_refresh["at"] = now

        await repoll()
        return {"status": "refreshed"}

    async def _jellyfin_item_write(item_id: str, write: str, *args) -> Response:
        """Run a user-data write on a `jellyfin:{type}:{id}` item, then re-poll.

        Not the debounced /refresh: the card the user just changed has to move
        now. Only Jellyfin is polled, since nothing else could have changed.
        """
        provider = registry.get("jellyfin") if registry else None
        parts = item_id.split(":", 2)
        if provider is None or len(parts) != 3 or parts[0] != "jellyfin" or not is_jellyfin_id(parts[2]):
            raise HTTPException(status_code=404, detail="not a Jellyfin item")
        try:
            await getattr(provider, write)(parts[2], *args)
        except httpx.HTTPStatusError as exc:
            raise HTTPException(status_code=exc.response.status_code, detail="Jellyfin refused") from exc
        except httpx.TransportError as exc:
            raise HTTPException(status_code=503, detail="Jellyfin is unreachable") from exc
        try:
            _cache.update(provider.id, await provider.poll())
            await broadcast_rows()
        except Exception:
            # The write landed; a failed re-poll only means a stale card.
            logger.exception("refresh after %s failed", write)
        return Response(status_code=204)

    @app.post("/items/{item_id}/played", status_code=204)
    async def mark_played(item_id: str) -> Response:
        return await _jellyfin_item_write(item_id, "set_played", True)

    @app.delete("/items/{item_id}/played", status_code=204)
    async def mark_unplayed(item_id: str) -> Response:
        return await _jellyfin_item_write(item_id, "set_played", False)

    @app.post("/items/{item_id}/resume/reset", status_code=204)
    async def reset_resume(item_id: str) -> Response:
        return await _jellyfin_item_write(item_id, "reset_position")

    @app.get("/requests")
    async def get_requests(
        media: str = "movie",
        limit: int = Query(default=60, ge=1, le=200),
        offset: int = Query(default=0, ge=0),
        x_client_capabilities: str | None = Header(default=None),
    ):
        """Requested-but-unapproved titles, held back from the upcoming row.

        Recomputed from the raw rows rather than stashed during composition,
        so the row and this view can never disagree about what was held back.
        """
        row_id = "upcoming-movies" if media == "movie" else "upcoming-episodes"
        rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
        items = requested_only(rows, row_id)

        caps = parse_client_capabilities(x_client_capabilities)
        page = [resolve_item(i, caps) for i in items[offset:offset + limit]]
        return {
            "total": len(items),
            "items": [i.model_dump(exclude={"actions"}) for i in page if i is not None],
        }

    @app.get("/search/local")
    async def search_local(q: str = "", x_client_capabilities: str | None = Header(default=None)):
        """Films and series from Jellyfin, then games, then apps, matching q.

        Every source is fail-soft: one being down only thins the answer.
        """
        if len(fold(q)) < 2:
            return {"items": []}

        film_items: list[Item] = []
        jellyfin = registry.get("jellyfin") if registry else None
        if jellyfin is not None:
            try:
                film_items = await jellyfin.search(q)
            except Exception:
                logger.warning("Jellyfin search failed; answering without it", exc_info=True)

        others: list[Item] = []
        gamesync = registry.get("gamesync") if registry else None
        catalogue = getattr(gamesync, "catalogue", None)
        if catalogue:
            try:
                others.extend(catalogue())
            except Exception:
                logger.warning("Game catalogue search failed", exc_info=True)
        for row in _cache.get_all(order=_config.rows.order, hide_empty=True):
            others.extend(i for i in row.items if i.type == ItemType.APP)

        seen: set[str] = set()
        unique: list[Item] = []
        for item in others:
            if item.id not in seen:
                seen.add(item.id)
                unique.append(item)
        matched = [i for i in unique if match_tier(q, i.title) is not None]

        caps = parse_client_capabilities(x_client_capabilities)
        # Within the group, best match first; Jellyfin also matches original
        # titles, so a title that does not match here goes last, not away.
        film_items = sorted(
            film_items,
            key=lambda i: (t if (t := match_tier(q, i.title)) is not None else 9),
        )
        ordered = film_items + rank_local(q, matched)
        resolved = (resolve_item(i, caps) for i in ordered)
        return {"items": [i.model_dump(exclude={"actions"}) for i in resolved if i is not None]}

    _voice_cfg = _config.voice
    _recorder = voice_recorder or (
        Recorder(max_s=_voice_cfg.max_s, silence_s=_voice_cfg.silence_s,
                 no_speech_s=_voice_cfg.no_speech_s) if _voice_cfg else None
    )
    _voice_http = voice_client or httpx.AsyncClient()

    def _read_cards() -> str:
        try:
            return Path("/proc/asound/cards").read_text()
        except OSError:
            return ""

    @app.post("/voice/start", status_code=204)
    async def voice_start():
        """Start recording the remote's microphone (key down)."""
        if _voice_cfg is None or _recorder is None:
            raise HTTPException(status_code=503, detail="voice not configured")
        device = find_capture_device(_voice_cfg.device_name, (voice_cards or _read_cards)())
        if device is None:
            raise HTTPException(status_code=503, detail="voice unavailable")
        try:
            await _recorder.start(device)
        except VoiceUnavailable:
            raise HTTPException(status_code=503, detail="voice unavailable")

    @app.post("/voice/wait", status_code=204)
    async def voice_wait():
        """Return once the recording has ended itself (silence, nothing said, or
        the cap), or at once when nothing is recording."""
        if _voice_cfg is None or _recorder is None:
            raise HTTPException(status_code=503, detail="voice not configured")
        if _recorder.recording:
            try:
                await asyncio.wait_for(_recorder.done.wait(), _voice_cfg.max_s + 1)
            except asyncio.TimeoutError:
                pass

    @app.post("/voice/finish", status_code=204)
    async def voice_finish():
        """End the recording now; `/voice/stop` then returns what was said."""
        if _voice_cfg is None or _recorder is None:
            raise HTTPException(status_code=503, detail="voice not configured")
        _recorder.finish()

    @app.post("/voice/stop")
    async def voice_stop(wait: bool = False, to: str | None = None):
        """Stop recording and return what was said. `wait` lets the recording
        end itself (silence or the cap) when the key sends no release; `to` is
        accepted for the Android shell, which types the text itself."""
        if _voice_cfg is None or _recorder is None:
            raise HTTPException(status_code=503, detail="voice not configured")
        if wait and _recorder.recording:
            try:
                await asyncio.wait_for(_recorder.done.wait(), _voice_cfg.max_s + 1)
            except asyncio.TimeoutError:
                pass
        wav = await _recorder.stop()
        if not wav:
            return {"text": ""}
        try:
            return {"text": await transcribe(_voice_http, _voice_cfg, wav)}
        except VoiceUnavailable:
            raise HTTPException(status_code=503, detail="voice unavailable")

    @app.post("/wishes")
    async def post_wish(body: WishBody):
        """Wish for a title as the TV's Seerr user."""
        seerr = registry.get("jellyseerr") if registry else None
        if seerr is None:
            raise HTTPException(status_code=404, detail="Wishes are not configured")
        if seerr.wish_user_id is None:
            # Without a wish user the request would go in as the key's owner
            # and be auto-approved: refuse rather than skip an adult's approval.
            logger.warning("POST /wishes refused: jellyseerr wish_user_id is not set")
            raise HTTPException(status_code=503, detail="wishes not configured")
        try:
            request_id = await seerr.wish(body.media_type, body.tmdb_id, seerr.wish_user_id)
        except Exception:
            logger.warning("Seerr wish failed", exc_info=True)
            raise HTTPException(status_code=503, detail="Seerr is unavailable")
        await repoll({"jellyseerr"})
        return {"request_id": request_id, "state": "requested"}

    @app.get("/search/wishes")
    async def search_wishes(q: str = "", x_client_capabilities: str | None = Header(default=None)):
        """Titles Seerr could fetch that the library lacks, age-filtered."""
        if len(fold(q)) < 2:
            return {"items": [], "unavailable": False}
        seerr = registry.get("jellyseerr") if registry else None
        if seerr is None:
            # Not configured is not "down": the UI simply never offers wishes.
            return {"items": [], "unavailable": False}
        try:
            results = await seerr.search(q)
        except Exception:
            logger.warning("Seerr search failed", exc_info=True)
            return {"items": [], "unavailable": True}

        owned: set[str] = set()
        jellyfin = registry.get("jellyfin")
        if jellyfin is not None:
            try:
                owned = await jellyfin.library_ids()
            except Exception:
                logger.warning("Library ids unavailable for wish dedup", exc_info=True)

        declined = await seerr.declined()
        now = seerr._now()
        cooldown = timedelta(days=seerr.decline_cooldown_days)
        candidates = []
        for r in results:
            if r.get("adult"):
                continue
            info = r.get("mediaInfo") or {}
            keys = [f"tmdb:{r.get('id')}"]
            if r.get("mediaType") == "tv" and info.get("tvdbId"):
                keys.append(f"tvdb:{info['tvdbId']}")
            if owned.intersection(keys):
                continue
            status = info.get("status")
            if status in (4, 5):
                logger.warning("Seerr says %s is available but the library lacks it", keys[0])
                continue
            if status == 6:
                # Blocklisted: not something to offer.
                continue
            state = {2: "requested", 3: "downloading"}.get(status, "wishable")
            when = max((declined[k] for k in keys if k in declined), default=None)
            if state == "wishable" and when is not None and now - when < cooldown:
                state = "declined"
            candidates.append((r, state))

        gate = asyncio.Semaphore(5)

        async def rated(r):
            async with gate:
                return await seerr.rating(r["mediaType"], r["id"])

        ratings = await asyncio.gather(*(rated(r) for r, _ in candidates))
        today = now.date()
        scored = []
        for (r, state), rating in zip(candidates, ratings):
            if not certification_allows(rating, seerr.max_certification):
                continue
            title = r.get("title") or r.get("name") or ""
            # Seerr matches fuzzily and on translated titles; keep those, last.
            tier = match_tier(q, title)
            tier = 9 if tier is None else tier
            released = r.get("releaseDate") or r.get("firstAirDate")
            score = wish_score(r.get("popularity") or 0, r.get("voteCount") or 0, released, today)
            item = wish_item(r, state)
            if item is not None:
                scored.append((tier, -score, item))
        scored.sort(key=lambda s: s[:2])
        caps = parse_client_capabilities(x_client_capabilities)
        out = (resolve_item(s[2], caps) for s in scored)
        return {"items": [i.model_dump(exclude={"actions"}) for i in out if i is not None],
                "unavailable": False}

    @app.get("/catalogue")
    async def get_catalogue(
        source: str | None = None,
        q: str | None = None,
        installed: bool = False,
        limit: int = Query(default=60, ge=1, le=200),
        offset: int = Query(default=0, ge=0),
        x_client_capabilities: str | None = Header(default=None),
    ):
        """The owned game catalogue, paginated.

        Kept out of GET /rows on purpose: this can run to hundreds of titles
        and the homescreen must not pay for them on every poll.
        """
        provider = registry.get("gamesync") if registry else None
        catalogue = getattr(provider, "catalogue", None)
        items = catalogue() if catalogue else []

        if installed:
            # An update is still a game on this box, so it stays on the shelf.
            on_box = {"installed", "update_available"}
            items = [i for i in items if i.metadata.get("state") in on_box]
        if source:
            # Retro is one shelf to whoever's browsing, whatever runs each game.
            wanted = {"retroarch", "port"} if source == "retro" else {source}
            items = [i for i in items if i.metadata.get("source") in wanted]
        if q:
            needle = q.casefold()
            items = [i for i in items if needle in i.title.casefold()]

        # Sorted before slicing so paging is stable across requests.
        items.sort(key=lambda i: sort_key(i.title))
        total = len(items)
        # Of the whole filtered list, not this page: the rail has to offer
        # letters whose titles haven't been loaded yet.
        letters = letter_starts([i.title for i in items])

        caps = parse_client_capabilities(x_client_capabilities)
        page = [resolve_item(i, caps) for i in items[offset:offset + limit]]
        body = {
            "total": total,
            "items": [
                i.model_dump(exclude={"actions"}) for i in page if i is not None
            ],
        }
        if letters:
            body["letters"] = letters
        return body

    @app.get("/library")
    async def get_library(
        kind: Literal["movie", "series"],
        genre: str | None = None,
        limit: int = Query(default=60, ge=1, le=200),
        offset: int = Query(default=0, ge=0),
        x_client_capabilities: str | None = Header(default=None),
    ):
        """Every movie or every series, paginated, behind the Movies and TV
        sections. Like /catalogue, kept out of GET /rows on purpose."""
        provider = registry.get("jellyfin") if registry else None
        library = getattr(provider, "library", None)
        if library is None:
            return {"total": 0, "items": [], "genres": []}
        try:
            items = await library(kind)
        except Exception:
            logger.exception("Jellyfin %s list failed", kind)
            raise HTTPException(status_code=502, detail=f"Jellyfin {kind} list unavailable")

        # From the unfiltered list: these are the filter chips, which must not
        # disappear as soon as one of them is picked.
        genres = sorted(
            {g for i in items for g in i.metadata.get("genres", [])},
            key=lambda g: (sort_key(g), g),
        )
        if genre:
            items = [i for i in items if genre in i.metadata.get("genres", [])]

        # Sorted before slicing so paging is stable across requests.
        items.sort(key=lambda i: sort_key(i.title))
        # Of the whole filtered list, not this page: the rail has to offer
        # letters whose titles haven't been loaded yet.
        letters = letter_starts([i.title for i in items])

        caps = parse_client_capabilities(x_client_capabilities)
        body = {
            "total": len(items),
            "items": _dump_for_client(items[offset:offset + limit], caps),
            "genres": genres,
        }
        if letters:
            body["letters"] = letters
        return body

    @app.get("/series/{series_id}")
    async def get_series(
        series_id: str,
        x_client_capabilities: str | None = Header(default=None),
    ):
        """One series' seasons and episodes, for its screen."""
        provider = registry.get("jellyfin") if registry else None
        series_detail = getattr(provider, "series_detail", None)
        if series_detail is None:
            raise HTTPException(status_code=404, detail="Series not found")
        try:
            detail = await series_detail(series_id)
        except Exception:
            logger.exception("Jellyfin series lookup failed for %s", series_id)
            raise HTTPException(status_code=502, detail="Jellyfin series lookup failed")
        if detail is None:
            raise HTTPException(status_code=404, detail="Series not found")

        caps = parse_client_capabilities(x_client_capabilities)
        return {
            "series": _dump_for_client([detail["series"]], caps)[0],
            "seasons": [
                {**season, "episodes": _dump_for_client(season["episodes"], caps)}
                for season in detail["seasons"]
            ],
            "next_up": detail["next_up"],
        }

    @app.post("/upcoming/celebrated", status_code=204)
    async def mark_celebrated(body: CelebratedBody) -> None:
        """The client played an arrival's send-off; retire the title.

        Idempotent and incurious about whether the id is one we still serve:
        the client is reporting what it showed, and a report we cannot match
        is not a failure it could do anything about.
        """
        _arrivals.mark(body.id)

    @app.get("/rows/{row_id}")
    async def get_row(row_id: str, x_client_capabilities: str | None = Header(default=None)):
        caps = parse_client_capabilities(x_client_capabilities)
        row = _cache.get(row_id)
        if row is None:
            raise HTTPException(status_code=404, detail="Row not found")
        composed = compose_upcoming([row], getattr(app.state, "watched_ids", set()),
                                    _arrivals.celebrated())
        if not composed:
            raise HTTPException(status_code=404, detail="Row not found")
        resolved = resolve_rows(composed, caps)
        if not resolved:
            raise HTTPException(status_code=404, detail="Row not found")
        return resolved[0].model_dump(exclude=_ITEM_EXCLUDE)

    @app.get("/play/{provider_id}/{item_id}")
    async def play(
        provider_id: str,
        item_id: str,
        video_codecs: str = "h264",
        audio_codecs: str = "aac",
        subtitle_stream_index: int | None = None,
        audio_stream_index: int | None = None,
        media_source_id: str | None = None,
    ):
        """Negotiate playback: the client reports what it can decode and gets
        back a /stream/... URL that direct-plays or stream-copies when possible."""
        provider = registry.get(provider_id) if registry else None
        resolve = getattr(provider, "resolve_stream", None)
        if resolve is None:
            raise HTTPException(status_code=404, detail=f"No playback negotiation for provider {provider_id}")
        vcodecs = [c.strip() for c in video_codecs.split(",") if c.strip()] or ["h264"]
        acodecs = [c.strip() for c in audio_codecs.split(",") if c.strip()] or ["aac"]
        try:
            result = await resolve(
                item_id, vcodecs, acodecs,
                subtitle_stream_index=subtitle_stream_index,
                audio_stream_index=audio_stream_index,
                media_source_id=media_source_id,
            )
        except (httpx.HTTPError, ValueError):
            logger.exception("Playback negotiation failed for %s/%s", provider_id, item_id)
            return Response(status_code=502, content=b"Playback negotiation failed")
        # Server-driven report URL: the client posts playback state here and
        # never has to re-derive provider/item routing itself.
        if result.get("session") is not None:
            result["session"]["report_url"] = f"/play/{provider_id}/{item_id}/report"
        return result

    @app.post("/play/{provider_id}/{item_id}/report", status_code=204)
    async def report_playback(provider_id: str, item_id: str, report: PlaybackReport):
        provider = registry.get(provider_id) if registry else None
        forward = getattr(provider, "report_playback", None)
        if forward is None:
            raise HTTPException(status_code=404, detail=f"No playback reporting for provider {provider_id}")
        if provider_id == "jellyfin" and not is_jellyfin_id(item_id):
            raise HTTPException(status_code=404, detail="not a Jellyfin item")
        # Before forwarding: the TV is in use even when Jellyfin is unreachable.
        _playback.note(report.event, report.play_session_id, app.state.clock(),
                       paused=report.is_paused)
        if report.from_tv:
            # The web sends "stopped" with is_paused set; that is an end.
            if report.event == "stopped":
                _evening_later(lambda e: e.ended(report.play_session_id))
            else:
                # Only the player's own "started" can start a run; a session
                # first heard mid-way (the backend restarted) is never guessed.
                _evening_later(
                    lambda e: e.playing(
                        report.play_session_id, Kind.FILM, report.is_paused,
                        started=report.event == "started",
                    )
                )
        try:
            await forward(
                item_id=item_id,
                event=report.event,
                position_ticks=report.position_ticks,
                play_session_id=report.play_session_id,
                media_source_id=report.media_source_id,
                play_method=report.play_method,
                is_paused=report.is_paused,
                runtime_ticks=report.runtime_ticks,
            )
        except httpx.HTTPError:
            logger.exception("Playback report failed for %s/%s", provider_id, item_id)
            return Response(status_code=502, content=b"Playback report failed")

    @app.websocket("/ws")
    async def websocket_endpoint(ws: WebSocket):
        await _ws_manager.connect(ws)
        try:
            while True:
                await ws.receive_text()
        except WebSocketDisconnect:
            _ws_manager.disconnect(ws)

    @app.get("/icon/{name}")
    async def icon(name: str):
        path = find_icon(name, icon_dirs)
        if path is None:
            raise HTTPException(status_code=404, detail="Icon not found")
        return Response(
            content=path.read_bytes(),
            media_type=MEDIA_TYPES[path.suffix.lower()],
            headers={"Cache-Control": "public, max-age=86400"},
        )

    @app.get("/waydroid-icon/{package}")
    async def waydroid_icon(package: str):
        icon_dir = _config.providers.get("waydroid", {}).get("icon_dir", DEFAULT_WAYDROID_ICON_DIR)
        path = icon_path(icon_dir, package)
        if path is None:
            raise HTTPException(status_code=404, detail="Icon not found")
        return Response(
            content=path.read_bytes(),
            media_type="image/png",
            # Android rewrites them when an app updates, so not for long.
            headers={"Cache-Control": "public, max-age=3600"},
        )

    @app.get("/proxy/{provider_id}/{path:path}")
    async def proxy_image(provider_id: str, path: str, request: Request):
        # SSRF protection: reject path traversal
        if ".." in path.split("/"):
            raise HTTPException(status_code=400, detail="Invalid path")

        provider_config = _config.providers.get(provider_id, {})
        base_url = provider_config.get("url")
        if not base_url:
            raise HTTPException(status_code=404, detail=f"No URL for provider {provider_id}")

        if provider_id == "gamesync":
            art = await _art_cache.get(path)
            if art.status != 200:
                return Response(status_code=art.status, content=art.content)
            return Response(
                content=art.content,
                media_type=art.media_type,
                headers={"Cache-Control": "public, max-age=86400"},
            )

        target = f"{base_url}/{path}"
        sizing = _image_sizing(request.query_params)
        if sizing:
            target = f"{target}?{sizing}"
        headers = _upstream_auth(provider_config)

        # Stream the response to enforce size limit without buffering entire body
        try:
            async with _proxy_client.stream("GET", target, headers=headers) as upstream:
                if upstream.status_code != 200:
                    return Response(status_code=upstream.status_code)

                chunks = []
                total = 0
                async for chunk in upstream.aiter_bytes():
                    total += len(chunk)
                    if total > MAX_PROXY_SIZE:
                        return Response(status_code=502, content=b"Upstream response too large")
                    chunks.append(chunk)

                content = b"".join(chunks)
                return Response(
                    content=content,
                    media_type=upstream.headers.get("content-type", "image/jpeg"),
                    headers={"Cache-Control": "public, max-age=86400"},
                )
        except httpx.HTTPError:
            return Response(status_code=502, content=b"Upstream unavailable")

    @app.get("/stream/{provider_id}/{path:path}")
    async def stream_media(provider_id: str, path: str, request: Request):
        # SSRF protection: reject path traversal (same as /proxy).
        if ".." in path.split("/"):
            raise HTTPException(status_code=400, detail="Invalid path")

        provider_config = _config.providers.get(provider_id, {})
        base_url = provider_config.get("url")
        if not base_url:
            raise HTTPException(status_code=404, detail=f"No URL for provider {provider_id}")

        target = f"{base_url}/{path}"
        # Forward the query string — HLS playlists/segments (and Jellyfin's
        # master.m3u8) carry required params (api_key, MediaSourceId, codecs);
        # without them the upstream returns 400.
        if request.url.query:
            target = f"{target}?{request.url.query}"
        headers = _upstream_auth(provider_config)
        # Forward the Range header so the client can seek / fetch partial content.
        range_header = request.headers.get("range")
        if range_header:
            headers["Range"] = range_header

        # Open the upstream stream first so we can read its status + headers
        # (notably 206 + Content-Range), then stream the body without buffering.
        try:
            cm = _proxy_client.stream("GET", target, headers=headers)
            upstream = await cm.__aenter__()
        except httpx.HTTPError:
            return Response(status_code=502, content=b"Upstream unavailable")

        passthrough = {}
        for h in ("content-range", "accept-ranges", "content-length"):
            if h in upstream.headers:
                passthrough[h] = upstream.headers[h]

        async def body():
            try:
                async for chunk in upstream.aiter_bytes():
                    yield chunk
            finally:
                await cm.__aexit__(None, None, None)

        return StreamingResponse(
            body(),
            status_code=upstream.status_code,  # 206 for range, 200 for full
            media_type=upstream.headers.get("content-type", "application/octet-stream"),
            headers=passthrough,
        )

    return app


def build_app(config_path: Path = DEFAULT_CONFIG_PATH) -> FastAPI:
    """Build a fully-wired app with all providers registered."""
    from home_player.providers import ProviderRegistry
    from home_player.providers.desktop import DesktopProvider
    from home_player.providers.favorites import FavoritesProvider
    from home_player.providers.gamesync import GameSyncProvider
    from home_player.providers.jellyfin import JellyfinProvider
    from home_player.providers.jellyseerr import JellyseerrProvider
    from home_player.providers.radarr import RadarrProvider
    from home_player.providers.sonarr import SonarrProvider
    from home_player.providers.waydroid import WaydroidProvider

    config = load_config(config_path)
    cache = RowCache()
    registry = ProviderRegistry()

    # Register only the providers the config names
    for ProviderClass in [
        JellyfinProvider, SonarrProvider, RadarrProvider,
        DesktopProvider, WaydroidProvider, GameSyncProvider,
        JellyseerrProvider,
    ]:
        if ProviderClass.id in config.providers:
            registry.register(ProviderClass())

    # Favorites needs the cache reference — inject via constructor
    fav_config = config.providers.get("favorites", {})
    if fav_config.get("items"):
        registry.register(FavoritesProvider(cache=cache))

    gpu_client = None
    if config.gpu_manager is not None:
        gpu_client = GpuManagerClient(config.gpu_manager.url)

    return create_app(cache=cache, config=config, registry=registry, gpu_client=gpu_client)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="home-player-backend")
    parser.add_argument(
        "--config",
        type=Path,
        default=DEFAULT_CONFIG_PATH,
        help="Path to config.yaml (default: %(default)s)",
    )
    return parser.parse_args(argv)


def cli(argv: list[str] | None = None):
    import uvicorn
    args = parse_args(argv)
    app = build_app(args.config)
    cfg = app.state.config.backend
    logger.info("Binding Home Player backend to %s", cfg.bind_summary())
    uvicorn.run(app, host=cfg.host, port=cfg.port)
