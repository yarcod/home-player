"""The TV over HDMI-CEC: what cec-ctl is asked, and how the TV route falls back
to Home Assistant when CEC is not set up or the TV does not answer.

cec-ctl is never run here: a fake runner records the arguments and answers
with canned output in the shape cec-ctl prints.
"""

from __future__ import annotations

import textwrap

import httpx
import pytest
from fastapi.testclient import TestClient

from home_player import cec
from home_player.cec import CecConfig, CecError, CecTv, parse_power, parse_status
from home_player.config import AppConfig, load_config
from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig
from home_player.main import create_app

from .test_home_assistant import TOKEN, FakeHA

UNCLAIMED = textwrap.dedent(
    """\
    Driver Info:
    \tDriver Name                : i915
    \tAdapter Name               : DP-1
    Physical Address           : 4.0.0.0
    Logical Address Mask       : 0x0000
    CEC Version                : 2.0
    Logical Addresses          : 0
    """
)

CLAIMED = textwrap.dedent(
    """\
    Driver Info:
    \tDriver Name                : i915
    \tAdapter Name               : DP-1
    Physical Address           : 4.0.0.0
    Logical Address Mask       : 0x0010
    CEC Version                : 2.0
    OSD Name                   : 'HomePlayer'
    Logical Addresses          : 1 (Allow RC Passthrough)

    \t  Logical Address          : 4 (Playback Device 1)
    """
)

SENT = "Transmit from Playback Device 1 to TV (4 to 0):\nCEC_MSG_STANDBY (0x36)\n"
NACKED = "Transmit from Playback Device 1 to TV (4 to 0):\nCEC_MSG_STANDBY (0x36)\n\tTx, Not Acknowledged (0x0a), Max Retries\n"


@pytest.fixture(autouse=True)
def _short_link_wait(monkeypatch):
    # The real wait for a link after a wake is seconds long.
    monkeypatch.setattr(cec, "_LINK_WAIT_SECONDS", 0.05, raising=False)
    monkeypatch.setattr(cec, "_RETRY_EVERY_SECONDS", 0.01, raising=False)


class FakeCecCtl:
    """Answers cec-ctl invocations: the adapter status when asked with no
    message, and `reply` (exit code, output) for anything sent."""

    def __init__(self, status: str = CLAIMED, reply: tuple[int, str] = (0, SENT)):
        self.status = status
        self.reply = reply
        self.calls: list[list[str]] = []

    async def __call__(self, args: list[str]) -> tuple[int, str]:
        self.calls.append(args)
        if args[-2:] == ["--osd-name", "HomePlayer"]:
            self.status = CLAIMED
            return 0, ""
        if len(args) == 2:  # -d <device>: the status
            return 0, self.status
        return self.reply


def _tv(fake: FakeCecCtl, **overrides) -> CecTv:
    return CecTv(CecConfig(device="/dev/cec0", **overrides), run=fake)


class TestStatus:
    def test_an_unclaimed_adapter(self):
        assert parse_status(UNCLAIMED) == (False, "4.0.0.0")

    def test_a_claimed_adapter(self):
        assert parse_status(CLAIMED) == (True, "4.0.0.0")

    def test_output_it_cannot_read_is_unclaimed(self):
        # Claiming again is harmless; trusting garbage would leave the TV off.
        assert parse_status("") == (False, None)

    def test_no_physical_address_while_unplugged(self):
        assert parse_status(UNCLAIMED.replace("4.0.0.0", "f.f.f.f")) == (False, None)


