from __future__ import annotations

import logging
import re
from datetime import datetime, timedelta, timezone

import httpx

from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row
from home_player.downloads import progress_by_identity
from home_player.providers import Provider

logger = logging.getLogger(__name__)

# What upstream writes in the title field before an episode has a name. Sonarr
# reports "TBA" verbatim, and a bare "Episode 4" only repeats the numbering.
_PLACEHOLDER_TITLE = re.compile(r"(tba|tbd|to be announced|episode\s*\d+)?", re.IGNORECASE)

# A series joins the row when something of it is this close...
_SHOW_WITHIN_DAYS = 14
# ...but its card counts further ahead, or a weekly show would claim to have
# only the two episodes that happen to fall inside the row's window.
_COUNT_WITHIN_DAYS = 90


def _now() -> datetime:
    return datetime.now(timezone.utc)


def _air_date(episode: dict) -> str:
    return (episode.get("airDateUtc") or "")[:10]


def _real_title(episode: dict) -> str | None:
    title = (episode.get("title") or "").strip()
    return None if _PLACEHOLDER_TITLE.fullmatch(title) else title


def _describe(episodes: list[dict]) -> str:
    """What a series card stands for, in the words a person would use."""
    if len(episodes) == 1:
        episode = episodes[0]
        numbering = f"S{episode.get('seasonNumber', '?')} E{episode.get('episodeNumber', '?')}"
        title = _real_title(episode)
        return f"{numbering} · {title}" if title else numbering
    seasons = {episode.get("seasonNumber") for episode in episodes}
    grouping = f"Season {seasons.pop()}" if len(seasons) == 1 else f"{len(seasons)} seasons"
    return f"{grouping}, {len(episodes)} episodes"


def _series_item(series_id: int, episodes: list[dict]) -> Item:
    """One card for everything a series has on the calendar.

    A whole season can drop on one day, and a row of identical cards says less
    than one card that counts them. While any episode is still to come, the
    card is about those: the ones already here are in the library, and letting
    them speak would call the series arrived with most of it still ahead.
    """
    series = episodes[0]["series"]
    to_come = [episode for episode in episodes if not episode.get("hasFile")]
    described = sorted(
        to_come or episodes,
        key=lambda e: (_air_date(e), e.get("seasonNumber", 0), e.get("episodeNumber", 0)),
    )
    air_date = _air_date(described[0])

    images = series.get("images", [])
    poster = next(
        (f"/proxy/sonarr/api/v3/mediacover/{series_id}/poster-500.jpg"
         for i in images if i["coverType"] == "poster"),
        None,
    )
    fanart = next(
        (f"/proxy/sonarr/api/v3/mediacover/{series_id}/fanart-1280.jpg"
         for i in images if i["coverType"] == "fanart"),
        None,
    )

    seasons = {episode.get("seasonNumber") for episode in described}
    metadata = {
        "air_date": air_date,
        "status": "pending" if to_come else "downloaded",
        # The composer reads this: a series with episodes ahead is not an
        # arrival, whatever another source says about the part already out.
        "episodes_to_come": len(to_come),
    }
    # What the subtitle counts, for clients that word it themselves. A single
    # episode's subtitle (S2 E3 · Title) is not a count, so it carries none.
    if len(described) > 1:
        metadata["episode_count"] = len(described)
        metadata["season_count"] = len(seasons)
        if len(seasons) == 1:
            metadata["season_number"] = next(iter(seasons))
    # Identity for the upcoming composer: series-level, since that is
    # what a request is for. Absent rather than null when upstream
    # omits it — a missing id means "never merge this".
    if series.get("tvdbId"):
        metadata["tvdb_id"] = series["tvdbId"]
    if series.get("tmdbId"):
        metadata["tmdb_id"] = series["tmdbId"]
    if air_date:
        metadata["expected_at"] = air_date

    full_id = f"sonarr:series:{series_id}"
    return Item(
        id=full_id,
        title=series["title"],
        subtitle=_describe(described),
        type=ItemType.UPCOMING,
        image_url=fanart,
        poster_url=poster,
        metadata=metadata,
        actions=[ActionCandidate(type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value=full_id),
    )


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

    async def _queue_records(self) -> list[dict]:
        """Episodes Sonarr is fetching right now, each with series and episode attached."""
        queue = await self._get("/api/v3/queue", pageSize=200,
                                includeSeries="true", includeEpisode="true")
        return list(queue.get("records", [])) if isinstance(queue, dict) else []

    async def queue_progress(self) -> dict[str, dict]:
        """Progress per series, keyed as the upcoming composer keys it."""
        def key(record: dict) -> str | None:
            tvdb = (record.get("series") or {}).get("tvdbId")
            return f"tvdb:{tvdb}" if tvdb else None
        return progress_by_identity((key(r), r) for r in await self._queue_records())

    async def poll(self) -> list[Row]:
        now = _now()
        start = now.strftime("%Y-%m-%d")
        end = (now + timedelta(days=_COUNT_WITHIN_DAYS)).strftime("%Y-%m-%d")
        show_until = (now + timedelta(days=_SHOW_WITHIN_DAYS)).strftime("%Y-%m-%d")
        # The series is opt-in here, and carries the title, art and ids.
        data = await self._get("/api/v3/calendar", start=start, end=end, includeSeries="true")

        by_series: dict[int, list[dict]] = {}
        for episode in data:
            series_id = episode.get("seriesId")
            # A card with no title is useless, so it is not shown at all.
            if not series_id or not (episode.get("series") or {}).get("title"):
                logger.warning("Sonarr calendar entry %s has no series; skipping", episode.get("id"))
                continue
            by_series.setdefault(series_id, []).append(episode)

        try:
            records = await self._queue_records()
        except Exception:
            logger.warning("Sonarr queue lookup failed; treating nothing as downloading")
            records = []
        # Episodes coming down now belong on the row whatever their air date:
        # a back-catalogue season grabbed today is as much "on its way".
        queued: dict[int, list[dict]] = {}
        for record in records:
            series, episode = record.get("series"), record.get("episode")
            series_id = record.get("seriesId") or (series or {}).get("id")
            if not series_id or not (series or {}).get("title") or not episode:
                continue
            queued.setdefault(series_id, []).append({**episode, "series": series, "hasFile": False})

        items = []
        for series_id, episodes in by_series.items():
            if series_id in queued or any(_air_date(e) <= show_until for e in episodes):
                items.append(_series_item(series_id, episodes))
        for series_id, episodes in queued.items():
            if series_id not in by_series:
                items.append(_series_item(series_id, episodes))
        for item in items:
            if int(item.id.rsplit(":", 1)[1]) in queued:
                item.metadata["request_state"] = "downloading"

        if not items:
            return []
        return [Row(
            id="upcoming-episodes",
            title="Upcoming Episodes",
            title_key="row-upcoming-episodes",
            card_style=CardStyle.LANDSCAPE,
            priority=60,
            items=items,
        )]
