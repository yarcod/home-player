from __future__ import annotations

import json
import logging
from pathlib import Path

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider


logger = logging.getLogger(__name__)


def _is_absolute(path: str) -> bool:
    return path.startswith(("http://", "https://"))


# What a card calls a source, where its internal name means nothing on a TV.
_SOURCE_LABELS = {"local": "PC classic", "retroarch": "Retro", "port": "Retro"}


def _proxy_url(path: str | None) -> str | None:
    """Game-sync serves art relative to its own host; clients resolve images
    against the backend base, so route through the backend image proxy."""
    if not path:
        return None
    if _is_absolute(path):
        return path
    return f"/proxy/gamesync{path}"


class GameSyncProvider(Provider):
    id = "gamesync"
    poll_interval = 60

    # Every game the service knows about, installed or not. The homescreen row
    # is deliberately a narrower population — see poll().
    _catalogue: list[Item] = []

    async def teardown(self) -> None:
        await self._client.aclose()

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self._client = httpx.AsyncClient(base_url=self._url, timeout=10)
        self._catalogue = []
        self._store_apps: list[dict] = []
        self._vm_host = "gaming"
        self._snapshot_path: Path | None = None
        self._art_cache = None

    def use_snapshot(self, path: Path) -> None:
        """Remember the library on disk.

        game-sync runs on the gaming VM, and that being off is normal: Play wakes
        it. Without this the Games row would vanish on a backend restart, taking
        the Play button that would have woken it.
        """
        self._snapshot_path = path

    def use_art_cache(self, art_cache) -> None:
        """Copy art off the VM whenever a poll shows it's up, so that the art is
        already here by the time the VM goes off."""
        self._art_cache = art_cache

    def _mirror_art(self, games: list[dict]) -> None:
        if self._art_cache is None:
            return
        # The games on the homescreen come first: the catalogue runs to hundreds,
        # and the VM may not stay up long enough for all of them.
        ranked = sorted(games, key=lambda g: not (g.get("state") == "installed" or g.get("install")))
        self._art_cache.mirror(
            url.lstrip("/")
            for g in ranked
            for url in (g.get("cover_url"), g.get("backdrop_url"), g.get("logo_url"))
            if url and not _is_absolute(url)
        )

    def _save_snapshot(self, data: dict) -> None:
        if self._snapshot_path is None:
            return
        tmp = self._snapshot_path.with_suffix(".tmp")
        try:
            self._snapshot_path.parent.mkdir(parents=True, exist_ok=True)
            tmp.write_text(json.dumps(data))
            tmp.replace(self._snapshot_path)
        except OSError as exc:
            logger.warning("could not save the game library: %s", exc)

    def _load_snapshot(self) -> dict | None:
        if self._snapshot_path is None:
            return None
        try:
            data = json.loads(self._snapshot_path.read_text())
        except (OSError, ValueError):
            return None
        # Whatever was installing stopped with the VM.
        for game in data.get("games", []):
            game["install"] = None
        return data

    def store_apps(self) -> list[dict]:
        return list(self._store_apps)

    @property
    def vm_host(self) -> str:
        return self._vm_host

    def catalogue(self) -> list[Item]:
        """The full owned catalogue, for the browse screen."""
        return list(self._catalogue)

    async def _get(self, path: str = "/games") -> dict:
        resp = await self._client.get(path)
        resp.raise_for_status()
        return resp.json()

    async def start_install(self, game_id: str) -> dict:
        """Queue an install. `game_id` is game-sync's own id, unprefixed —
        the `gamesync:` item-id prefix is home-player's concept and is
        stripped at the API boundary."""
        resp = await self._client.post(f"/install/{game_id}")
        resp.raise_for_status()
        return resp.json()

    async def cancel_install(self, job_id: str) -> None:
        resp = await self._client.delete(f"/install/{job_id}")
        resp.raise_for_status()

    async def list_jobs(self) -> list[dict]:
        resp = await self._client.get("/installs")
        resp.raise_for_status()
        return resp.json().get("jobs", [])

    async def playing(self) -> dict:
        """What game-sync says the launched game is doing: `{"game_id",
        "phase", "since"}`, or `{"phase": "idle"}`. Polled often while a game
        streams, so it gives up quickly on a PC that's off."""
        resp = await self._client.get("/playing", timeout=2)
        resp.raise_for_status()
        return resp.json()

    async def poll(self) -> list[Row]:
        try:
            data = await self._get()
        except httpx.HTTPError:
            data = self._load_snapshot()
            if data is None:
                raise
        else:
            self._save_snapshot(data)
            self._mirror_art(data.get("games", []))
        vm_host = data.get("vm_hostname", "gaming")
        games = data.get("games", [])
        self._vm_host = vm_host
        self._store_apps = data.get("store_apps", [])

        self._catalogue = [self._item_for(g, vm_host) for g in games]

        # The homescreen row is not the catalogue: a few hundred owned titles
        # scrolling past the installed ones would bury the fast path. An
        # install in flight joins the row anyway, so progress stays watchable
        # without navigating to browse.
        items = [
            item for item in self._catalogue
            if item.metadata.get("state") == "installed" or item.metadata.get("install")
        ]

        if not items:
            return []
        return [Row(
            id="games",
            title="Games",
            title_key="row-games",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=50,
            items=items,
        )]

    def _item_for(self, g: dict, vm_host: str) -> Item:
        """Map one game-sync game onto an Item.

        Shared by the row and the catalogue so art, enrichment and actions
        behave identically wherever a game is rendered.
        """
        state = g.get("state", "not_installed")
        sunshine_app = g.get("sunshine_app_name")
        full_id = f"gamesync:{g['id']}"
        details_candidate = ActionCandidate(
            type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
        )

        if state == "installed" and sunshine_app:
            candidates = [
                ActionCandidate(
                    type=ActionType.MOONLIGHT,
                    value=f"{vm_host}\t{sunshine_app}",
                    requires=Capability.MOONLIGHT,
                ),
                details_candidate,
            ]
        else:
            candidates = [details_candidate]

        metadata = {
            "state": state,
            "gpu_profile": g.get("gpu_profile_recommended"),
            "source": g.get("source"),
            "has_backdrop": bool(g.get("backdrop_url")),
        }
        if g.get("description"):
            metadata["description"] = g["description"]
        if g.get("genres"):
            metadata["genres"] = g["genres"]
        if g.get("release_year"):
            metadata["year"] = g["release_year"]
        if g.get("rating") is not None:
            metadata["rating"] = g["rating"]
        if g.get("last_played"):
            metadata["last_played"] = g["last_played"]
        if g.get("first_seen"):
            metadata["added_at"] = g["first_seen"]
        # Only present while a job is in flight, so the UI can treat presence
        # as "this game is busy" without inspecting the state string.
        if g.get("install"):
            metadata["install"] = g["install"]

        cover = _proxy_url(g.get("cover_url"))
        return Item(
            id=full_id,
            title=g["name"],
            subtitle=_SOURCE_LABELS.get(g.get("source", ""), g.get("source", "").capitalize()),
            type=ItemType.GAME,
            image_url=_proxy_url(g.get("backdrop_url")) or cover,
            poster_url=cover,
            logo_url=_proxy_url(g.get("logo_url")),
            metadata=metadata,
            actions=candidates,
            action=Action(type=candidates[0].type, value=candidates[0].value),
        )