class TestCommands:
    async def test_on_wakes_the_tv_and_switches_it_to_the_box(self):
        fake = FakeCecCtl()
        await _tv(fake).power("on")
        assert fake.calls == [
            ["-d", "/dev/cec0"],
            ["-d", "/dev/cec0", "--to", "0", "--image-view-on"],
            ["-d", "/dev/cec0", "--to", "0", "--active-source", "phys-addr=4.0.0.0"],
        ]

    async def test_off_puts_the_tv_in_standby(self):
        fake = FakeCecCtl()
        await _tv(fake).power("off")
        assert fake.calls == [["-d", "/dev/cec0"], ["-d", "/dev/cec0", "--to", "0", "--standby"]]

    async def test_an_unclaimed_adapter_is_claimed_first(self):
        # The claim does not survive a reboot, and a fresh adapter can send nothing.
        fake = FakeCecCtl(status=UNCLAIMED)
        await _tv(fake).power("off")
        assert fake.calls[:2] == [
            ["-d", "/dev/cec0"],
            ["-d", "/dev/cec0", "--playback", "--osd-name", "HomePlayer"],
        ]
        assert fake.calls[-1] == ["-d", "/dev/cec0", "--to", "0", "--standby"]

    async def test_without_a_physical_address_on_still_wakes_the_tv(self):
        fake = FakeCecCtl(status=CLAIMED.replace("4.0.0.0", "f.f.f.f"))
        await _tv(fake).power("on")
        assert fake.calls[-1] == ["-d", "/dev/cec0", "--to", "0", "--image-view-on"]

    async def test_a_tv_that_does_not_answer_is_an_error(self):
        with pytest.raises(CecError):
            await _tv(FakeCecCtl(reply=(0, NACKED))).power("off")

    async def test_cec_ctl_failing_is_an_error(self):
        with pytest.raises(CecError):
            await _tv(FakeCecCtl(reply=(1, "No such device"))).power("off")

    async def test_a_claim_that_does_not_take_still_tries_the_tv(self):
        # Some TVs give up their physical address in standby, so no address
        # can be claimed; whether the message gets through is the real test.
        calls = []

        async def never_claims(args):
            calls.append(args)
            return (0, UNCLAIMED) if len(args) == 2 else (1, "Network is down")

        with pytest.raises(CecError):
            await CecTv(CecConfig(device="/dev/cec0"), run=never_claims).power("on")
        assert calls[-1] == ["-d", "/dev/cec0", "--to", "0", "--image-view-on"]

    async def test_on_waits_for_the_link_after_a_wake(self, monkeypatch):
        # Over DisplayPort the adapter can claim nothing until the link is back,
        # a second or two after the box wakes; Image View On sent before that
        # goes nowhere and the TV stays dark.
        monkeypatch.setattr(cec, "_RETRY_EVERY_SECONDS", 0.0)
        calls = []
        claims = 0

        async def link_back_on_third_claim(args):
            nonlocal claims
            calls.append(args)
            if args[-2:] == ["--osd-name", "HomePlayer"]:
                claims += 1
                return (0, "") if claims >= 3 else (1, "Network is down")
            if len(args) == 2:
                return 0, CLAIMED if claims >= 3 else UNCLAIMED
            return 0, SENT

        await CecTv(CecConfig(device="/dev/cec0"), run=link_back_on_third_claim).power("on")
        assert claims == 3
        assert calls[-2] == ["-d", "/dev/cec0", "--to", "0", "--image-view-on"]

    async def test_waiting_for_the_link_gives_up(self, monkeypatch):
        monkeypatch.setattr(cec, "_RETRY_EVERY_SECONDS", 0.01)
        monkeypatch.setattr(cec, "_LINK_WAIT_SECONDS", 0.05)

        async def never(args):
            return (0, UNCLAIMED) if len(args) == 2 else (1, "Network is down")

        with pytest.raises(CecError):
            await CecTv(CecConfig(device="/dev/cec0"), run=never).power("on")

    async def test_cec_ctl_missing_is_an_error(self):
        tv = CecTv(CecConfig(device="/dev/cec0", command="/nonexistent/cec-ctl"))
        with pytest.raises(CecError):
            await tv.power("off")


class TestConfig:
    def test_absent_by_default(self):
        assert AppConfig().cec is None

    def test_loaded_from_yaml(self, tmp_path):
        path = tmp_path / "config.yaml"
        path.write_text("cec:\n  device: /dev/cec0\n")
        cec = load_config(path).cec
        assert cec.device == "/dev/cec0"
        assert cec.osd_name == "HomePlayer"
        assert cec.command == "cec-ctl"


def _app(cec: FakeCecCtl | None, ha: FakeHA | None = None, tv: str | None = "media_player.tv"):
    ha_config = HomeAssistantConfig(url="http://ha.local:8123", token=TOKEN, tv=tv) if ha else None
    ha_client = (
        HomeAssistantClient(ha_config, client=httpx.AsyncClient(transport=httpx.MockTransport(ha)))
        if ha
        else None
    )
    config = AppConfig(home_assistant=ha_config, cec=CecConfig(device="/dev/cec0") if cec else None)
    cec_tv = CecTv(config.cec, run=cec) if cec else None
    return TestClient(create_app(config=config, home_assistant=ha_client, cec_tv=cec_tv))


