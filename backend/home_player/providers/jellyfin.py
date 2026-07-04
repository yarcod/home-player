from __future__ import annotations

import logging
import re

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)

# Release-name artifacts (resolution, codec, source tags) that mark an episode
# "Name" as a raw filename rather than a real title.
_RELEASE_TAG = re.compile(r"\b(\d{3,4}p|x26[45]|h\.?26[45]|hdtv|web-?dl|webrip|bluray|repack)\b", re.IGNORECASE)


def _looks_like_filename(name: str) -> bool:
    if _RELEASE_TAG.search(name):
        return True
    return " " not in name and name.count(".") >= 2


def _episode_subtitle(raw: dict) -> str | None:
    parts = []
    s = raw.get("ParentIndexNumber")
    e = raw.get("IndexNumber")
    se = "".join(f"{p}{n}" for p, n in (("S", s), (" E", e)) if n is not None).strip()
    if se:
        parts.append(se)
    name = raw.get("Name")
    if name and not _looks_like_filename(name):
        parts.append(name)
    return " · ".join(parts) or None


class JellyfinProvider(Provider):
    id = "jellyfin"
    poll_interval = 30

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self._token = config["api_token"]
        self._user_id = config["user_id"]
        self._genre_rows = config.get("genre_rows", [])
        self._headers = {"X-Emby-Token": self._token}
        self._client = httpx.AsyncClient(base_url=self._url, headers=self._headers, timeout=10)

    async def teardown(self) -> None:
        await self._client.aclose()

    async def poll(self) -> list[Row]:
        rows: list[Row] = []
        rows.extend(await self._fetch_continue_watching())
        rows.extend(await self._fetch_up_next())
        rows.extend(await self._fetch_recently_added())
        for genre in self._genre_rows:
            rows.extend(await self._fetch_genre(genre))
        return rows

    async def _get(self, path: str, **params) -> dict | list:
        resp = await self._client.get(path, params=params)
        resp.raise_for_status()
        return resp.json()

    async def _fetch_continue_watching(self) -> list[Row]:
        data = await self._get(
            "/UserItems/Resume",
            userId=self._user_id,
            limit=20,
            fields="Overview",
            mediaTypes="Video",
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id="continue-watching",
            title="Continue Watching",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=10,
            items=items,
        )]

    async def _fetch_up_next(self) -> list[Row]:
        data = await self._get(
            "/Shows/NextUp",
            userId=self._user_id,
            limit=20,
            fields="Overview",
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id="up-next",
            title="Up Next",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=20,
            items=items,
        )]

    async def _fetch_recently_added(self) -> list[Row]:
        rows = []
        movies = await self._get(
            f"/Users/{self._user_id}/Items/Latest",
            includeItemTypes="Movie",
            limit=20,
            fields="Overview,DateCreated",
        )
        if movies:
            rows.append(Row(
                id="recently-added-movies",
                title="Recently Added Movies",
                card_style=CardStyle.POSTER,
                priority=30,
                items=[self._map_item(m) for m in movies],
            ))
        episodes = await self._get(
            f"/Users/{self._user_id}/Items/Latest",
            includeItemTypes="Episode",
            limit=20,
            fields="Overview,DateCreated",
        )
        if episodes:
            rows.append(Row(
                id="recently-added-episodes",
                title="Recently Added Episodes",
                card_style=CardStyle.LANDSCAPE,
                priority=31,
                items=[self._map_item(e) for e in episodes],
            ))
        return rows

    async def _fetch_genre(self, genre: str) -> list[Row]:
        data = await self._get(
            f"/Users/{self._user_id}/Items",
            includeItemTypes="Movie,Series",
            genres=genre,
            sortBy="DateCreated,SortName",
            sortOrder="Descending",
            recursive=True,
            limit=30,
            fields="Overview",
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id=f"genre:{genre.lower()}",
            title=genre,
            card_style=CardStyle.POSTER,
            priority=100,
            items=items,
        )]

    def _map_item(self, raw: dict) -> Item:
        item_id = raw["Id"]
        item_type = raw.get("Type", "").lower()
        series = raw.get("SeriesName")
        title = series or raw["Name"]

        subtitle = None
        if item_type == "episode":
            subtitle = _episode_subtitle(raw)

        runtime = raw.get("RunTimeTicks")
        runtime_min = int(runtime / 600000000) if runtime else None

        user_data = raw.get("UserData", {})
        progress = None
        pct = user_data.get("PlayedPercentage")
        if pct and pct > 0:
            progress = round(pct / 100, 2)

        image_url = None
        if raw.get("BackdropImageTags"):
            image_url = f"/proxy/jellyfin/Items/{item_id}/Images/Backdrop"
        poster_url = None
        if raw.get("ImageTags", {}).get("Primary"):
            poster_url = f"/proxy/jellyfin/Items/{item_id}/Images/Primary"
        logo_url = None
        if raw.get("ImageTags", {}).get("Logo"):
            logo_url = f"/proxy/jellyfin/Items/{item_id}/Images/Logo"

        metadata = {}
        if runtime_min:
            metadata["runtime_minutes"] = runtime_min
        year = raw.get("ProductionYear")
        if year:
            metadata["year"] = year

        full_id = f"jellyfin:{item_type}:{item_id}"
        # HLS (adaptive, browser-decodable + seekable) rather than `static=true`
        # direct-play, which serves the original container (e.g. MKV) that a
        # browser <video> cannot decode. Jellyfin's master.m3u8 uses relative
        # child/segment refs, so it proxies transparently through /stream and
        # the web UI's hls.js picks it up via the `.m3u8` extension.
        stream_url = (
            f"/stream/jellyfin/Videos/{item_id}/master.m3u8"
            f"?api_key={self._token}&MediaSourceId={item_id}"
            f"&VideoCodec=h264&AudioCodec=aac"
            f"&TranscodingProtocol=hls&TranscodingContainer=ts"
        )
        actions = [
            ActionCandidate(type=ActionType.URL, value=stream_url, requires=Capability.PLAY_VIDEO),
            ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
        ]
        return Item(
            id=full_id,
            title=title,
            subtitle=subtitle,
            type=ItemType(item_type) if item_type in ("episode", "movie") else ItemType.MOVIE,
            image_url=image_url,
            poster_url=poster_url,
            logo_url=logo_url,
            progress=progress,
            metadata=metadata,
            actions=actions,
            action=Action(type=ActionType.URL, value=stream_url),
        )
