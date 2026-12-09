"""Seerr (formerly Jellyseerr) requests, mapped into the upcoming rows.

Requests are the one class of "coming soon" the UI never mentioned: things
someone asked for that have not been approved, grabbed or downloaded yet.

Two calls are needed per poll, not one. A request carries ids and status but
**no title** — neither the request nor its media object has one — so each is
resolved through `/api/v1/movie/{tmdbId}` or `/api/v1/tv/{tvdbId}` for the
title and art. Verified against the live instance on 2026-08-18.
"""
from __future__ import annotations

import asyncio
import logging
import time
from datetime import datetime, timezone
from urllib.parse import quote

import httpx

from home_player.models import (
    Action,
    ActionCandidate,
    ActionType,
    Capability,
    CardStyle,
    Item,
    ItemType,
    Row,
)
from home_player.providers import Provider

logger = logging.getLogger(__name__)

# TMDB's CDN, used directly: these are absolute URLs, which both the backend
# image proxy and the web's resolve_image_url leave untouched.
_IMG = "https://image.tmdb.org/t/p"

# Confirmed against the live instance 2026-08-18. `media.status` 4 is
# partially available and only ever appears on TV; it counts as available
# because some of the series is watchable, which is what the row is saying.
_MEDIA_AVAILABLE = (4, 5)
_MEDIA_PROCESSING = 3
_REQUEST_APPROVED = 2

# How many detail lookups to have in flight at once. Requests are few, but a
# household that queues thirty should not open thirty sockets at once.
_DETAIL_CONCURRENCY = 5


def request_state(request: dict) -> str:
    """Map Seerr's two status integers onto one word for the badge.

    Anything unrecognized reads as `requested`: the enums belong to upstream,
    and a value we have not seen must not take down the poll.
    """
    media = request.get("media") or {}
    media_status = media.get("status")
    if media_status in _MEDIA_AVAILABLE:
        return "available"
    if media_status == _MEDIA_PROCESSING:
        return "downloading"
    if request.get("status") == _REQUEST_APPROVED:
        return "approved"
    return "requested"


_RATING_TTL = 24 * 3600
_RATING_RETRY = 600
# How long a failed (or malformed) declined fetch is not retried.
_DECLINED_RETRY = 60
_DECLINED_STATUS = 3


def _first_rating(results: list[dict], pick) -> str | None:
    """Swedish rating if the detail has one, else the US one."""
    for country in ("SE", "US"):
        for entry in results or []:
            if entry.get("iso_3166_1") == country:
                value = pick(entry)
                if value:
                    return value
    return None


def movie_certification(detail: dict) -> str | None:
    def pick(entry):
        for rd in entry.get("release_dates") or []:
            if rd.get("certification"):
                return rd["certification"]
        return None
    return _first_rating((detail.get("releases") or {}).get("results"), pick)


def tv_rating(detail: dict) -> str | None:
    return _first_rating((detail.get("contentRatings") or {}).get("results"),
                         lambda e: e.get("rating"))


