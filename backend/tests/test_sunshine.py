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

        assert len(seen) == 1
        assert seen[0].url.path == "/api/pin"
        assert b'"pin"' in seen[0].content and b"1234" in seen[0].content
        assert seen[0].headers["authorization"].startswith("Basic ")

    async def test_retries_until_client_opens_pair_request(self):
        # Sunshine answers "false" while no pair request is pending. The client
        # (moonlight) shows up on the third poll.
        calls = {"n": 0}

        def handler(request: httpx.Request) -> httpx.Response:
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
            calls["n"] += 1
            if calls["n"] == 1:
                raise httpx.ConnectError("connection refused")
            return httpx.Response(200, json={"status": "true"})

        transport = httpx.MockTransport(handler)
        async with httpx.AsyncClient(transport=transport) as client:
            pairer = SunshinePairer(_config(), client=client)
            assert await pairer.submit_pin("1234", "tv", timeout=5, interval=0.01) is True

        assert calls["n"] == 2
