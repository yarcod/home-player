"""GET /catalogue — the owned game catalogue behind the browse screen.

Deliberately not part of GET /rows: hundreds of owned titles must never be
paid for on every homescreen poll.
"""
import pytest
from fastapi.testclient import TestClient

from home_player.main import create_app
from home_player.models import Action, ActionCandidate, ActionType, Capability, Item, ItemType


def _item(idx: int, title: str, source: str = "steam", state: str = "not_installed") -> Item:
    full_id = f"gamesync:{source}-{idx}"
    candidate = ActionCandidate(
        type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS
    )
    return Item(
        id=full_id,
        title=title,
        subtitle=source.capitalize(),
        type=ItemType.GAME,
        metadata={"state": state, "source": source},
        actions=[candidate],
        action=Action(type=candidate.type, value=candidate.value),
    )


class StubProvider:
    id = "gamesync"

    def __init__(self, items):
        self._items = items

    def catalogue(self):
        return list(self._items)


class StubRegistry:
    def __init__(self, provider):
        self._provider = provider

    def get(self, provider_id):
        return self._provider if provider_id == "gamesync" else None


CATALOGUE = [
    _item(1, "Portal"),
    _item(2, "Alan Wake", source="epic"),
    _item(3, "Witcher 3", source="gog"),
    _item(4, "doom eternal"),
    _item(5, "Elden Ring", state="installed"),
]


@pytest.fixture
def client():
    app = create_app(registry=StubRegistry(StubProvider(CATALOGUE)))
    return TestClient(app)


def test_returns_every_game_with_a_total(client):
    body = client.get("/catalogue").json()
    assert body["total"] == 5
    assert len(body["items"]) == 5


def test_sorted_by_title_case_insensitively(client):
    titles = [i["title"] for i in client.get("/catalogue").json()["items"]]
    assert titles == ["Alan Wake", "doom eternal", "Elden Ring", "Portal", "Witcher 3"]


def test_pagination_slices_a_stable_order(client):
    first = client.get("/catalogue?limit=2&offset=0").json()
    second = client.get("/catalogue?limit=2&offset=2").json()
    assert [i["title"] for i in first["items"]] == ["Alan Wake", "doom eternal"]
    assert [i["title"] for i in second["items"]] == ["Elden Ring", "Portal"]
    # total describes the filtered set, not the page.
    assert first["total"] == second["total"] == 5


def test_offset_past_the_end_is_empty_not_an_error(client):
    body = client.get("/catalogue?offset=500").json()
    assert body["items"] == []
    assert body["total"] == 5


def test_source_filter(client):
    body = client.get("/catalogue?source=epic").json()
    assert [i["title"] for i in body["items"]] == ["Alan Wake"]
    assert body["total"] == 1


def test_query_filter_is_case_insensitive_substring(client):
    body = client.get("/catalogue?q=ELDEN").json()
    assert [i["title"] for i in body["items"]] == ["Elden Ring"]


def test_filters_combine(client):
    assert client.get("/catalogue?source=steam&q=portal").json()["total"] == 1
    assert client.get("/catalogue?source=epic&q=portal").json()["total"] == 0


def test_oversized_limit_is_rejected_not_silently_clamped(client):
    # A client must not be able to ask the backend to serialize an unbounded
    # page. Rejecting beats clamping: a client that asks for 100000 and
    # silently receives 200 has no way to discover it is paging wrongly.
    assert client.get("/catalogue?limit=100000").status_code == 422
    assert client.get("/catalogue?limit=200").status_code == 200


def test_negative_paging_is_rejected(client):
    assert client.get("/catalogue?limit=-1").status_code == 422
    assert client.get("/catalogue?offset=-1").status_code == 422


def test_items_exclude_action_candidates(client):
    # Same treatment /rows gives items: clients get one resolved action.
    item = client.get("/catalogue").json()["items"][0]
    assert "actions" not in item
    assert item["action"]["type"] == "details"


def test_no_gamesync_provider_yields_an_empty_catalogue():
    app = create_app(registry=StubRegistry(None))
    body = TestClient(app).get("/catalogue").json()
    assert body == {"total": 0, "items": []}


