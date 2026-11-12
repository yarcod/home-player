"""One name per genre, whatever language Jellyfin stored it in.

Jellyfin keeps a genre under whatever name the metadata source gave it, so a
library refreshed in two languages lists Animation and Animerat side by side.
TMDB's TV genres also bundle two together, which here count as both. Nothing on
the server merges these, so it's done on the way out.
"""

import re

# Each genre's English name, and what else it goes by. A bundled name is listed
# under every genre it covers.
_VARIANTS: dict[str, tuple[str, ...]] = {
    "Action": ("Action & Adventure",),
    "Adventure": ("Action & Adventure", "Äventyr"),
    "Animation": ("Animerat",),
    "Comedy": ("Komedi",),
    "Crime": ("Brott", "Kriminal"),
    "Documentary": ("Dokumentär",),
    "Family": ("Familj",),
    "Fantasy": ("Sci-Fi & Fantasy",),
    "History": ("Historia",),
    "Horror": ("Skräck",),
    "Music": ("Musik",),
    "Mystery": ("Mysterium", "Mystik"),
    "Politics": ("War & Politics",),
    "Romance": ("Romantik",),
    "Science Fiction": ("Sci-Fi", "Sci-Fi & Fantasy"),
    "TV Movie": ("TV-film",),
    "War": ("Krig", "War & Politics"),
    "Western": ("Västern",),
}

_ENGLISH: dict[str, list[str]] = {}
for _genre, _names in _VARIANTS.items():
    for _name in (_genre, *_names):
        _ENGLISH.setdefault(_name.lower(), []).append(_genre)


def canonical_genres(names: list[str]) -> list[str]:
    """`names` in English with duplicates gone, keeping their order. A genre
    this doesn't know keeps the name it came with."""
    merged: dict[str, None] = {}
    for name in names:
        for genre in _ENGLISH.get(name.strip().lower(), [name]):
            merged[genre] = None
    return list(merged)


def genre_key(name: str) -> str:
    """The translation key for a genre: its lowercased name, with each run of
    spaces and ampersands as one hyphen ("Science Fiction" is
    "genre-science-fiction")."""
    return "genre-" + re.sub(r"[\s&]+", "-", name.strip().lower()).strip("-")