class TestRoute:
    @pytest.mark.parametrize("action", ["on", "off"])
    def test_cec_is_used_first(self, action):
        fake, ha = FakeCecCtl(), FakeHA([])
        with _app(fake, ha) as client:
            resp = client.post(f"/home-assistant/tv/{action}")
        assert resp.status_code == 200
        assert resp.json() == {"ok": True, "via": "cec"}
        assert ha.service_calls == []

    def test_home_assistant_steps_in_when_cec_fails(self):
        fake, ha = FakeCecCtl(reply=(0, NACKED)), FakeHA([])
        with _app(fake, ha) as client:
            resp = client.post("/home-assistant/tv/off")
        assert resp.status_code == 200
        assert resp.json() == {"ok": True, "via": "home_assistant"}
        assert ha.service_calls == [("media_player/turn_off", {"entity_id": "media_player.tv"})]

    def test_cec_alone_needs_no_home_assistant(self):
        with _app(FakeCecCtl()) as client:
            assert client.post("/home-assistant/tv/on").json() == {"ok": True, "via": "cec"}

    def test_cec_failing_with_nothing_to_fall_back_on_is_502(self):
        with _app(FakeCecCtl(reply=(1, "No such device"))) as client:
            assert client.post("/home-assistant/tv/on").status_code == 502

    def test_cec_failing_and_home_assistant_without_a_tv_is_502(self):
        with _app(FakeCecCtl(reply=(1, "")), FakeHA([]), tv=None) as client:
            assert client.post("/home-assistant/tv/on").status_code == 502

    def test_both_failing_is_502(self):
        ha = FakeHA([])
        ha.online = False
        with _app(FakeCecCtl(reply=(1, "")), ha) as client:
            assert client.post("/home-assistant/tv/on").status_code == 502

    def test_nothing_configured_is_404(self):
        with TestClient(create_app(config=AppConfig())) as client:
            assert client.post("/home-assistant/tv/on").status_code == 404

    def test_built_from_config_without_injection(self, monkeypatch):
        seen = []

        async def fake_power(self, action):
            seen.append((self.config.device, action))

        monkeypatch.setattr(CecTv, "power", fake_power)
        config = AppConfig(cec=CecConfig(device="/dev/cec0"))
        with TestClient(create_app(config=config)) as client:
            assert client.post("/home-assistant/tv/off").status_code == 200
        assert seen == [("/dev/cec0", "off")]


POWER_REPLY = textwrap.dedent(
    """\
    Transmit from Playback Device 1 to TV (4 to 0):
    CEC_MSG_GIVE_DEVICE_POWER_STATUS (0x8f)
    \tSequence: 12 Tx Timestamp: 101.125s
    \tReceived from TV (0 to 4): REPORT_POWER_STATUS (0x90):
    \t\tpwr-state: {state} (0x00)
    """
)


class TestPowerState:
    @pytest.mark.parametrize(
        ("reported", "power"),
        [("on", "on"), ("standby", "standby"), ("to-on", "on"), ("to-standby", "standby")],
    )
    def test_the_tvs_answer(self, reported, power):
        assert parse_power(POWER_REPLY.format(state=reported)) == power

    def test_no_answer_is_unknown(self):
        assert parse_power(SENT) == "unknown"
        assert parse_power(NACKED) == "unknown"

    async def test_asks_the_tv(self):
        fake = FakeCecCtl(reply=(0, POWER_REPLY.format(state="standby")))
        assert await _tv(fake).power_state() == "standby"
        assert fake.calls == [
            ["-d", "/dev/cec0"],
            ["-d", "/dev/cec0", "--to", "0", "--give-device-power-status"],
        ]

    async def test_claims_first(self):
        fake = FakeCecCtl(status=UNCLAIMED, reply=(0, POWER_REPLY.format(state="on")))
        assert await _tv(fake).power_state() == "on"
        assert ["-d", "/dev/cec0", "--playback", "--osd-name", "HomePlayer"] in fake.calls

    async def test_a_failing_cec_ctl_is_unknown(self):
        assert await _tv(FakeCecCtl(reply=(1, "No such device"))).power_state() == "unknown"

    async def test_a_tv_too_slow_to_answer_is_unknown(self, monkeypatch):
        import asyncio

        from home_player import cec

        monkeypatch.setattr(cec, "_STATE_TIMEOUT_SECONDS", 0.05)

        async def slow(args):
            await asyncio.sleep(5)
            return 0, ""

        tv = CecTv(CecConfig(device="/dev/cec0"), run=slow)
        assert await tv.power_state() == "unknown"


class TestStateRoute:
    def test_reports_the_tvs_state(self):
        fake = FakeCecCtl(reply=(0, POWER_REPLY.format(state="standby")))
        with _app(fake) as client:
            resp = client.get("/home-assistant/tv")
        assert resp.status_code == 200
        assert resp.json() == {"power": "standby", "via": "cec"}

    def test_without_cec_it_is_unknown(self):
        with _app(None, FakeHA([])) as client:
            assert client.get("/home-assistant/tv").json() == {"power": "unknown", "via": "cec"}
        with TestClient(create_app(config=AppConfig())) as client:
            assert client.get("/home-assistant/tv").json() == {"power": "unknown", "via": "cec"}

    def test_a_tv_that_does_not_answer_is_unknown(self):
        with _app(FakeCecCtl(reply=(0, NACKED))) as client:
            assert client.get("/home-assistant/tv").json() == {"power": "unknown", "via": "cec"}
