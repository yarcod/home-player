from datetime import date

from home_player.models import Action, Item, ItemType
from home_player.search import (
    certification_allows,
    fold,
    match_tier,
    rank_local,
    wish_score,
)


def _item(title: str, type_: ItemType) -> Item:
    return Item(
        id=f"{type_}-{title}",
        title=title,
        type=type_,
        action=Action(type="details", value="x"),
    )


def test_fold_strips_accents_and_case():
    assert fold("  Pokémon  ÄR ") == "pokemon ar"
    assert fold("🦖 Dino") == "🦖 dino"


def test_tiers():
    assert match_tier("frost", "Frost") == 0
    assert match_tier("fro", "Frost 2") == 1
    assert match_tier("olaf", "Frost: Olafs äventyr") == 2
    assert match_tier("rost", "Frost") == 3
    assert match_tier("xyz", "Frost") is None


def test_rank_local_groups_media_before_games_and_apps():
    items = [
        _item("Frost Chat", ItemType.APP),
        _item("Frostpunk", ItemType.GAME),
        _item("Frost", ItemType.MOVIE),
        _item("Unrelated", ItemType.MOVIE),
    ]
    ranked = rank_local("frost", items)
    assert [i.type for i in ranked] == [ItemType.MOVIE, ItemType.GAME, ItemType.APP]


def test_rank_local_orders_by_tier_then_title():
    items = [
        _item("The Frost", ItemType.MOVIE),
        _item("Frost B", ItemType.SERIES),
        _item("Frost A", ItemType.MOVIE),
    ]
    assert [i.title for i in rank_local("frost", items)] == [
        "Frost A",
        "Frost B",
        "The Frost",
    ]


def test_popular_recent_beats_obscure_exact():
    today = date(2026, 12, 7)
    assert wish_score(250.0, 9000, "2024-05-01", today) > wish_score(
        0.6, 3, "1987-01-01", today
    )


def test_wish_score_tolerates_missing_or_bad_date():
    today = date(2026, 12, 7)
    assert wish_score(1.0, 1, None, today) == wish_score(1.0, 1, "garbage", today)


def test_certifications():
    assert certification_allows("11", "15")
    assert certification_allows("PG-13", "15")
    assert not certification_allows("R", "15")
    assert not certification_allows(None, "15")
    assert not certification_allows("weird", "15")
