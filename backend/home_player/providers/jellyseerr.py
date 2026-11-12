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


class JellyseerrProvider(Provider):
    id = "jellyseerr"
    poll_interval = 300

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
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
