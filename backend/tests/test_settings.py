from pathlib import Path

import httpx
import pytest

from home_player.main import create_app
from home_player.settings_store import SettingsStore


class _FakeWS:
    def __init__(self):
        self.sent = []

    async def send_json(self, data):
        self.sent.append(data)


def _app(tmp_path: Path):
    return create_app(settings_store=SettingsStore(tmp_path / "settings.json"))


def _client(app):
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test")


async def test_language_defaults_to_swedish(tmp_path):
    assert SettingsStore(tmp_path / "settings.json").language() == "sv"
    async with _client(_app(tmp_path)) as client:
        resp = await client.get("/settings")
    assert resp.status_code == 200 and resp.json() == {"language": "sv"}


async def test_put_language_persists_and_survives_new_store(tmp_path):
    async with _client(_app(tmp_path)) as client:
        assert (await client.put("/settings", json={"language": "en"})).status_code == 204
        assert (await client.get("/settings")).json() == {"language": "en"}
    assert SettingsStore(tmp_path / "settings.json").language() == "en"
    async with _client(_app(tmp_path)) as client:
        assert (await client.put("/settings", json={"language": "pt-BR"})).status_code == 204
    assert SettingsStore(tmp_path / "settings.json").language() == "pt-BR"


async def test_put_language_broadcasts_settings_updated(tmp_path):
    app = _app(tmp_path)
    ws = _FakeWS()
    app.state.ws_manager._connections.append(ws)
    async with _client(app) as client:
        await client.put("/settings", json={"language": "en"})
    assert ws.sent == [{"type": "settings_updated", "language": "en"}]


@pytest.mark.parametrize("bad", ["swedish", "", "../x", "SV", "en_US", "e"])
async def test_put_malformed_language_is_rejected(tmp_path, bad):
    app = _app(tmp_path)
    ws = _FakeWS()
    app.state.ws_manager._connections.append(ws)
    async with _client(app) as client:
        await client.put("/settings", json={"language": "en"})
        ws.sent.clear()
        resp = await client.put("/settings", json={"language": bad})
        assert resp.status_code == 422
        assert (await client.get("/settings")).json() == {"language": "en"}
    assert ws.sent == []


@pytest.mark.parametrize("content", ["{not json", "[]", '{"language": 5}', ""])
def test_corrupt_settings_file_reads_as_default(tmp_path, content):
    path = tmp_path / "settings.json"
    path.write_text(content)
    assert SettingsStore(path).language() == "sv"


def test_settings_round_trip_evening_off_until(tmp_path):
    from datetime import datetime

    from home_player.settings_store import SettingsStore

    store = SettingsStore(tmp_path / "settings.json")
    assert store.evening_off_until() is None
    when = datetime(2026, 12, 5, 5, 0)
    store.set_evening_off_until(when)
    assert SettingsStore(tmp_path / "settings.json").evening_off_until() == when
    # The language beside it is untouched.
    assert store.language() == "sv"
    store.set_evening_off_until(None)
    assert store.evening_off_until() is None
