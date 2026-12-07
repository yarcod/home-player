"""Pure helpers for search: matching, ranking, wish scoring and age ladder."""

import math
import re
import unicodedata
from datetime import date

from .models import Item, ItemType

# Wish score weights, to tune.
POPULARITY_WEIGHT = 1.0
VOTES_WEIGHT = 0.5
RECENCY_WEIGHT = 3.0
RECENCY_DECAY_YEARS = 3.0

# Swedish age ladder, lowest to highest.
_LADDER = ["Btl", "7", "11", "15", "18"]
_US_TO_SE = {
    "G": "Btl",
    "TV-Y": "Btl",
    "TV-G": "Btl",
    "TV-Y7": "7",
    "PG": "11",
    "TV-PG": "11",
    "PG-13": "15",
    "TV-14": "15",
    "R": "18",
    "NC-17": "18",
    "TV-MA": "18",
}


def fold(text: str) -> str:
    """Strip accents, casefold and collapse whitespace."""
    decomposed = unicodedata.normalize("NFKD", text)
    stripped = "".join(c for c in decomposed if not unicodedata.combining(c))
    return " ".join(stripped.casefold().split())


def match_tier(query: str, title: str) -> int | None:
    """0 exact, 1 prefix, 2 word prefix, 3 substring, None no match."""
    q, t = fold(query), fold(title)
    if not q or q not in t:
        return None
    if t == q:
        return 0
    if t.startswith(q):
        return 1
    if re.search(r"(?<!\w)" + re.escape(q), t):
        return 2
    return 3


def _group(item: Item) -> int:
    if item.type in (ItemType.MOVIE, ItemType.SERIES):
        return 0
    if item.type == ItemType.GAME:
        return 1
    if item.type == ItemType.APP:
        return 2
    return 3


def rank_local(query: str, items: list[Item]) -> list[Item]:
    """Matching items: movie/series, game, app, other; then tier, then title."""
    scored = []
    for item in items:
        tier = match_tier(query, item.title)
        if tier is not None:
            scored.append((_group(item), tier, fold(item.title), item))
    scored.sort(key=lambda s: s[:3])
    return [s[3] for s in scored]


def wish_score(
    popularity: float, vote_count: int, released: str | None, today: date
) -> float:
    """Higher is better: log popularity and votes plus a recency boost."""
    score = POPULARITY_WEIGHT * math.log1p(max(popularity, 0.0))
    score += VOTES_WEIGHT * math.log1p(max(vote_count, 0))
    try:
        age_years = (today - date.fromisoformat((released or "")[:10])).days / 365.25
    except ValueError:
        return score
    score += RECENCY_WEIGHT * math.exp(-max(age_years, 0.0) / RECENCY_DECAY_YEARS)
    return score


def certification_allows(rating: str | None, limit: str) -> bool:
    """Whether a rating is at or below the limit on the Swedish ladder."""
    if rating is None:
        return False
    key = rating.strip()
    level = _US_TO_SE.get(key.upper(), key if key in _LADDER else None)
    if level is None or limit not in _LADDER:
        return False
    return _LADDER.index(level) <= _LADDER.index(limit)
