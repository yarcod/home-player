"""/rows composes the upcoming rows before resolving capabilities."""
from fastapi.testclient import TestClient

from home_player.cache import RowCache
from home_player.main import create_app
from home_player.models import (
    Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row,
)


def _item(item_id, *, tmdb=None, state=None, expected=None):
    metadata = {}
    if tmdb is not None:
        metadata["tmdb_id"] = tmdb
    if state is not None:
        metadata["request_state"] = state
    if expected is not None:
        metadata["expected_at"] = expected
    return Item(
        id=item_id, title=item_id, type=ItemType.UPCOMING, metadata=metadata,
        actions=[ActionCandidate(type=ActionType.DETAILS, value=item_id,
                                 requires=Capability.DETAILS)],
        action=Action(type=ActionType.DETAILS, value=item_id),
    )


def _app(items, watched=(), row_id="upcoming-movies"):
    cache = RowCache()
    cache.update("radarr", [Row(id=row_id, title="Upcoming Movies",
                                card_style=CardStyle.POSTER, priority=70, items=items)])
    app = create_app(cache=cache)
    app.state.watched_ids = set(watched)
    return app


def _upcoming(body):
    return next((r for r in body if r["id"] == "upcoming-movies"), None)


def test_rows_dedups_the_upcoming_row():
    app = _app([_item("radarr:1", tmdb=7, expected="2026-09-01"),
                _item("seerr:9", tmdb=7, state="approved")])
    assert len(_upcoming(TestClient(app).get("/rows").json())["items"]) == 1


def test_rows_drops_a_watched_and_available_title():
    # The sheep detective, end to end.
    app = _app([_item("radarr:1", tmdb=7, state="available")], watched={"tmdb:7"})
    assert _upcoming(TestClient(app).get("/rows").json()) is None


def test_rows_keeps_a_watched_title_that_has_not_arrived():
    app = _app([_item("radarr:1", tmdb=7, state="approved")], watched={"tmdb:7"})
    assert len(_upcoming(TestClient(app).get("/rows").json())["items"]) == 1


def test_rows_orders_arrived_before_dated():
    app = _app([_item("later", tmdb=1, expected="2026-12-01"),
                _item("here", tmdb=2, state="available")])
    ids = [i["id"] for i in _upcoming(TestClient(app).get("/rows").json())["items"]]
    assert ids == ["here", "later"]


def test_other_rows_are_untouched():
    cache = RowCache()
    cache.update("jf", [Row(id="continue-watching", title="C",
                            card_style=CardStyle.POSTER, priority=10,
                            items=[_item("a", tmdb=1), _item("b", tmdb=1)])])
    body = TestClient(create_app(cache=cache)).get("/rows").json()
    row = next(r for r in body if r["id"] == "continue-watching")
    assert len(row["items"]) == 2


def test_rows_composes_with_no_watched_source():
    # Nothing is dropped without Jellyfin, but dedup still runs.
    app = _app([_item("a", tmdb=7, state="available"), _item("b", tmdb=7)])
    assert len(_upcoming(TestClient(app).get("/rows").json())["items"]) == 1


def test_single_row_endpoint_composes_too():
    app = _app([_item("radarr:1", tmdb=7, expected="2026-09-01"),
                _item("seerr:9", tmdb=7, state="approved")])
    assert len(TestClient(app).get("/rows/upcoming-movies").json()["items"]) == 1


# --- the requests overflow view ---------------------------------------------

def _requested(item_id, tmdb):
    return _item(item_id, tmdb=tmdb, state="requested")


def test_requests_endpoint_returns_held_back_titles():
    app = _app([_item("coming", tmdb=1, expected="2026-09-01"),
                _requested("asked", 2)])
    body = TestClient(app).get("/requests").json()
    assert body["total"] == 1
    assert body["items"][0]["id"] == "asked"


def test_requests_are_absent_from_the_row_itself():
    app = _app([_item("coming", tmdb=1, expected="2026-09-01"),
                _requested("asked", 2)])
    ids = [i["id"] for i in _upcoming(TestClient(app).get("/rows").json())["items"]]
    assert "asked" not in ids
    assert ids[-1].startswith("requests:overflow")


def test_requests_endpoint_is_empty_when_nothing_is_requested():
    app = _app([_item("coming", tmdb=1, expected="2026-09-01")])
    assert TestClient(app).get("/requests").json() == {"total": 0, "items": []}


def test_requests_endpoint_serves_series_separately():
    cache = RowCache()
    cache.update("seerr", [Row(id="upcoming-episodes", title="U",
                               card_style=CardStyle.LANDSCAPE, priority=75,
                               items=[_requested("show", 5)])])
    client = TestClient(create_app(cache=cache))
    assert client.get("/requests?media=series").json()["total"] == 1
    assert client.get("/requests?media=movie").json()["total"] == 0


def test_requests_endpoint_paginates():
    app = _app([_requested(f"r{n}", n) for n in range(5)])
    body = TestClient(app).get("/requests?limit=2&offset=2").json()
    assert body["total"] == 5
    assert len(body["items"]) == 2


def test_requests_endpoint_excludes_action_candidates():
    app = _app([_requested("asked", 2)])
    assert "actions" not in TestClient(app).get("/requests").json()["items"][0]