def wish_item(result: dict, state: str) -> Item | None:
    """One search result as a wish card; None if it has no title."""
    media_type = result.get("mediaType") or "movie"
    title = result.get("title") or result.get("name")
    tmdb_id = result.get("id")
    if not title or not tmdb_id:
        return None
    full_id = f"wish:{media_type}:{tmdb_id}"
    released = result.get("releaseDate") or result.get("firstAirDate") or ""
    metadata: dict = {"wish_state": state, "tmdb_id": tmdb_id}
    tvdb = (result.get("mediaInfo") or {}).get("tvdbId")
    if tvdb:
        metadata["tvdb_id"] = tvdb
    if released[:4].isdigit():
        metadata["year"] = int(released[:4])
    if result.get("overview"):
        metadata["overview"] = result["overview"]
    poster = f"{_IMG}/w342{result['posterPath']}" if result.get("posterPath") else None
    backdrop = f"{_IMG}/w780{result['backdropPath']}" if result.get("backdropPath") else None
    return Item(
        id=full_id,
        title=title,
        subtitle=released[:4] or None,
        type=ItemType.UPCOMING,
        image_url=backdrop or poster,
        poster_url=poster,
        metadata=metadata,
        actions=[ActionCandidate(type=ActionType.DETAILS, value=full_id,
                                 requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value=full_id),
    )


class JellyseerrProvider(Provider):
    id = "jellyseerr"
    poll_interval = 300

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self.max_certification = str(config.get("max_certification", "15"))
        self.decline_cooldown_days = int(config.get("decline_cooldown_days", 30))
        self.wish_user_id = config.get("wish_user_id")
        self._clock = time.monotonic
        self._now = lambda: datetime.now(timezone.utc)
        self._rating_cache: dict[tuple[str, int], tuple[str | None, float]] = {}
        self._declined_cache: tuple[dict[str, datetime], float] | None = None
        self._client = httpx.AsyncClient(
            base_url=self._url,
            headers={"X-Api-Key": config.get("api_token", "")},
            timeout=15,
        )

    async def teardown(self) -> None:
        await self._client.aclose()

    async def _get(self, path: str, **params) -> dict:
        resp = await self._client.get(path, params=params)
        resp.raise_for_status()
        return resp.json()

    async def wish(self, media_type: str, tmdb_id: int, as_user: int | None) -> int:
        """Request a title in Seerr as `as_user`; return the Seerr request id.

        Never auto-approves: the wish user's own permissions decide that.
        """
        body: dict = {"mediaType": media_type, "mediaId": tmdb_id}
        if media_type == "tv":
            body["seasons"] = "all"
        headers = {}
        if as_user is None:
            # Posting as the key's owner would auto-approve it.
            raise ValueError("a wish needs a Seerr user to be made as")
        headers["X-API-User"] = str(as_user)
        resp = await self._client.post("/api/v1/request", json=body, headers=headers)
        if resp.status_code == 409:
            return await self._existing_request_id(media_type, tmdb_id)
        resp.raise_for_status()
        return int(resp.json()["id"])

    async def _existing_request_id(self, media_type: str, tmdb_id: int) -> int:
        """Seerr answers 409 when the title is already requested; find that request."""
        detail = await self._get(f"/api/v1/{media_type}/{tmdb_id}")
        requests = (detail.get("mediaInfo") or {}).get("requests") or []
        return max(int(r["id"]) for r in requests)

    async def _detail(self, media_type: str, media_id: int) -> dict | None:
        """Title and art for one request, or None if it cannot be resolved.

        A card with no title is useless, so a failed lookup drops that one
        request rather than rendering an "Unknown" placeholder.
        """
        path = f"/api/v1/movie/{media_id}" if media_type == "movie" else f"/api/v1/tv/{media_id}"
        try:
            return await self._get(path)
        except (httpx.HTTPError, ValueError) as exc:
            logger.warning("Seerr detail lookup failed for %s %s: %s", media_type, media_id, exc)
            return None

    async def search(self, query: str) -> list[dict]:
        """Raw movie and tv hits; people are dropped. Raises if Seerr is down."""
        # Seerr answers 400 to '+' for a space and to a bare ' ! ( ), so the
        # query goes out fully percent-encoded rather than through httpx's
        # form-style params.
        resp = await self._client.get(f"/api/v1/search?query={quote(query, safe='')}&page=1")
        resp.raise_for_status()
        payload = resp.json()
        return [r for r in payload.get("results", [])
                if r.get("mediaType") in ("movie", "tv")]

    async def rating(self, media_type: str, tmdb_id: int) -> str | None:
        key = (media_type, tmdb_id)
        held = self._rating_cache.get(key)
        if held is not None and self._clock() < held[1]:
            return held[0]
        detail = await self._detail(media_type, tmdb_id)
        if detail is None:
            self._rating_cache[key] = (None, self._clock() + _RATING_RETRY)
            return None
        try:
            value = movie_certification(detail) if media_type == "movie" else tv_rating(detail)
        except (AttributeError, KeyError, TypeError) as exc:
            logger.warning("Seerr rating payload malformed for %s %s: %s", media_type, tmdb_id, exc)
            self._rating_cache[key] = (None, self._clock() + _RATING_RETRY)
            return None
        self._rating_cache[key] = (value, self._clock() + _RATING_TTL)
        return value

    async def declined(self) -> dict[str, datetime]:
        """Namespaced id -> when it was declined. Empty if Seerr cannot say."""
        if self._declined_cache is not None and self._clock() < self._declined_cache[1]:
            return self._declined_cache[0]
        out: dict[str, datetime] = {}
        try:
            # "declined" is not a filter Seerr knows (it answers 400); ask for the
            # latest changes and pick the declined ones out here.
            payload = await self._get("/api/v1/request", filter="all", sort="modified", take=100)
        except (httpx.HTTPError, ValueError) as exc:
            logger.warning("Seerr declined fetch failed: %s", exc)
            self._declined_cache = (out, self._clock() + _DECLINED_RETRY)
            return out
        try:
            for req in payload.get("results", []):
                if req.get("status") != _DECLINED_STATUS:
                    continue
                try:
                    when = datetime.fromisoformat(req["updatedAt"].replace("Z", "+00:00"))
                except (KeyError, ValueError, AttributeError):
                    continue
                media = req.get("media") or {}
                for ns in ("tmdb", "tvdb"):
                    if media.get(f"{ns}Id"):
                        key = f"{ns}:{media[f'{ns}Id']}"
                        if key not in out or when > out[key]:
                            out[key] = when
        except (AttributeError, KeyError, TypeError, ValueError) as exc:
            logger.warning("Seerr declined payload malformed: %s", exc)
            self._declined_cache = ({}, self._clock() + _DECLINED_RETRY)
            return {}
        self._declined_cache = (out, self._clock() + self.poll_interval)
        return out

    def _item(self, request: dict, detail: dict) -> Item | None:
        media = request.get("media") or {}
        media_type = media.get("mediaType") or request.get("type") or "movie"
        title = detail.get("title") or detail.get("name")
        if not title:
            return None

        tmdb_id, tvdb_id = media.get("tmdbId"), media.get("tvdbId")
        full_id = f"jellyseerr:{media_type}:{tmdb_id or tvdb_id or request.get('id')}"

        metadata: dict = {
            "request_state": request_state(request),
            "status": "pending",
        }
        if tmdb_id:
            metadata["tmdb_id"] = tmdb_id
        if tvdb_id:
            metadata["tvdb_id"] = tvdb_id
        expected = detail.get("releaseDate") or detail.get("firstAirDate")
        if expected:
            metadata["expected_at"] = expected[:10]
        by = (request.get("requestedBy") or {}).get("displayName")
        if by:
            metadata["requested_by"] = by
        if media.get("mediaAddedAt"):
            metadata["arrived_at"] = media["mediaAddedAt"]
        # Seerr already knows the library id for available media; an exact
        # join beats matching on TMDB where we have it.
        if media.get("jellyfinMediaId"):
            metadata["jellyfin_id"] = media["jellyfinMediaId"]

        poster = f"{_IMG}/w342{detail['posterPath']}" if detail.get("posterPath") else None
        backdrop = f"{_IMG}/w780{detail['backdropPath']}" if detail.get("backdropPath") else None

        return Item(
            id=full_id,
            title=title,
            subtitle=metadata.get("expected_at"),
            type=ItemType.UPCOMING,
            image_url=backdrop or poster,
            poster_url=poster,
            metadata=metadata,
            actions=[ActionCandidate(type=ActionType.DETAILS, value=full_id,
                                     requires=Capability.DETAILS)],
            action=Action(type=ActionType.DETAILS, value=full_id),
        )

    async def poll(self) -> list[Row]:
        try:
            payload = await self._get("/api/v1/request", take=100, filter="all")
            requests = payload.get("results", [])
        except (httpx.HTTPError, ValueError) as exc:
            logger.warning("Seerr request fetch failed: %s", exc)
            return []

        semaphore = asyncio.Semaphore(_DETAIL_CONCURRENCY)

        async def resolve(request: dict) -> Item | None:
            media = request.get("media") or {}
            media_type = media.get("mediaType") or request.get("type") or "movie"
            # Seerr's detail endpoints are keyed by TMDB id for both types.
            media_id = media.get("tmdbId")
            if not media_id:
                return None
            async with semaphore:
                detail = await self._detail(media_type, media_id)
            return self._item(request, detail) if detail else None

        resolved = await asyncio.gather(*(resolve(r) for r in requests))

        movies = [i for i in resolved if i and i.id.startswith("jellyseerr:movie:")]
        series = [i for i in resolved if i and not i.id.startswith("jellyseerr:movie:")]

        rows: list[Row] = []
        if movies:
            rows.append(Row(id="upcoming-movies", title="Upcoming Movies", title_key="row-upcoming-movies",
                            card_style=CardStyle.POSTER, priority=70, items=movies))
        if series:
            # A request is for a series, never for episode 4 — one card each.
            rows.append(Row(id="upcoming-episodes", title="Upcoming Episodes", title_key="row-upcoming-episodes",
                            card_style=CardStyle.LANDSCAPE, priority=75, items=series))
        return rows
