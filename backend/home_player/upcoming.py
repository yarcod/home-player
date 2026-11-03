"""Compose the upcoming rows from every source that describes them.

Four sources talk about the same titles — Radarr's calendar, Sonarr's
calendar, Seerr's requests, and Jellyfin's watch history — and none of them
can see the others. `RowCache` merges rows by id but concatenates their items,
so without this pass a requested film that Radarr is also tracking appears
twice, and one already watched never leaves at all.

Deliberately pure: rows in, rows out, watched ids passed in. No I/O and no
clock, so every rule below is table-testable.
"""
from __future__ import annotations

import logging

from home_player.models import (
    Action,
    ActionCandidate,
    ActionType,
    Capability,
    Item,
    ItemType,
    Row,
)

logger = logging.getLogger(__name__)

# Richest state wins a merge. Ordered weakest to strongest.
_STATE_RANK = {"requested": 0, "approved": 1, "downloading": 2, "available": 3}

# Values that count as "this field is empty" when merging metadata.
_EMPTY = (None, "", [], {})

DEFAULT_CAP = 10

# Set by a calendar source on a series card: how many of its episodes have yet
# to arrive. Present at all means the record speaks for the schedule.
_CALENDAR_KEY = "episodes_to_come"
_SCHEDULE_KEYS = (_CALENDAR_KEY, "expected_at", "air_date", "status")

# Prefix of the sentinel card that opens the requests overflow. Mirrors
# `browse:library` so the web needs no parallel code path for focus,
# navigation, hover, click or Select.
OVERFLOW_PREFIX = "requests:overflow"


