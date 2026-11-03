"""Alphabetical ordering for long lists, and where each letter starts in one.

Knows about titles and nothing else, so any list that wants an A-Z rail can use
it, whatever it lists.
"""
import unicodedata

# Where titles go that don't start with an A-Z letter: digits, symbols, and
# scripts an A-Z rail has no entry for.
NON_LETTER = "#"


def _folded(title: str) -> str:
    """The title as the alphabet sees it: no case, no accents, "Émile" is "emile"."""
    decomposed = unicodedata.normalize("NFKD", title.strip())
    return "".join(c for c in decomposed if not unicodedata.combining(c)).casefold()


def letter_of(title: str) -> str:
    """The rail entry a title belongs to."""
    first = _folded(title)[:1]
    return first.upper() if "a" <= first <= "z" else NON_LETTER


def sort_key(title: str) -> tuple[bool, str]:
    """Sort so that each letter's titles sit together, with "#" first.

    A letter's start only means something if every title for that letter comes
    after it and before the next letter. Plain casefold order breaks that: "~"
    and "É" both sort after "z".
    """
    return (letter_of(title) != NON_LETTER, _folded(title))


def letter_starts(titles: list[str]) -> dict[str, int]:
    """Each letter's first position in `titles`, which must be in `sort_key` order."""
    starts: dict[str, int] = {}
    for index, title in enumerate(titles):
        starts.setdefault(letter_of(title), index)
    return starts
