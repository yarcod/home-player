from __future__ import annotations

import asyncio
import logging
import re
import time
from datetime import datetime, timezone
from urllib.parse import quote

import httpx

from home_player.genres import canonical_genres, genre_key
from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)

# Art is asked for at the size the TV shows it, not as stored: originals run to
# 4K backdrops and 2000x3000 posters, and on an iGPU box every decoded image is
# held in system RAM. The TV draws at 1920x1080; the backdrop fills it.
BACKDROP_WIDTH = 1920
POSTER_WIDTH = 600
LOGO_WIDTH = 800

# Bitrate ceiling sent in PlaybackInfo. LAN-sized: high enough that no local
# source ever gets quality-capped, low enough to be a sane remote default.
_MAX_STREAMING_BITRATE = 120_000_000

# Resume thresholds mirroring Jellyfin's own: near the end counts as watched,
# and the first couple of minutes shouldn't create a resume point.
_MIN_RESUME_TICKS = 3 * 60 * 10_000_000  # 3 minutes
_PLAYED_FRACTION = 0.9

# What every item request asks for beyond Jellyfin's defaults. CommunityRating,
# OfficialRating, UserData and the season/episode numbers come back unasked
# (verified live on 12.4); Genres and Overview don't.
_ITEM_FIELDS = "Overview,Genres"

# The whole-library lists behind the Movies and TV sections.
_LIBRARY_TYPES = {"movie": "Movie", "series": "Series"}
_LIBRARY_TTL_SECONDS = 300
# How long to lean on a stale list after a failed refetch. Without this, paging
# through an outage would wait out the upstream on every single page.
_LIBRARY_RETRY_SECONDS = 30


def _user_data_update(position_ticks: int, runtime_ticks: int) -> dict:
    # LastPlayedDate is required for the item to appear in Jellyfin's Resume
    # (Continue Watching) list — a bare position update never surfaces there.
    now = datetime.now(timezone.utc).isoformat().replace("+00:00", "Z")
    if runtime_ticks and position_ticks >= runtime_ticks * _PLAYED_FRACTION:
        return {"Played": True, "PlaybackPositionTicks": 0, "LastPlayedDate": now}
    if position_ticks < _MIN_RESUME_TICKS:
        return {"PlaybackPositionTicks": 0}
    return {"PlaybackPositionTicks": position_ticks, "LastPlayedDate": now}


# Subtitle codecs deliverable as external text tracks (mirrors the
# SubtitleProfiles declared in resolve_stream). Anything else is bitmap
# (PGS/DVDSUB) and can only be burned in server-side.
_TEXT_SUBTITLE_CODECS = {"vtt", "webvtt", "srt", "subrip", "ass", "ssa"}


def _subtitle_tracks(item_id: str, source: dict) -> list[dict]:
    tracks = []
    for stream in source.get("MediaStreams") or []:
        if stream.get("Type") != "Subtitle":
            continue
        codec = (stream.get("Codec") or "").lower()
        is_text = codec in _TEXT_SUBTITLE_CODECS
        url = None
        if is_text:
            # Server-side conversion to VTT — what <track> elements can render.
            url = (
                f"/stream/jellyfin/Videos/{item_id}/{source['Id']}"
                f"/Subtitles/{stream['Index']}/Stream.vtt"
            )
        tracks.append({
            "index": stream["Index"],
            "language": stream.get("Language"),
            "title": stream.get("DisplayTitle"),
            "codec": stream.get("Codec"),
            "is_text": is_text,
            "url": url,
        })
    return tracks


def _audio_tracks(source: dict) -> list[dict]:
    return [
        {
            "index": stream["Index"],
            "language": stream.get("Language"),
            "title": stream.get("DisplayTitle"),
            "channels": stream.get("Channels"),
            "codec": stream.get("Codec"),
        }
        for stream in source.get("MediaStreams") or []
        if stream.get("Type") == "Audio"
    ]