def _overflow_sentinel(row_id: str, count: int) -> Item:
    full_id = f"{OVERFLOW_PREFIX}:{row_id}"
    return Item(
        id=full_id,
        title="Requests",
        subtitle=f"{count} waiting for approval",
        type=ItemType.UPCOMING,
        metadata={"count": count, "row_id": row_id},
        actions=[ActionCandidate(type=ActionType.DETAILS, value=full_id,
                                 requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value=full_id),
    )


def _is_requested_only(item: Item) -> bool:
    return _state(item) == "requested"


def requested_only(rows: list[Row], row_id: str) -> list[Item]:
    """The requested-but-unapproved titles held back from `row_id`.

    Served by the overflow view. Recomputed from the raw rows rather than
    stashed during composition, so the two can never disagree.
    """
    for row in rows:
        if row.id != row_id:
            continue
        merged: dict[str, Item] = {}
        out: list[Item] = []
        for item in row.items:
            if not _is_requested_only(item):
                continue
            key = identity(item)
            if key is None:
                out.append(item)
            elif key not in merged:
                merged[key] = item
                out.append(item)
        return out
    return []


def identity(item: Item) -> str | None:
    """The key two records must share to be the same title.

    Series prefer TVDB because that is Sonarr's native id and a series often
    carries both; without the preference a series and a movie sharing a TMDB
    number would collide. `None` means "never merge this" — showing one title
    twice is a much smaller failure than collapsing two unrelated ones.
    """
    metadata = item.metadata or {}
    if metadata.get("tvdb_id"):
        return f"tvdb:{metadata['tvdb_id']}"
    if metadata.get("tmdb_id"):
        return f"tmdb:{metadata['tmdb_id']}"
    return None


def _state(item: Item) -> str | None:
    return (item.metadata or {}).get("request_state")


def _rank(item: Item) -> int:
    return _STATE_RANK.get(_state(item) or "", -1)


def _merge_into(base: Item, other: Item) -> None:
    """Fold `other` into `base`, keeping the richer state and filling gaps."""
    if _rank(other) > _rank(base):
        base.metadata["request_state"] = _state(other)
    for key, value in (other.metadata or {}).items():
        if key == "request_state":
            continue
        if base.metadata.get(key) in _EMPTY and value not in _EMPTY:
            base.metadata[key] = value
    # Art and titles: whichever record actually has them.
    for field in ("image_url", "poster_url", "logo_url", "subtitle"):
        if getattr(base, field, None) in _EMPTY:
            other_value = getattr(other, field, None)
            if other_value not in _EMPTY:
                setattr(base, field, other_value)

    # A calendar is the one source that knows a series' schedule. Seerr's date
    # for a series is when it first aired, so first-come-first-kept would let
    # merge order decide between "next Thursday" and five years ago.
    if _CALENDAR_KEY in (other.metadata or {}):
        for key in _SCHEDULE_KEYS:
            if key in other.metadata:
                base.metadata[key] = other.metadata[key]
        base.subtitle = other.subtitle

    # Seerr calls a partly available series "available", which is true of the
    # part already out and false of the card, which is about what is ahead.
    if base.metadata.get(_CALENDAR_KEY) and _state(base) == "available":
        del base.metadata["request_state"]


def _is_available(item: Item) -> bool:
    """Whether this title can be watched right now.

    Seerr says so explicitly; Radarr and Sonarr say it as `hasFile`, which
    their providers already surface as `status == "downloaded"`.
    """
    metadata = item.metadata or {}
    return _state(item) == "available" or metadata.get("status") == "downloaded"


def _sort_key(index: int, item: Item) -> tuple:
    """Arrived first, then soonest expected, then undated — stable within each.

    Undated items sort last inside their tier via the empty-string sentinel
    being replaced by a high value, so a source that omits a date never
    reorders the row unpredictably.
    """
    if _is_available(item):
        return (0, "", index)
    expected = (item.metadata or {}).get("expected_at")
    if expected:
        return (1, expected, index)
    return (2, "", index)


def _apply_cap(items: list[Item], cap: int, row_id: str) -> list[Item]:
    """Trim the arrived-and-unwatched segment.

    "Stays until watched" is unbounded — request twenty films, watch none, and
    the row is twenty long. Oldest arrivals are kept, because the newest are
    the ones most likely to still be in Recently Added anyway.
    """
    arrived = [i for i in items if _is_available(i)]
    if len(arrived) <= cap:
        return items

    def arrived_at(item: Item) -> str:
        return (item.metadata or {}).get("arrived_at") or ""

    keep = set(id(i) for i in sorted(arrived, key=arrived_at)[:cap])
    dropped = len(arrived) - cap
    # Never silently: a trimmed row reads as "that is everything" when it is not.
    logger.info("%s: truncated %d arrived title(s) beyond the cap of %d",
                row_id, dropped, cap)
    return [i for i in items if not _is_available(i) or id(i) in keep]


def compose_upcoming(
    rows: list[Row],
    watched: set[str],
    celebrated: set[str] | None = None,
    cap: int = DEFAULT_CAP,
) -> list[Row]:
    """Dedup, drop, order and cap the upcoming rows. Other rows pass through."""
    celebrated = celebrated or set()
    out: list[Row] = []
    for row in rows:
        if not row.id.startswith("upcoming-"):
            out.append(row)
            continue

        merged: dict[str, Item] = {}
        standalone: list[Item] = []
        for item in row.items:
            key = identity(item)
            if key is None:
                standalone.append(item.model_copy(deep=True))
                continue
            existing = merged.get(key)
            if existing is None:
                merged[key] = item.model_copy(deep=True)
            else:
                _merge_into(existing, item)

        items = list(merged.values()) + standalone

        # The sheep detective: it is here, and it has been seen.
        items = [
            i for i in items
            if not (_is_available(i) and (identity(i) or "") in watched)
        ]

        # An arrival leaves the row, but only after the row has had one
        # chance to say it arrived. Titles already announced go quietly;
        # the rest are tagged so the client can play the send-off once and
        # then report back, which is what puts them in `celebrated`.
        items = [
            i for i in items
            if not (_is_available(i) and (identity(i) or "") in celebrated)
        ]
        for i in items:
            key = identity(i)
            # No key means no way to report the send-off, which would leave
            # the title celebrating on every load. It waits for `watched`.
            if _is_available(i) and key is not None:
                i.metadata["arrival"] = "celebrate"
                i.metadata["arrival_key"] = key

        # Requested-but-unapproved titles are the least actionable thing
        # here and can be numerous, so they move to an overflow view rather
        # than occupying the row.
        held_back = [i for i in items if _is_requested_only(i)]
        items = [i for i in items if not _is_requested_only(i)]

        items = [i for _, i in sorted(
            ((_sort_key(n, i), i) for n, i in enumerate(items)),
            key=lambda pair: pair[0],
        )]
        items = _apply_cap(items, cap, row.id)

        if held_back:
            items.append(_overflow_sentinel(row.id, len(held_back)))

        if items:
            out.append(row.model_copy(update={"items": items}))
    return out
