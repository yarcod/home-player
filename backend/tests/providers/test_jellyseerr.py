"""Seerr requests mapped into the upcoming rows.

Status integers were confirmed against the live instance on 2026-08-18:
media 3 = processing, 4 = partially available (TV only), 5 = available;
request 2 = approved. Pending and declined were not observable — nothing was
in those states — so the unknown-value fallback carries real weight.
"""
import json
import pathlib

import httpx

from home_player.models import ItemType
from home_player.providers.jellyseerr import JellyseerrProvider

FIXTURES = pathlib.Path(__file__).parent.parent / "fixtures"
REAL_REQUESTS = json.loads((FIXTURES / "seerr_requests.json").read_text())
REAL_DETAIL = json.loads((FIXTURES / "seerr_movie_detail.json").read_text())


def _request(status=2, media_status=3, media_type="movie", tmdb=1401586, tvdb=None):
    return {
        "id": 1,
        "status": status,
        "type": media_type,
        "createdAt": "2026-07-29T07:55:41.000Z",
        "requestedBy": {"id": 2, "displayName": "Barn"},
        "media": {
            "id": 927, "mediaType": media_type, "status": media_status,
            "tmdbId": tmdb, "tvdbId": tvdb,
            "mediaAddedAt": "2026-07-29T07:55:41.000Z",
            "jellyfinMediaId": None,
        },
    }


def _transport(requests, detail=None, detail_status=200):
    detail = detail if detail is not None else REAL_DETAIL

    def handler(request: httpx.Request) -> httpx.Response:
        if request.url.path.endswith("/request"):
            return httpx.Response(200, json={"results": requests,
                                             "pageInfo": {"results": len(requests)}})
        return httpx.Response(detail_status, json=detail)

    return httpx.MockTransport(handler)


async def _poll(requests, **kw):
    provider = JellyseerrProvider()
    await provider.setup({"url": "http://seerr:5055", "api_token": "k"})
    await provider._client.aclose()
    provider._client = httpx.AsyncClient(
        base_url="http://seerr:5055", transport=_transport(requests, **kw)
    )
    rows = await provider.poll()
    await provider.teardown()
    return rows


def _items(rows, row_id):
    return next((r.items for r in rows if r.id == row_id), [])


# --- state mapping ----------------------------------------------------------

async def test_approved_and_downloading_reads_as_downloading():
    rows = await _poll([_request(status=2, media_status=3)])
    assert _items(rows, "upcoming-movies")[0].metadata["request_state"] == "downloading"


async def test_approved_and_not_yet_grabbed_reads_as_approved():
    rows = await _poll([_request(status=2, media_status=2)])
    assert _items(rows, "upcoming-movies")[0].metadata["request_state"] == "approved"


async def test_pending_approval_reads_as_requested():
    rows = await _poll([_request(status=1, media_status=1)])
    assert _items(rows, "upcoming-movies")[0].metadata["request_state"] == "requested"


async def test_available_reads_as_available():
    rows = await _poll([_request(status=2, media_status=5)])
    assert _items(rows, "upcoming-movies")[0].metadata["request_state"] == "available"


async def test_partially_available_counts_as_available():
    # Only ever seen on TV: some of the series is watchable, which is what the
    # row is telling you.
    rows = await _poll([_request(status=2, media_status=4, media_type="tv", tvdb=121361)])
    assert _items(rows, "upcoming-episodes")[0].metadata["request_state"] == "available"


async def test_an_unknown_status_degrades_to_requested():
    # The enums are upstream's; a new value must not take down the poll.
    rows = await _poll([_request(status=99, media_status=99)])
    assert _items(rows, "upcoming-movies")[0].metadata["request_state"] == "requested"


# --- shape ------------------------------------------------------------------

async def test_movie_lands_in_upcoming_movies_with_identity():
    rows = await _poll([_request()])
    item = _items(rows, "upcoming-movies")[0]
    assert item.type == ItemType.UPCOMING
    assert item.metadata["tmdb_id"] == 1401586
    assert item.title == "Sonic the Hedgehog 4"


async def test_title_and_art_come_from_the_detail_endpoint():
    # Neither the request nor its media object carries a title.
    item = _items(await _poll([_request()]), "upcoming-movies")[0]
    assert item.poster_url.startswith("https://image.tmdb.org/")
    assert item.poster_url.endswith(REAL_DETAIL["posterPath"])


async def test_release_date_is_exposed_for_ordering():
    item = _items(await _poll([_request()]), "upcoming-movies")[0]
    assert item.metadata["expected_at"] == "2027-03-11"


async def test_who_asked_is_carried():
    item = _items(await _poll([_request()]), "upcoming-movies")[0]
    assert item.metadata["requested_by"] == "Barn"


async def test_a_series_request_is_one_item_for_the_series():
    # Nobody requests episode 4; a season would otherwise flood the row.
    rows = await _poll([_request(media_type="tv", tvdb=121361, tmdb=61667)])
    items = _items(rows, "upcoming-episodes")
    assert len(items) == 1
    assert items[0].metadata["tvdb_id"] == 121361


async def test_the_real_recorded_payload_maps():
    rows = await _poll(REAL_REQUESTS["results"])
    item = _items(rows, "upcoming-movies")[0]
    assert item.title == "Sonic the Hedgehog 4"
    assert item.metadata["request_state"] == "downloading"


# --- failure modes ----------------------------------------------------------

async def test_no_requests_yields_no_rows():
    assert await _poll([]) == []


async def test_a_failing_detail_lookup_skips_that_request_only():
    rows = await _poll([_request()], detail_status=500)
    # A card with no title is useless; better to omit it than show "Unknown".
    assert _items(rows, "upcoming-movies") == []


async def test_an_unauthorised_api_does_not_escape_poll():
    provider = JellyseerrProvider()
    await provider.setup({"url": "http://seerr:5055", "api_token": "bad"})
    await provider._client.aclose()
    provider._client = httpx.AsyncClient(
        base_url="http://seerr:5055",
        transport=httpx.MockTransport(lambda r: httpx.Response(403, json={})),
    )
    assert await provider.poll() == []
    await provider.teardown()