def _video_frame_rate(source: dict) -> float | None:
    """The video stream's frame rate, so the TV can be switched to suit it."""
    for stream in source.get("MediaStreams") or []:
        if stream.get("Type") == "Video":
            return stream.get("RealFrameRate") or stream.get("AverageFrameRate")
    return None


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


def _episode_metadata(raw: dict) -> dict:
    # Numbers tested against None: season 0 (specials) and episode 0 are real.
    metadata = {
        key: raw[source]
        for key, source in (
            ("series_id", "SeriesId"),
            ("season_number", "ParentIndexNumber"),
            ("episode_number", "IndexNumber"),
        )
        if raw.get(source) is not None
    }
    name = raw.get("Name")
    if name and not _looks_like_filename(name):
        metadata["episode_title"] = name
    return metadata


# A name that says nothing "Season N" doesn't, or is simply wrong: live, these
# disagree with ParentIndexNumber ("Season 11" on episodes of season 2).
_GENERIC_SEASON_NAME = re.compile(r"season\s+(\d+|unknown)", re.IGNORECASE)


def _season_name(names: set[str | None]) -> str | None:
    """Jellyfin's SeasonName if it's better than the plain title, else None.

    SeasonName is often the folder an episode happens to sit in, so live it can
    be a release filename or differ per episode ("E01 The Red Serpent"). Only a
    single name shared by the whole season is a name for the season.
    """
    if len(names) == 1:
        name = next(iter(names))
        if name and not _GENERIC_SEASON_NAME.fullmatch(name) and not _looks_like_filename(name):
            return name
    return None


def _season_title(number: int, names: set[str | None]) -> str:
    return _season_name(names) or ("Specials" if number == 0 else f"Season {number}")


def _group_seasons(episodes: list[dict]) -> list[tuple[int, str, list[dict]]]:
    """(number, title, ordered raw episodes) per season, with specials last."""
    # Episodes with no season number are stray extras next to real seasons, but
    # are the entire show when nothing has one (live: a miniseries in one folder).
    unnumbered = 0 if any(e.get("ParentIndexNumber") is not None for e in episodes) else 1
    groups: dict[int, list[dict]] = {}
    for episode in episodes:
        number = episode.get("ParentIndexNumber")
        groups.setdefault(unnumbered if number is None else number, []).append(episode)
    return [
        (
            number,
            _season_title(number, {e.get("SeasonName") for e in groups[number]}),
            sorted(
                groups[number],
                key=lambda e: (e.get("IndexNumber") is None, e.get("IndexNumber") or 0),
            ),
        )
        for number in sorted(groups, key=lambda n: (n == 0, n))
    ]


def _external_ids(items: list[dict]) -> set[str]:
    """Namespaced `tmdb:<id>` / `tvdb:<id>` for raw Jellyfin items."""
    ids: set[str] = set()
    for item in items:
        provider_ids = item.get("ProviderIds") or {}
        # Jellyfin has shipped both "Tmdb" and "TMDB" over the years.
        for key, value in provider_ids.items():
            source = key.lower()
            if source in ("tmdb", "tvdb") and value:
                ids.add(f"{source}:{value}")
    return ids


