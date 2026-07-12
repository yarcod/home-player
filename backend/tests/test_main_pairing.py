from __future__ import annotations

import asyncio

from fastapi.testclient import TestClient

from home_player.config import AppConfig
from home_player.main import create_app
from home_player.sunshine import SunshineConfig


def _app(sunshine: SunshineConfig | None):
    return create_app(config=AppConfig(sunshine=sunshine))


class TestPairEndpoint:
    def test_503_when_sunshine_not_configured(self):
        with TestClient(_app(None)) as client:
            resp = client.post("/gaming/pair")
            assert resp.status_code == 503

    def test_503_when_credentials_missing(self):
        cfg = SunshineConfig(host="192.168.1.172", username="admin", password="")
        with TestClient(_app(cfg)) as client:
            assert client.post("/gaming/pair").status_code == 503

    def test_returns_moonlight_pair_action_with_a_pin(self, monkeypatch):
        submitted = {}

        async def fake_submit(self, pin, device_name, **kwargs):
            submitted["pin"] = pin
            submitted["device"] = device_name
            return True

        monkeypatch.setattr("home_player.sunshine.SunshinePairer.submit_pin", fake_submit)

        cfg = SunshineConfig(host="192.168.1.172", username="admin", password="secret")
        with TestClient(_app(cfg)) as client:
            resp = client.post("/gaming/pair", params={"device_name": "living-room"})

        assert resp.status_code == 200
        body = resp.json()
        assert body["status"] == "pairing"
        assert body["host"] == "192.168.1.172"

        action = body["action"]
        assert action["type"] == "moonlight_pair"

        host, pin = action["value"].split("\t")
        assert host == "192.168.1.172"
        assert len(pin) == 4 and pin.isdigit()

    def test_endpoint_answers_before_pairing_completes(self, monkeypatch):
        # The client has to start `moonlight pair` for Sunshine to have anything to
        # accept, so the request must not block on submission finishing.
        started = asyncio.Event()

        async def slow_submit(self, pin, device_name, **kwargs):
            started.set()
            await asyncio.sleep(30)
            return True

        monkeypatch.setattr("home_player.sunshine.SunshinePairer.submit_pin", slow_submit)

        cfg = SunshineConfig(host="192.168.1.172", username="admin", password="secret")
        with TestClient(_app(cfg)) as client:
            resp = client.post("/gaming/pair")

        assert resp.status_code == 200
        assert resp.json()["action"]["type"] == "moonlight_pair"
