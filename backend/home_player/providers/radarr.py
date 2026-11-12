from __future__ import annotations

import logging

from datetime import datetime, timedelta, timezone

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider

logger = logging.getLogger(__name__)


class RadarrProvider(Provider):
    id = "radarr"
    poll_interval = 900

    async def setup(self, config: dict) -> None:
        self._url = config["url"]
        self._token = config["api_token"]
        self._client = httpx.AsyncClient(
            base_url=self._url,
            headers={"X-Api-Key": self._token},
            timeout=10,
        )

    async def _get(self, path: str, **params) -> list:
        resp = await self._client.get(path, params=params)
        resp.raise_for_status()
        return resp.json()

    async def teardown(self) -> None:
        await self._client.aclose()

    async def _queued_movie_ids(self) -> set[int]:
        """Movie ids Radarr is actively fetching.

        Without this "not here yet" is indistinguishable from "downloading
        right now", which is the difference between waiting patiently and
        wondering whether something is broken.
        """
        try:
            queue = await self._get("/api/v3/queue", pageSize=200)
        except Exception:
            logger.warning("Radarr queue lookup failed; treating nothing as downloading")
            return set()
        ids = set()
        for record in queue.get("records", []) if isinstance(queue, dict) else []:
            movie_id = (record.get("movie") or {}).get("id") or record.get("movieId")
            if movie_id:
                ids.add(movie_id)
        return ids

    async def poll(self) -> list[Row]:
        now = datetime.now(timezone.utc)
        start = now.strftime("%Y-%m-%d")
        end = (now + timedelta(days=30)).strftime("%Y-%m-%d")
        data = await self._get("/api/v3/calendar", start=start, end=end)
        queued = await self._queued_movie_ids()

        items = []
        for movie in data:
            movie_id = movie["id"]
            images = movie.get("images", [])
            poster = next(
                (f"/proxy/radarr/api/v3/mediacover/{movie_id}/poster.jpg"
                 for i in images if i["coverType"] == "poster"),
                None,
            )
            fanart = next(
                (f"/proxy/radarr/api/v3/mediacover/{movie_id}/fanart.jpg"
                 for i in images if i["coverType"] == "fanart"),
                None,
            )

            release_date = (
                movie.get("digitalRelease") or movie.get("physicalRelease") or ""
            )[:10]

            metadata = {
                "year": movie.get("year"),
                "status": "downloaded" if movie.get("hasFile") else "pending",
            }
            # Identity for the upcoming composer. Absent rather than null when
            # upstream omits it: a missing id means "never merge this", and a
            # null would have to be special-cased at every read.
            if movie.get("tmdbId"):
                metadata["tmdb_id"] = movie["tmdbId"]
            if release_date:
                metadata["expected_at"] = release_date

            # Why it is not here yet, in the same vocabulary Seerr uses. Radarr
            # knows the difference between "not out", "fetching" and "looking
            # and finding nothing", and only the last of those is worth
            # wondering about.
            if movie.get("hasFile"):
                metadata["request_state"] = "available"
            elif movie["id"] in queued:
                metadata["request_state"] = "downloading"
            elif movie.get("isAvailable") and movie.get("monitored"):
                metadata["request_state"] = "searching"

            full_id = f"radarr:movie:{movie['id']}"
            items.append(Item(
                id=full_id,
                title=movie.get("title", "Unknown"),
                subtitle=release_date if release_date else None,
                type=ItemType.UPCOMING,
                image_url=fanart,
                poster_url=poster,
                metadata=metadata,
                actions=[ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS)],
                action=Action(type=ActionType.DETAILS, value=full_id),
            ))

        if not items:
            return []
        return [Row(
            id="upcoming-movies",
            title="Upcoming Movies",
            title_key="row-upcoming-movies",
            card_style=CardStyle.POSTER,
            priority=70,
            items=items,
        )]
