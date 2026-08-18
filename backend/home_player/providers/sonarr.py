from __future__ import annotations

from datetime import datetime, timedelta, timezone

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.providers import Provider


class SonarrProvider(Provider):
    id = "sonarr"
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

    async def poll(self) -> list[Row]:
        now = datetime.now(timezone.utc)
        start = now.strftime("%Y-%m-%d")
        end = (now + timedelta(days=14)).strftime("%Y-%m-%d")
        data = await self._get("/api/v3/calendar", start=start, end=end)

        items = []
        for ep in data:
            series = ep.get("series", {})
            series_title = series.get("title", "Unknown")
            s_num = ep.get("seasonNumber", "?")
            e_num = ep.get("episodeNumber", "?")
            air_date = ep.get("airDateUtc", "")[:10]

            series_id = ep.get("seriesId")
            images = series.get("images", [])
            poster = next(
                (f"/proxy/sonarr/api/v3/mediacover/{series_id}/poster.jpg"
                 for i in images if i["coverType"] == "poster"),
                None,
            )
            fanart = next(
                (f"/proxy/sonarr/api/v3/mediacover/{series_id}/fanart.jpg"
                 for i in images if i["coverType"] == "fanart"),
                None,
            )

            metadata = {
                "air_date": air_date,
                "status": "downloaded" if ep.get("hasFile") else "pending",
            }
            # Identity for the upcoming composer: series-level, since that is
            # what a request is for. Absent rather than null when upstream
            # omits it — a missing id means "never merge this".
            if series.get("tvdbId"):
                metadata["tvdb_id"] = series["tvdbId"]
            if series.get("tmdbId"):
                metadata["tmdb_id"] = series["tmdbId"]
            if air_date:
                metadata["expected_at"] = air_date

            full_id = f"sonarr:episode:{ep['id']}"
            items.append(Item(
                id=full_id,
                title=series_title,
                subtitle=f"S{s_num} E{e_num} · {ep.get('title', '')}",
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
            id="upcoming-episodes",
            title="Upcoming Episodes",
            card_style=CardStyle.LANDSCAPE,
            priority=60,
            items=items,
        )]