class JellyfinProvider(Provider):
    id = "jellyfin"
    poll_interval = 30

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self._token = config["api_token"]
        self._user_id = config["user_id"]
        self._genre_rows = config.get("genre_rows", [])
        # 12.x answers 401 to the older X-Emby-Token.
        self._headers = {"Authorization": f'MediaBrowser Token="{self._token}"'}
        self._client = httpx.AsyncClient(base_url=self._url, headers=self._headers, timeout=10)
        self._clock = time.monotonic
        # kind -> (items, monotonic time they stop being fresh).
        self._library_cache: dict[str, tuple[list[Item], float]] = {}
        # kind -> the fetch in flight, shared by everyone who wants that list.
        self._library_fetches: dict[str, asyncio.Task] = {}
        # The external id set of the whole library: (ids, fresh until).
        self._ids_cache: tuple[set[str], float] | None = None
        self._ids_fetch: asyncio.Task | None = None

    def _report_auth(self, play_session_id: str) -> str:
        # /Sessions/Playing* requires a device identity: with a bare token
        # the live server hangs the request indefinitely.
        # The DeviceId must be per play session: a shared one coalesces all
        # playbacks into a single Jellyfin session, whose delayed session
        # flush then overwrites item UserData with stale positions from the
        # previously played item (verified live: a movie's 600s resume point
        # was rewritten seconds after an episode's stopped report).
        return (
            f'MediaBrowser Token="{self._token}", Client="HomePlayer", '
            f'Device="Backend", DeviceId="homeplayer-backend-{play_session_id}", Version="1.0"'
        )

    async def teardown(self) -> None:
        for fetch in self._library_fetches.values():
            fetch.cancel()
        if self._ids_fetch is not None:
            self._ids_fetch.cancel()
        await self._client.aclose()

    async def poll(self) -> list[Row]:
        rows: list[Row] = []
        rows.extend(await self._fetch_continue_watching())
        rows.extend(await self._fetch_up_next())
        rows.extend(await self._fetch_recently_added())
        for genre in self._genre_rows:
            rows.extend(await self._fetch_genre(genre))
        return rows

    async def watched_ids(self) -> set[str]:
        """External ids of everything already watched, for the upcoming rows.

        Namespaced (`tmdb:438631`, `tvdb:121361`) so a movie's TMDB id can
        never collide with a series' TVDB id in one set.

        A lookup rather than a row, so it does not go through the cache. Any
        failure yields an empty set: that degrades to showing an arrived title
        one poll longer, where raising would take down the whole poll and an
        optimistic guess would hide something still on its way.
        """
        try:
            data = await self._get(
                f"/Users/{self._user_id}/Items",
                Recursive="true",
                IncludeItemTypes="Movie,Series",
                Filters="IsPlayed",
                Fields="ProviderIds",
                Limit=500,
            )
            items = data["Items"]
        except Exception:
            logger.warning("Jellyfin watched lookup failed; treating as nothing watched")
            return set()

        return _external_ids(items)

    async def library(self, kind: str) -> list[Item]:
        """Everything of one kind ("movie" or "series"), in no promised order.

        A lookup rather than a row: hundreds of titles must not be paid for on
        every poll, and each page of a list must not refetch all of it. Raises
        only when the upstream fails with no earlier list to fall back on.
        """
        held = self._library_cache.get(kind)
        if held is not None and self._clock() < held[1]:
            return list(held[0])
        fetch = self._library_fetches.get(kind)
        if fetch is None:
            fetch = asyncio.create_task(self._refresh_library(kind))
            self._library_fetches[kind] = fetch
            fetch.add_done_callback(lambda _: self._library_fetches.pop(kind, None))
        # Shielded: one client walking away must not cancel the fetch the
        # others are waiting on.
        return list(await asyncio.shield(fetch))

    async def search(self, query: str, limit: int = 30) -> list[Item]:
        """Movies and series matching a search term. Raises on upstream failure."""
        data = await self._get(
            f"/Users/{self._user_id}/Items",
            searchTerm=query,
            IncludeItemTypes="Movie,Series",
            Recursive="true",
            Fields="ProviderIds,Overview",
            Limit=limit,
        )
        return [self._map_item(i) for i in data["Items"]]

    async def library_ids(self) -> set[str]:
        """Namespaced external ids of every movie and series in the library.

        Cached like `library()`. Raises only when the upstream fails with no
        earlier set to fall back on.
        """
        held = self._ids_cache
        if held is not None and self._clock() < held[1]:
            return set(held[0])
        if self._ids_fetch is None:
            self._ids_fetch = asyncio.create_task(self._refresh_library_ids())
            self._ids_fetch.add_done_callback(lambda _: setattr(self, "_ids_fetch", None))
        return set(await asyncio.shield(self._ids_fetch))

    async def _refresh_library_ids(self) -> set[str]:
        try:
            data = await self._get(
                "/Items",
                userId=self._user_id,
                recursive="true",
                includeItemTypes="Movie,Series",
                fields="ProviderIds",
            )
            ids = _external_ids(data["Items"])
        except Exception:
            held = self._ids_cache
            if held is None:
                raise
            logger.warning("Jellyfin id list refetch failed; serving the stale set", exc_info=True)
            self._ids_cache = (held[0], self._clock() + _LIBRARY_RETRY_SECONDS)
            return held[0]
        self._ids_cache = (ids, self._clock() + _LIBRARY_TTL_SECONDS)
        return ids

    async def _refresh_library(self, kind: str) -> list[Item]:
        try:
            data = await self._get(
                "/Items",
                userId=self._user_id,
                recursive="true",
                includeItemTypes=_LIBRARY_TYPES[kind],
                sortBy="SortName",
                fields=_ITEM_FIELDS,
            )
            items = [self._map_item(i) for i in data["Items"]]
        except Exception:
            held = self._library_cache.get(kind)
            if held is None:
                raise
            logger.warning("Jellyfin %s list refetch failed; serving the stale list", kind, exc_info=True)
            self._library_cache[kind] = (held[0], self._clock() + _LIBRARY_RETRY_SECONDS)
            return held[0]
        self._library_cache[kind] = (items, self._clock() + _LIBRARY_TTL_SECONDS)
        return items

    async def series_detail(self, series_id: str) -> dict | None:
        """One series with its episodes by season, or None if there's no such series.

        Raises when the upstream fails, except for next-up, which the screen
        can do without.
        """
        series_path = quote(series_id, safe="")
        try:
            series = await self._get(f"/Items/{series_path}", userId=self._user_id)
        except httpx.HTTPStatusError as exc:
            # 404 for an unknown id, 400 for one that isn't even id-shaped.
            if exc.response.status_code in (400, 404):
                return None
            raise
        # The all-zero id answers 200 with the "Media Folders" root.
        if series.get("Type") != "Series":
            return None
        episodes, next_up = await asyncio.gather(
            self._get(
                f"/Shows/{series_path}/Episodes",
                userId=self._user_id,
                fields=_ITEM_FIELDS,
                # Placeholders for episodes that aren't on disk can't be played.
                isMissing="false",
            ),
            self._next_up_id(series_id),
        )
        return {
            "series": self._map_item(series),
            "seasons": [
                {
                    "number": number,
                    "title": title,
                    # Home Player made this title up (Season N / Specials), so a
                    # client may say it in its own language.
                    "title_generated": _season_name({e.get("SeasonName") for e in raws}) is None,
                    "episodes": [self._map_item(e) for e in raws],
                }
                for number, title, raws in _group_seasons(episodes["Items"])
            ],
            "next_up": next_up,
        }

    async def _next_up_id(self, series_id: str) -> str | None:
        """The episode to continue with; the series screen must not fail because this does."""
        try:
            data = await self._get(
                "/Shows/NextUp", userId=self._user_id, seriesId=series_id, limit=1
            )
            items = data["Items"]
            return f"jellyfin:episode:{items[0]['Id']}" if items else None
        except Exception:
            logger.warning("Next-up lookup failed for series %s", series_id, exc_info=True)
            return None

    async def _get(self, path: str, **params) -> dict | list:
        resp = await self._client.get(path, params=params)
        resp.raise_for_status()
        return resp.json()

    async def resolve_stream(
        self,
        item_id: str,
        video_codecs: list[str],
        audio_codecs: list[str],
        subtitle_stream_index: int | None = None,
        audio_stream_index: int | None = None,
        media_source_id: str | None = None,
    ) -> dict:
        """Negotiate playback via PlaybackInfo with a device profile built from
        the client's decodable codecs, so the server stream-copies (remuxes)
        instead of transcoding whenever the receiver can decode the source."""
        vcodecs = ",".join(video_codecs)
        acodecs = ",".join(audio_codecs)
        profile = {
            "DirectPlayProfiles": [
                {"Type": "Video", "Container": "mp4,m4v", "VideoCodec": vcodecs, "AudioCodec": acodecs},
            ],
            "TranscodingProfiles": [
                {
                    "Type": "Video",
                    "Container": "mp4",  # fMP4 segments — TS can't carry hevc for hls.js
                    "Protocol": "hls",
                    "VideoCodec": vcodecs,
                    "AudioCodec": acodecs,
                    "Context": "Streaming",
                    "MinSegments": 1,
                    "BreakOnNonKeyFrames": True,
                },
            ],
            "CodecProfiles": [],
            # Text subs must be deliverable out-of-band or Jellyfin burns them
            # into the video, forcing a full re-encode even when the video
            # codec could stream-copy (TranscodeReasons=SubtitleCodecNotSupported).
            "SubtitleProfiles": [
                {"Format": fmt, "Method": "External"}
                for fmt in ("vtt", "srt", "subrip", "ass", "ssa")
            ],
        }
        body = {
            "DeviceProfile": profile,
            # High LAN ceiling: without it Jellyfin falls back to a tiny
            # default bitrate (observed 416x234 @ 256kbps).
            "MaxStreamingBitrate": _MAX_STREAMING_BITRATE,
            "AutoOpenLiveStream": False,
            "EnableDirectPlay": True,
            "EnableDirectStream": True,
        }
        if subtitle_stream_index is not None:
            # Explicit bitmap-subtitle opt-in: burn-in only exists in a
            # transcode, so direct play must be off or the selection is
            # silently dropped for direct-playable sources.
            body["SubtitleStreamIndex"] = subtitle_stream_index
            body["EnableDirectPlay"] = False
        if audio_stream_index is not None:
            # A non-default audio track only exists in a remux/transcode:
            # direct play serves the original file and silently drops the
            # selection.
            body["AudioStreamIndex"] = audio_stream_index
            body["EnableDirectPlay"] = False
        if media_source_id is not None:
            # Verified live (10.11.8): without a matching MediaSourceId in
            # the request, Jellyfin silently ignores AudioStreamIndex.
            body["MediaSourceId"] = media_source_id
        resp = await self._client.post(
            f"/Items/{item_id}/PlaybackInfo", params={"userId": self._user_id}, json=body
        )
        resp.raise_for_status()
        data = resp.json()
        sources = data.get("MediaSources") or []
        if not sources:
            raise ValueError(f"No media sources for Jellyfin item {item_id}")
        source = sources[0]
        session = {
            "play_session_id": data.get("PlaySessionId"),
            "media_source_id": source.get("Id"),
            "runtime_ticks": source.get("RunTimeTicks") or 0,
            "resume_ticks": await self._fetch_resume_ticks(item_id),
        }
        logger.info(
            "Negotiated %s: session=%s resume_ticks=%s",
            item_id, session["play_session_id"], session["resume_ticks"],
        )
        subtitles = _subtitle_tracks(item_id, source)
        tracks = {
            "subtitles": subtitles,
            "audio_tracks": _audio_tracks(source),
            # Which audio stream the negotiated job actually plays — lets the
            # client mark the active track in its picker.
            "audio_stream_index": source.get("DefaultAudioStreamIndex"),
            "frame_rate": _video_frame_rate(source),
        }
        if source.get("SupportsDirectPlay"):
            url = (
                f"/stream/jellyfin/Videos/{item_id}/stream?static=true"
                f"&api_key={self._token}&MediaSourceId={source['Id']}"
            )
            return {"url": url, "play_method": "direct", "session": session, **tracks}
        transcoding_url = source.get("TranscodingUrl")
        if not transcoding_url:
            raise ValueError(f"No playable source for Jellyfin item {item_id}")
        # Jellyfin auto-selects a subtitle track from user prefs (and ignores
        # SubtitleStreamIndex=-1). A bitmap pick (DVDSUB/PGS) means burn-in —
        # a full video re-encode on the server. Text subs are delivered as
        # external tracks instead, so drop them from the transcode job
        # entirely; the remaining params then allow plain stream copy.
        # Exception: an explicit subtitle_stream_index is the user opting
        # into exactly that burn-in — keep the params.
        if subtitle_stream_index is None:
            transcoding_url = re.sub(r"&Subtitle(StreamIndex|Method)=[^&]*", "", transcoding_url)
        return {
            "url": f"/stream/jellyfin{transcoding_url}",
            "play_method": "hls",
            "session": session,
            **tracks,
        }

    async def report_playback(
        self,
        item_id: str,
        event: str,
        position_ticks: int,
        play_session_id: str,
        media_source_id: str,
        play_method: str,
        is_paused: bool,
        runtime_ticks: int = 0,
    ) -> None:
        """Forward playback state to Jellyfin.

        Two writes are needed: the /Sessions report keeps Now Playing accurate
        and (on stop) kills the server transcode job, but an API-key session
        has no user attached, so UserData (resume position / watched state)
        must be written explicitly or Continue Watching never updates.
        """
        path = {
            "started": "/Sessions/Playing",
            "progress": "/Sessions/Playing/Progress",
            "stopped": "/Sessions/Playing/Stopped",
        }[event]
        body: dict = {
            "ItemId": item_id,
            "MediaSourceId": media_source_id,
            "PlaySessionId": play_session_id,
            "PositionTicks": position_ticks,
        }
        if event == "stopped":
            body["Failed"] = False
        else:
            body["PlayMethod"] = "DirectPlay" if play_method == "direct" else "Transcode"
            body["IsPaused"] = is_paused
            body["CanSeek"] = True
        resp = await self._client.post(
            path, json=body, headers={"Authorization": self._report_auth(play_session_id)}
        )
        resp.raise_for_status()
        if event in ("progress", "stopped"):
            update = _user_data_update(position_ticks, runtime_ticks)
            resp = await self._client.post(
                f"/UserItems/{item_id}/UserData", params={"userId": self._user_id}, json=update
            )
            resp.raise_for_status()

    async def _write_user_data(self, item_id: str, update: dict) -> None:
        resp = await self._client.post(
            f"/UserItems/{item_id}/UserData", params={"userId": self._user_id}, json=update
        )
        resp.raise_for_status()

    async def set_played(self, item_id: str, played: bool) -> None:
        """Mark an item watched or unwatched for the configured user."""
        await self._write_user_data(item_id, {"Played": played})

    async def reset_position(self, item_id: str) -> None:
        """Drop the resume point, which takes the item out of Continue Watching."""
        await self._write_user_data(item_id, {"PlaybackPositionTicks": 0})

    async def _fetch_resume_ticks(self, item_id: str) -> int:
        """Saved resume position; playback must not fail because this does."""
        try:
            data = await self._get(f"/UserItems/{item_id}/UserData", userId=self._user_id)
            return int(data.get("PlaybackPositionTicks") or 0)
        except Exception:
            logger.warning("Resume position fetch failed for %s", item_id, exc_info=True)
            return 0

    async def _fetch_continue_watching(self) -> list[Row]:
        data = await self._get(
            "/UserItems/Resume",
            userId=self._user_id,
            limit=20,
            fields=_ITEM_FIELDS,
            mediaTypes="Video",
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id="continue-watching",
            title="Continue Watching",
            title_key="row-continue-watching",
            card_style=CardStyle.LANDSCAPE_INSET,
            priority=10,
            items=items,
        )]

    async def _fetch_up_next(self) -> list[Row]:
        data = await self._get(
            "/Shows/NextUp",
            userId=self._user_id,
            limit=20,
            fields=_ITEM_FIELDS,
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id="up-next",
            title="Up Next",
            title_key="row-up-next",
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
            fields=f"{_ITEM_FIELDS},DateCreated",
        )
        if movies:
            rows.append(Row(
                id="recently-added-movies",
                title="Recently Added Movies",
                title_key="row-recently-added-movies",
                card_style=CardStyle.POSTER,
                priority=30,
                items=[self._map_item(m) for m in movies],
            ))
        episodes = await self._get(
            f"/Users/{self._user_id}/Items/Latest",
            includeItemTypes="Episode",
            limit=20,
            fields=f"{_ITEM_FIELDS},DateCreated",
        )
        if episodes:
            rows.append(Row(
                id="recently-added-episodes",
                title="Recently Added Episodes",
                title_key="row-recently-added-episodes",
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
            fields=_ITEM_FIELDS,
        )
        items = [self._map_item(i) for i in data.get("Items", [])]
        if not items:
            return []
        return [Row(
            id=f"genre:{genre.lower()}",
            title=genre,
            title_key=genre_key(genre),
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

        # Episodes have no backdrop of their own — Jellyfin's Primary for an
        # episode is a screenshot from the episode itself, which looks poor
        # blown up behind the hero. The series' fanart lives on the parent, so
        # fall back to that rather than to a still frame.
        image_url = None
        if raw.get("BackdropImageTags"):
            image_url = f"/proxy/jellyfin/Items/{item_id}/Images/Backdrop?maxWidth={BACKDROP_WIDTH}"
        elif raw.get("ParentBackdropImageTags") and raw.get("ParentBackdropItemId"):
            parent = raw["ParentBackdropItemId"]
            image_url = f"/proxy/jellyfin/Items/{parent}/Images/Backdrop?maxWidth={BACKDROP_WIDTH}"

        poster_url = None
        if raw.get("ImageTags", {}).get("Primary"):
            poster_url = f"/proxy/jellyfin/Items/{item_id}/Images/Primary?maxWidth={POSTER_WIDTH}"

        # Same reasoning for the logo: an episode has none, the series does,
        # and the hero renders a logo in place of a title when it has one.
        logo_url = None
        if raw.get("ImageTags", {}).get("Logo"):
            logo_url = f"/proxy/jellyfin/Items/{item_id}/Images/Logo?maxWidth={LOGO_WIDTH}"
        elif raw.get("ParentLogoImageTags") and raw.get("ParentLogoItemId"):
            logo_url = f"/proxy/jellyfin/Items/{raw['ParentLogoItemId']}/Images/Logo?maxWidth={LOGO_WIDTH}"

        metadata = {}
        if runtime_min:
            metadata["runtime_minutes"] = runtime_min
        year = raw.get("ProductionYear")
        if year:
            metadata["year"] = year
        overview = raw.get("Overview")
        if overview:
            metadata["description"] = overview
        # 0-10 upstream; every metadata.rating means 0-100, as game-sync's does.
        rating = raw.get("CommunityRating")
        if rating is not None:
            metadata["rating"] = round(rating * 10, 1)
        genres = raw.get("Genres")
        if genres:
            metadata["genres"] = canonical_genres(genres)
        certificate = raw.get("OfficialRating")
        if certificate:
            metadata["certificate"] = certificate
        if item_type == "episode":
            metadata.update(_episode_metadata(raw))
        if item_type in ("episode", "movie") and user_data.get("Played"):
            metadata["played"] = True

        full_id = f"jellyfin:{item_type}:{item_id}"
        actions = [
            ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS),
        ]
        # A series has nothing to play itself: it opens its seasons screen.
        if item_type != "series":
            # Playback is negotiated at play time via /play (PlaybackInfo + device
            # profile) so the server stream-copies whatever the client can decode.
            # A pre-baked transcode URL here would force h264 for every item.
            actions.insert(0, ActionCandidate(
                type=ActionType.URL,
                value=f"/play/jellyfin/{item_id}",
                requires=Capability.PLAY_VIDEO,
            ))
        return Item(
            id=full_id,
            title=title,
            subtitle=subtitle,
            type=ItemType(item_type) if item_type in ("episode", "movie", "series") else ItemType.MOVIE,
            image_url=image_url,
            poster_url=poster_url,
            logo_url=logo_url,
            progress=progress,
            metadata=metadata,
            actions=actions,
            action=Action(type=actions[0].type, value=actions[0].value),
        )
