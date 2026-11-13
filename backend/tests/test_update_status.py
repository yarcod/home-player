"""Tests for GET /system/update-status: has unattended updating stopped."""
import json

import httpx
import pytest

from home_player.config import AppConfig, SystemConfig
from home_player.main import create_app
from home_player.providers import ProviderRegistry

THREE_NIGHTS = 259200


def client_for(path):
    config = AppConfig(system=SystemConfig(update_state_path=str(path)))
    app = create_app(config=config, registry=ProviderRegistry())
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test")


async def notice(path, state=None, raw=None):
    if state is not None:
        path.write_text(json.dumps(state))
    if raw is not None:
        path.write_text(raw)
    async with client_for(path) as c:
        resp = await c.get("/system/update-status")
    assert resp.status_code == 200
    return resp.json()


def test_default_path_is_where_the_htpc_writes_it():
    assert AppConfig().system.update_state_path == "/var/lib/htpc-update/state.json"


async def test_missing_file_is_no_notice(tmp_path):
    assert await notice(tmp_path / "state.json") == {"notice": None}


async def test_unreadable_file_is_no_notice(tmp_path):
    # A directory where the file should be cannot be read as one.
    (tmp_path / "state.json").mkdir()
    assert await notice(tmp_path / "state.json") == {"notice": None}


async def test_invalid_json_is_no_notice(tmp_path):
    assert await notice(tmp_path / "state.json", raw="{nope") == {"notice": None}


async def test_non_object_json_is_no_notice(tmp_path):
    assert await notice(tmp_path / "state.json", raw="[1]") == {"notice": None}


async def test_rolled_back_update(tmp_path):
    got = await notice(tmp_path / "state.json", {"reason": "bad"})
    assert got == {"notice": {"code": "rolled-back", "message": "Latest update was rolled back"}}


async def test_no_new_builds_for_three_nights(tmp_path):
    got = await notice(tmp_path / "state.json", {"build_age_seconds": THREE_NIGHTS})
    assert got == {"notice": {"code": "no-new-builds", "message": "No new updates for 3 nights"}}


async def test_update_waiting_for_three_nights(tmp_path):
    got = await notice(tmp_path / "state.json", {"age_seconds": THREE_NIGHTS})
    assert got == {"notice": {"code": "waiting", "message": "Update waiting for 3 nights"}}


async def test_just_under_three_nights_is_quiet(tmp_path):
    state = {"age_seconds": THREE_NIGHTS - 1, "build_age_seconds": THREE_NIGHTS - 1}
    assert await notice(tmp_path / "state.json", state) == {"notice": None}


async def test_fresh_state_is_no_notice(tmp_path):
    state = {"reason": "ok", "age_seconds": 100, "build_age_seconds": 100, "rolled_back_at": None}
    assert await notice(tmp_path / "state.json", state) == {"notice": None}


async def test_null_ages_are_no_notice(tmp_path):
    state = {"age_seconds": None, "build_age_seconds": None}
    assert await notice(tmp_path / "state.json", state) == {"notice": None}


async def test_rollback_outranks_staleness(tmp_path):
    state = {"reason": "bad", "build_age_seconds": THREE_NIGHTS, "age_seconds": THREE_NIGHTS}
    assert await notice(tmp_path / "state.json", state) == {"notice": {"code": "rolled-back", "message": "Latest update was rolled back"}}


async def test_rolled_back_at_alone_is_a_rollback(tmp_path):
    got = await notice(tmp_path / "state.json", {"rolled_back_at": "2026-11-05T03:00:00Z"})
    assert got == {"notice": {"code": "rolled-back", "message": "Latest update was rolled back"}}


async def test_null_rolled_back_at_is_quiet(tmp_path):
    assert await notice(tmp_path / "state.json", {"rolled_back_at": None}) == {"notice": None}


async def test_failed_rollback_is_noticed(tmp_path):
    # The box is still on the revision it rejected, and waits for a person.
    got = await notice(tmp_path / "state.json", {"reason": "rollback-failed"})
    assert got == {"notice": {"code": "rollback-failed", "message": "Update failed and could not be rolled back"}}


async def test_failed_rollback_outranks_staleness(tmp_path):
    state = {"reason": "rollback-failed", "build_age_seconds": THREE_NIGHTS}
    assert await notice(tmp_path / "state.json", state) == {
        "notice": {"code": "rollback-failed", "message": "Update failed and could not be rolled back"}
    }
