from __future__ import annotations

import httpx
import pytest

from home_player.sunshine import PinRejected, SunshineConfig, SunshinePairer, generate_pin


def _config(**overrides) -> SunshineConfig:
    base = {"host": "192.168.1.172", "username": "admin", "password": "secret"}
    base.update(overrides)
    return SunshineConfig(**base)


class TestPin:
    def test_pin_is_always_four_digits(self):
        for _ in range(200):
            pin = generate_pin()
            assert len(pin) == 4
            assert pin.isdigit()

    def test_pin_pads_small_numbers(self, monkeypatch):
        monkeypatch.setattr("home_player.sunshine.secrets.randbelow", lambda _n: 7)
        assert generate_pin() == "0007"


class TestConfig:
    def test_base_url_uses_https(self):
        assert _config().base_url == "https://192.168.1.172:47990"

    def test_not_usable_without_password(self):
        assert not _config(password="").is_usable()
        assert _config().is_usable()


class TestSubmitPin:
    async def test_submits_pin_and_reports_success(self):
        seen = []

        def handler(request: httpx.Request) -> httpx.Response:
            seen.append(request)
            return httpx.Response(200, json={"status": "true"})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            assert await pairer.submit_pin("1234", "living-room") is True

        posted = [r for r in seen if r.method == "POST"]
        assert len(posted) == 1
        assert posted[0].url.path == "/api/pin"
        assert b'"pin"' in posted[0].content and b"1234" in posted[0].content
        assert posted[0].headers["authorization"].startswith("Basic ")

    async def test_retries_until_client_opens_pair_request(self):
        # Sunshine answers "false" while no pair request is pending. The client
        # (moonlight) shows up on the third poll.
        calls = {"n": 0}

        def handler(request: httpx.Request) -> httpx.Response:
            if request.method == "GET":
                return httpx.Response(404)
            calls["n"] += 1
            pending = calls["n"] >= 3
            return httpx.Response(200, json={"status": "true" if pending else "false"})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            assert await pairer.submit_pin("1234", "tv", timeout=5, interval=0.01) is True

        assert calls["n"] == 3

    async def test_gives_up_and_returns_false_when_client_never_appears(self):
        def handler(request: httpx.Request) -> httpx.Response:
            return httpx.Response(200, json={"status": "false"})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            assert await pairer.submit_pin("1234", "tv", timeout=0.05, interval=0.01) is False

    async def test_bad_credentials_raise_rather_than_retry(self):
        calls = {"n": 0}

        def handler(request: httpx.Request) -> httpx.Response:
            calls["n"] += 1
            return httpx.Response(401)

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            with pytest.raises(PinRejected):
                await pairer.submit_pin("1234", "tv", timeout=5, interval=0.01)

        # A wrong password will never become right; retrying would just hammer it.
        assert calls["n"] == 1

    async def test_transport_errors_are_retried(self):
        # Sunshine may not be listening yet if the VM is still booting.
        calls = {"n": 0}

        def handler(request: httpx.Request) -> httpx.Response:
            if request.method == "GET":
                return httpx.Response(404)
            calls["n"] += 1
            if calls["n"] == 1:
                raise httpx.ConnectError("connection refused")
            return httpx.Response(200, json={"status": "true"})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            assert await pairer.submit_pin("1234", "tv", timeout=5, interval=0.01) is True

        assert calls["n"] == 2


def _sunshine_2026(pending_rounds: list[list[dict]], posts: list):
    """Sunshine from 2026: GET /api/pin lists waiting pair requests, and a PIN
    must name the one it is for."""
    rounds = iter(pending_rounds)
    last = {"p": []}

    def handler(request: httpx.Request) -> httpx.Response:
        if request.method == "GET":
            last["p"] = next(rounds, last["p"])
            return httpx.Response(200, json={"pairings": last["p"]})
        import json

        body = json.loads(request.content)
        posts.append(body)
        if not any(p["id"] == body.get("pairing_id") for p in last["p"]):
            return httpx.Response(400, json={"status": False})
        return httpx.Response(200, json={"status": True})

    return handler


ID_TV = "0123456789abcdef0123456789abcdef"
ID_OTHER = "fedcba9876543210fedcba9876543210"


class TestSubmitPinToNamedRequest:
    async def test_pin_goes_to_this_boxs_pair_request(self):
        posts = []
        pending = [[
            {"id": ID_OTHER, "name": "roth", "address": "192.168.1.50"},
            {"id": ID_TV, "name": "roth", "address": "::ffff:192.168.1.40"},
        ]]
        transport = httpx.MockTransport(_sunshine_2026(pending, posts))
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client, own_address="192.168.1.40")
            assert await pairer.submit_pin("1234", "home-player-htpc", timeout=1, interval=0.01) is True
        assert posts == [{"pairing_id": ID_TV, "pin": "1234", "name": "home-player-htpc"}]

    async def test_waits_until_the_pair_request_shows_up(self):
        posts = []
        pending = [[], [], [{"id": ID_TV, "name": "roth", "address": "192.168.1.40"}]]
        transport = httpx.MockTransport(_sunshine_2026(pending, posts))
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client, own_address="192.168.1.40")
            assert await pairer.submit_pin("1234", "tv", timeout=1, interval=0.01) is True
        assert [p["pairing_id"] for p in posts] == [ID_TV]

    async def test_never_answers_someone_elses_request(self):
        posts = []
        pending = [[{"id": ID_OTHER, "name": "roth", "address": "192.168.1.50"}]]
        transport = httpx.MockTransport(_sunshine_2026(pending, posts))
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client, own_address="192.168.1.40")
            assert await pairer.submit_pin("1234", "tv", timeout=0.05, interval=0.01) is False
        assert posts == []


class TestCancelStale:
    async def test_drops_only_this_boxs_waiting_requests(self):
        deleted = []

        def handler(request: httpx.Request) -> httpx.Response:
            if request.method == "GET":
                return httpx.Response(200, json={"pairings": [
                    {"id": ID_TV, "name": "roth", "address": "192.168.1.40"},
                    {"id": ID_OTHER, "name": "roth", "address": "192.168.1.50"},
                ]})
            import json

            assert request.method == "DELETE"
            deleted.append(json.loads(request.content)["pairing_id"])
            return httpx.Response(200, json={"status": True})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client, own_address="192.168.1.40")
            await pairer.cancel_stale()
        assert deleted == [ID_TV]

    async def test_an_older_sunshine_has_nothing_to_cancel(self):
        transport = httpx.MockTransport(lambda r: httpx.Response(404))
        async with httpx.AsyncClient(transport=transport) as client:
            await SunshinePairer(_config(), client=client, own_address="1.2.3.4").cancel_stale()
