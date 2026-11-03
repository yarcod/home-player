"""The upcoming composer.

Where all the risk lives, and a pure function of (rows, watched ids) — no
network, no clock — so every rule is table-testable.
"""
import logging

from home_player.models import (
    Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row,
)
from home_player.upcoming import compose_upcoming, identity


def item(item_id, *, tmdb=None, tvdb=None, state=None, expected=None,
         arrived=None, title=None):
    metadata = {}
    if tmdb is not None:
        metadata["tmdb_id"] = tmdb
    if tvdb is not None:
        metadata["tvdb_id"] = tvdb
    if state is not None:
        metadata["request_state"] = state
    if expected is not None:
        metadata["expected_at"] = expected
    if arrived is not None:
        metadata["arrived_at"] = arrived
    return Item(
        id=item_id,
        title=title or item_id,
        type=ItemType.UPCOMING,
        metadata=metadata,
        actions=[ActionCandidate(type=ActionType.DETAILS, value=item_id,
                                 requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value=item_id),
    )


def row(row_id, items):
    return Row(id=row_id, title=row_id, card_style=CardStyle.POSTER,
               priority=70, items=items)


def items_of(rows, row_id="upcoming-movies"):
    return next((r.items for r in rows if r.id == row_id), [])


# --- identity ---------------------------------------------------------------

def test_identity_prefers_tvdb_for_series():
    # Series join on TVDB; a series carrying both must not collide with a
    # movie that happens to share the TMDB number.
    assert identity(item("a", tvdb=121361, tmdb=61667)) == "tvdb:121361"


def test_identity_falls_back_to_tmdb():
    assert identity(item("a", tmdb=438631)) == "tmdb:438631"


def test_identity_is_none_without_ids():
    assert identity(item("a")) is None


# --- merging ----------------------------------------------------------------

def test_the_same_movie_from_two_sources_appears_once():
    rows = [row("upcoming-movies", [
        item("radarr:1", tmdb=438631, expected="2026-09-01"),
        item("seerr:9", tmdb=438631, state="approved"),
    ])]
    assert len(items_of(compose_upcoming(rows, set()))) == 1


def test_the_richer_state_wins_the_merge():
    rows = [row("upcoming-movies", [
        item("a", tmdb=1, state="approved"),
        item("b", tmdb=1, state="downloading"),
    ])]
    merged = items_of(compose_upcoming(rows, set()))[0]
    assert merged.metadata["request_state"] == "downloading"


def test_state_precedence_is_total():
    # available > downloading > approved > requested, whichever order they
    # arrive in.
    for weaker in ("requested", "approved", "downloading"):
        rows = [row("upcoming-movies", [
            item("a", tmdb=1, state="available"),
            item("b", tmdb=1, state=weaker),
        ])]
        assert items_of(compose_upcoming(rows, set()))[0].metadata["request_state"] == "available"


def test_merging_keeps_fields_the_other_source_lacked():
    rows = [row("upcoming-movies", [
        item("a", tmdb=1, state="approved"),
        item("b", tmdb=1, expected="2026-09-01"),
    ])]
    merged = items_of(compose_upcoming(rows, set()))[0]
    assert merged.metadata["request_state"] == "approved"
    assert merged.metadata["expected_at"] == "2026-09-01"


def test_an_item_without_an_id_is_never_merged():
    # Collapsing two unrelated films is worse than showing one twice.
    rows = [row("upcoming-movies", [item("a"), item("b")])]
    assert len(items_of(compose_upcoming(rows, set()))) == 2


def test_a_movie_and_a_series_never_merge():
    rows = [row("upcoming-movies", [item("m", tmdb=7)]),
            row("upcoming-episodes", [item("s", tvdb=7)])]
    out = compose_upcoming(rows, set())
    assert len(items_of(out, "upcoming-movies")) == 1
    assert len(items_of(out, "upcoming-episodes")) == 1


# --- the sheep detective ----------------------------------------------------

def test_watched_and_available_is_dropped():
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert items_of(compose_upcoming(rows, watched={"tmdb:7"})) == []


def test_available_but_unwatched_is_kept():
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert len(items_of(compose_upcoming(rows, watched=set()))) == 1


def test_watched_but_not_yet_available_is_kept():
    # Watching an earlier release must not hide the sequel that is coming.
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="approved")])]
    assert len(items_of(compose_upcoming(rows, watched={"tmdb:7"}))) == 1


def test_a_downloaded_calendar_entry_is_dropped_once_watched():
    # The literal sheep detective: Radarr says hasFile, and it has been seen.
    downloaded = item("radarr:1", tmdb=7, title="The Sheep Detectives")
    downloaded.metadata["status"] = "downloaded"
    rows = [row("upcoming-movies", [downloaded])]
    assert items_of(compose_upcoming(rows, watched={"tmdb:7"})) == []


# --- ordering ---------------------------------------------------------------