def test_provider_without_catalogue_support_is_empty():
    class Old:
        id = "gamesync"

    app = create_app(registry=StubRegistry(Old()))
    assert TestClient(app).get("/catalogue").json()["total"] == 0


# --- where each letter starts, for the A-Z rail ------------------------------


def _titled(*titles, source="steam"):
    return [_item(n, t, source=source) for n, t in enumerate(titles)]


def _client_for(items):
    return TestClient(create_app(registry=StubRegistry(StubProvider(items))))


def test_letters_give_each_letters_first_position(client):
    # Sorted: Alan Wake, doom eternal, Elden Ring, Portal, Witcher 3.
    assert client.get("/catalogue").json()["letters"] == {
        "A": 0, "D": 1, "E": 2, "P": 3, "W": 4,
    }


def test_letters_cover_the_whole_list_not_just_the_page(client):
    # The rail has to know about letters whose titles are not loaded yet.
    body = client.get("/catalogue?limit=1").json()
    assert len(body["items"]) == 1
    assert body["letters"]["W"] == 4


def test_letters_follow_the_filters(client):
    assert client.get("/catalogue?source=epic").json()["letters"] == {"A": 0}
    assert client.get("/catalogue?q=ELDEN").json()["letters"] == {"E": 0}


def test_a_catalogue_with_nothing_in_it_has_no_letters_key():
    # Additive: an empty response keeps its existing shape exactly.
    assert "letters" not in _client_for([]).get("/catalogue").json()


def test_titles_without_a_leading_letter_share_a_bucket():
    body = _client_for(_titled("Portal", "7 Days to Die", "'83", "Alan Wake")).get(
        "/catalogue"
    ).json()
    assert body["letters"] == {"#": 0, "A": 2, "P": 3}


def test_every_bucket_is_one_unbroken_run():
    """A letter's start only means something if its titles sit together.

    Plain casefold sorting scatters these: "~" and "É" sort after "z", so the
    "#" and "E" buckets would each have titles at both ends of the list.
    """
    items = _titled("Zelda", "~Tilde", "Émile", "Elden Ring", "7 Days", "Fable", "東方")
    body = _client_for(items).get("/catalogue").json()
    titles = [i["title"] for i in body["items"]]
    assert titles == ["7 Days", "~Tilde", "東方", "Elden Ring", "Émile", "Fable", "Zelda"]
    assert body["letters"] == {"#": 0, "E": 3, "F": 5, "Z": 6}


def test_a_blank_title_lands_in_the_symbol_bucket():
    assert _client_for(_titled("", "Portal")).get("/catalogue").json()["letters"] == {
        "#": 0, "P": 1,
    }


def test_retro_is_one_shelf_for_roms_and_ports():
    catalogue = [
        _item(1, "Zelda", source="retroarch"),
        _item(2, "Ship of Harkinian", source="port"),
        _item(3, "Portal"),
    ]
    client = TestClient(create_app(registry=StubRegistry(StubProvider(catalogue))))
    body = client.get("/catalogue?source=retro").json()
    assert [i["title"] for i in body["items"]] == ["Ship of Harkinian", "Zelda"]


# --- ?installed=true: the games already on this box ---------------------------


def test_installed_keeps_installed_and_updatable():
    catalogue = [
        _item(1, "A", state="installed"),
        _item(2, "B", state="update_available"),
        _item(3, "C", state="not_installed"),
        _item(4, "D", state="installing"),
    ]
    body = _client_for(catalogue).get("/catalogue", params={"installed": "true"}).json()
    assert {i["title"] for i in body["items"]} == {"A", "B"}
    assert body["total"] == 2


def test_installed_combines_with_source():
    catalogue = [
        _item(1, "Steam One", source="steam", state="installed"),
        _item(2, "Epic One", source="epic", state="installed"),
        _item(3, "Epic Two", source="epic", state="not_installed"),
    ]
    body = _client_for(catalogue).get(
        "/catalogue", params={"installed": "true", "source": "epic"}
    ).json()
    assert [i["title"] for i in body["items"]] == ["Epic One"]