def test_arrived_first_then_soonest_then_undated():
    rows = [row("upcoming-movies", [
        item("undated", tmdb=4, state="approved"),
        item("far", tmdb=1, expected="2026-12-01"),
        item("here", tmdb=2, state="available"),
        item("soon", tmdb=3, expected="2026-09-01"),
    ])]
    assert [i.id for i in items_of(compose_upcoming(rows, set()))] == [
        "here", "soon", "far", "undated"
    ]


def test_ordering_is_stable_for_equal_keys():
    rows = [row("upcoming-movies", [
        item("a", tmdb=1, expected="2026-09-01"),
        item("b", tmdb=2, expected="2026-09-01"),
    ])]
    assert [i.id for i in items_of(compose_upcoming(rows, set()))] == ["a", "b"]


# --- the cap ----------------------------------------------------------------

def test_cap_truncates_the_arrived_segment(caplog):
    rows = [row("upcoming-movies",
                [item(f"i{n}", tmdb=n, state="available", arrived=f"2026-01-{n+1:02d}")
                 for n in range(15)])]
    with caplog.at_level(logging.INFO):
        out = compose_upcoming(rows, set(), cap=10)
    assert len(items_of(out)) == 10
    assert "truncat" in caplog.text.lower()


def test_cap_keeps_the_oldest_arrivals():
    rows = [row("upcoming-movies", [
        item("old", tmdb=1, state="available", arrived="2026-01-01"),
        item("new", tmdb=2, state="available", arrived="2026-06-01"),
    ])]
    assert [i.id for i in items_of(compose_upcoming(rows, set(), cap=1))] == ["old"]


def test_cap_does_not_touch_things_still_coming():
    rows = [row("upcoming-movies",
                [item(f"a{n}", tmdb=n, state="available") for n in range(12)]
                + [item("coming", tmdb=99, expected="2026-09-01")])]
    out = items_of(compose_upcoming(rows, set(), cap=5))
    assert len(out) == 6
    assert out[-1].id == "coming"


# --- scope ------------------------------------------------------------------

def test_other_rows_pass_through_untouched():
    rows = [row("continue-watching", [item("a", tmdb=1), item("b", tmdb=1)])]
    assert len(items_of(compose_upcoming(rows, set()), "continue-watching")) == 2


def test_an_emptied_row_is_dropped():
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert compose_upcoming(rows, watched={"tmdb:7"}) == []


def test_composing_nothing_is_not_an_error():
    assert compose_upcoming([], set()) == []


# --- the requests overflow --------------------------------------------------

def test_requested_only_titles_leave_the_row():
    # The least actionable thing in the row, and potentially numerous.
    rows = [row("upcoming-movies", [
        item("coming", tmdb=1, expected="2026-09-01"),
        item("asked", tmdb=2, state="requested"),
    ])]
    out = items_of(compose_upcoming(rows, set()))
    assert [i.id for i in out if not i.id.startswith("requests:")] == ["coming"]


def test_a_sentinel_carries_the_count():
    rows = [row("upcoming-movies", [
        item("coming", tmdb=1, expected="2026-09-01"),
        item("a", tmdb=2, state="requested"),
        item("b", tmdb=3, state="requested"),
    ])]
    out = items_of(compose_upcoming(rows, set()))
    sentinel = out[-1]
    assert sentinel.id == "requests:overflow:upcoming-movies"
    assert sentinel.metadata["count"] == 2


def test_the_sentinel_is_last():
    rows = [row("upcoming-movies", [
        item("asked", tmdb=2, state="requested"),
        item("coming", tmdb=1, expected="2026-09-01"),
    ])]
    assert items_of(compose_upcoming(rows, set()))[-1].id.startswith("requests:overflow")


def test_no_sentinel_when_nothing_is_merely_requested():
    rows = [row("upcoming-movies", [item("coming", tmdb=1, expected="2026-09-01")])]
    assert all(not i.id.startswith("requests:") for i in items_of(compose_upcoming(rows, set())))


def test_a_row_of_only_requests_still_shows_the_sentinel():
    rows = [row("upcoming-movies", [item("asked", tmdb=2, state="requested")])]
    out = items_of(compose_upcoming(rows, set()))
    assert len(out) == 1
    assert out[0].metadata["count"] == 1


def test_requested_items_are_returned_for_the_overflow_view():
    from home_player.upcoming import requested_only

    rows = [row("upcoming-movies", [
        item("coming", tmdb=1, expected="2026-09-01"),
        item("asked", tmdb=2, state="requested"),
    ])]
    assert [i.id for i in requested_only(rows, "upcoming-movies")] == ["asked"]


def test_requested_only_is_empty_for_an_unknown_row():
    from home_player.upcoming import requested_only

    assert requested_only([], "upcoming-movies") == []


# --- the one-time arrival celebration ---------------------------------------

def test_arrival_is_tagged_for_celebration_once():
    # It is here and has never been announced: the row gets one chance to
    # say so before the title leaves for good.
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    kept = items_of(compose_upcoming(rows, watched=set(), celebrated=set()))
    assert [i.metadata.get("arrival") for i in kept] == ["celebrate"]


def test_celebrated_arrival_is_dropped():
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert items_of(compose_upcoming(rows, watched=set(),
                                     celebrated={"tmdb:7"})) == []


def test_watched_arrival_never_celebrates():
    # Already seen elsewhere: it leaves quietly rather than throwing a party
    # for news you already had.
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert items_of(compose_upcoming(rows, watched={"tmdb:7"},
                                     celebrated=set())) == []


def test_unarrived_title_is_never_tagged():
    # Still downloading is not an arrival; no halo for a film you cannot watch.
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="downloading")])]
    kept = items_of(compose_upcoming(rows, watched=set(), celebrated=set()))
    assert kept[0].metadata.get("arrival") is None


def test_celebrated_is_optional():
    # Callers that predate the store keep working.
    rows = [row("upcoming-movies", [item("a", tmdb=7, state="available")])]
    assert len(items_of(compose_upcoming(rows, watched=set()))) == 1


def test_celebration_carries_the_key_to_report():
    # The client reports identity, not item id: the same title arrives under
    # a different provider id depending on who noticed it first.
    rows = [row("upcoming-movies", [item("radarr:1", tmdb=7, state="available")])]
    kept = items_of(compose_upcoming(rows, watched=set(), celebrated=set()))
    assert kept[0].metadata["arrival_key"] == "tmdb:7"


def test_an_unidentifiable_arrival_is_not_celebrated():
    # With no id there is nothing to report, so a celebration could never be
    # retired — it would replay on every load. Better to stay quiet.
    rows = [row("upcoming-movies", [item("a", state="available")])]
    kept = items_of(compose_upcoming(rows, watched=set(), celebrated=set()))
    assert kept[0].metadata.get("arrival") is None


# --- a series with episodes still to come -----------------------------------

def _calendar(to_come, *, status="pending", expected="2026-11-05", subtitle="Season 2, 6 episodes"):
    card = item("sonarr:series:5", tvdb=7, expected=expected)
    card.subtitle = subtitle
    card.metadata.update(status=status, air_date=expected, episodes_to_come=to_come)
    return card


def _seerr(state="available"):
    # Seerr's date is the series' first air date, years ago, and it uses that
    # as its subtitle too. Status 4, partially available, reads as "available".
    card = item("jellyseerr:tv:1", tvdb=7, state=state, expected="2021-03-01")
    card.subtitle = "2021-03-01"
    card.metadata["status"] = "pending"
    return card


def _both_orders(*cards):
    return [row("upcoming-episodes", list(cards)), row("upcoming-episodes", list(reversed(cards)))]


def test_a_partly_available_series_with_episodes_coming_stays_upcoming():
    for r in _both_orders(_calendar(6), _seerr()):
        card = items_of(compose_upcoming([r], set()), "upcoming-episodes")[0]
        assert "request_state" not in card.metadata
        assert "arrival" not in card.metadata
        assert card.metadata["status"] == "pending"


def test_the_calendar_speaks_for_the_schedule_in_either_merge_order():
    for r in _both_orders(_calendar(6), _seerr()):
        card = items_of(compose_upcoming([r], set()), "upcoming-episodes")[0]
        assert card.subtitle == "Season 2, 6 episodes"
        assert card.metadata["expected_at"] == "2026-11-05"
        assert card.metadata["air_date"] == "2026-11-05"


def test_a_series_already_watched_or_celebrated_keeps_its_coming_episodes():
    # Having seen every aired episode says nothing about next week's.
    for r in _both_orders(_calendar(6), _seerr()):
        assert len(items_of(compose_upcoming([r], {"tvdb:7"}), "upcoming-episodes")) == 1
        assert len(items_of(compose_upcoming([r], set(), {"tvdb:7"}), "upcoming-episodes")) == 1


def test_a_series_with_everything_here_is_still_an_arrival():
    for r in _both_orders(_calendar(0, status="downloaded"), _seerr()):
        card = items_of(compose_upcoming([r], set()), "upcoming-episodes")[0]
        assert card.metadata["arrival"] == "celebrate"
        assert card.metadata["status"] == "downloaded"
        assert card.subtitle == "Season 2, 6 episodes"
        assert items_of(compose_upcoming([r], {"tvdb:7"}), "upcoming-episodes") == []


def test_an_in_progress_seerr_state_survives_alongside_the_calendar():
    for r in _both_orders(_calendar(6), _seerr("downloading")):
        card = items_of(compose_upcoming([r], set()), "upcoming-episodes")[0]
        assert card.metadata["request_state"] == "downloading"


def test_a_seerr_series_with_no_calendar_entry_can_still_arrive():
    rows = [row("upcoming-episodes", [_seerr()])]
    card = items_of(compose_upcoming(rows, set()), "upcoming-episodes")[0]
    assert card.metadata["arrival"] == "celebrate"
