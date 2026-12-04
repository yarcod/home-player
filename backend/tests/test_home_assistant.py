"""The Home Assistant section: entity tiles, TV power and receiver volume.

These run against a fake Home Assistant: an httpx MockTransport answering the
handful of REST endpoints the backend uses.
"""

from __future__ import annotations

import json
import textwrap
from pathlib import Path

import httpx
import pytest
from fastapi.testclient import TestClient

from home_player.config import AppConfig, load_config
from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig
from home_player.main import create_app
from tests.ha_fake import TOKEN, FakeHA, _state


def _config(**overrides) -> HomeAssistantConfig:
    base = {"url": "http://ha.local:8123", "token": TOKEN}
    base.update(overrides)
    return HomeAssistantConfig(**base)


def _client(ha: FakeHA, **overrides) -> TestClient:
    config = _config(**overrides)
    client = HomeAssistantClient(
        config, client=httpx.AsyncClient(transport=httpx.MockTransport(ha))
    )
    return TestClient(create_app(config=AppConfig(home_assistant=config), home_assistant=client))


@pytest.fixture
def ha() -> FakeHA:
    return FakeHA(
        [
            _state("light.lamp", "on", friendly_name="Lamp", brightness=128),
            _state("switch.fan_plug", "off", friendly_name="Fan plug"),
            _state("sensor.temp", "21.5", friendly_name="Attic", unit_of_measurement="°C"),
            _state("lock.front_door", "locked", friendly_name="Front door"),
            _state("media_player.receiver", "on", friendly_name="Receiver", is_volume_muted=False),
            _state("media_player.tv", "off", friendly_name="TV"),
            _state("scene.movie", "scening", friendly_name="Movie night"),
        ],
    )


class TestConfig:
    def test_absent_means_off(self):
        assert AppConfig().home_assistant is None

    def test_defaults(self):
        cfg = _config()
        assert cfg.floor == "entreplan"
        assert cfg.house == [] and cfg.moods == [] and cfg.hidden == []
        assert cfg.tv is None and cfg.receiver is None

    def test_token_resolves_from_the_environment(self, tmp_path: Path, monkeypatch):
        monkeypatch.setenv("HA_TOKEN", "from-env")
        path = tmp_path / "config.yaml"
        path.write_text(textwrap.dedent("""\
            home_assistant:
              url: http://homeassistant.local:8123
              token: ${env:HA_TOKEN}
              tv: media_player.living_room_tv
              receiver: media_player.receiver
        """))
        cfg = load_config(path).home_assistant
        assert cfg is not None
        assert cfg.token == "from-env"
        assert cfg.tv == "media_player.living_room_tv"
        assert cfg.receiver == "media_player.receiver"


class TestNotConfigured:
    @pytest.mark.parametrize(
        ("path", "body"),
        [
            ("/home-assistant/receiver/volume", {"step": "up"}),
            ("/home-assistant/tv/on", None),
        ],
    )
    def test_posts_are_404(self, path, body):
        with TestClient(create_app(config=AppConfig())) as client:
            resp = client.post(path, json=body)
        assert resp.status_code == 404
        assert resp.json() == {"detail": "Home Assistant is not configured"}


class TestVolume:
    @pytest.mark.parametrize("step", ["up", "down"])
    def test_steps(self, ha, step):
        with _client(ha, receiver="media_player.receiver") as client:
            resp = client.post("/home-assistant/receiver/volume", json={"step": step})
        assert resp.status_code == 200
        assert resp.json() == {"ok": True}
        assert ha.service_calls == [
            (f"media_player/volume_{step}", {"entity_id": "media_player.receiver"})
        ]

    def test_mute_mutes_when_unmuted(self, ha):
        with _client(ha, receiver="media_player.receiver") as client:
            client.post("/home-assistant/receiver/volume", json={"step": "mute"})
        assert ha.service_calls == [(
            "media_player/volume_mute",
            {"entity_id": "media_player.receiver", "is_volume_muted": True},
        )]

    def test_mute_unmutes_when_muted(self, ha):
        ha.states["media_player.receiver"]["attributes"]["is_volume_muted"] = True
        with _client(ha, receiver="media_player.receiver") as client:
            client.post("/home-assistant/receiver/volume", json={"step": "mute"})
        assert ha.service_calls[0][1]["is_volume_muted"] is False

    def test_no_receiver_is_404(self, ha):
        with _client(ha) as client:
            resp = client.post("/home-assistant/receiver/volume", json={"step": "up"})
        assert resp.status_code == 404
        assert resp.json() == {"detail": "No receiver configured"}

    def test_bad_step_is_rejected(self, ha):
        with _client(ha, receiver="media_player.receiver") as client:
            resp = client.post("/home-assistant/receiver/volume", json={"step": "louder"})
        assert resp.status_code == 422
        assert ha.requests == []

    def test_unreachable_is_502(self, ha):
        ha.online = False
        with _client(ha, receiver="media_player.receiver") as client:
            resp = client.post("/home-assistant/receiver/volume", json={"step": "up"})
        assert resp.status_code == 502

    def test_a_press_reaches_the_ui(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.45
        sent: list = []

        class _FakeWS:
            async def send_json(self, data):
                sent.append(data)

        with _client(ha, receiver="media_player.receiver") as client:
            client.app.state.ws_manager._connections.append(_FakeWS())
            client.post("/home-assistant/receiver/volume", json={"step": "up"})
            # The read-back runs after the response; give it time.
            import time

            deadline = time.monotonic() + 3
            while not sent and time.monotonic() < deadline:
                time.sleep(0.05)
        assert any(
            m["type"] == "receiver_volume" and m["level"] == 0.45 and m["muted"] is False
            and m["limit"] == 0.60 and m["at_limit"] is False
            for m in sent
        )


class TestTv:
    @pytest.mark.parametrize("action", ["on", "off"])
    def test_power(self, ha, action):
        with _client(ha, tv="media_player.tv") as client:
            resp = client.post(f"/home-assistant/tv/{action}")
        assert resp.status_code == 200
        assert resp.json() == {"ok": True, "via": "home_assistant"}
        assert ha.service_calls == [(f"media_player/turn_{action}", {"entity_id": "media_player.tv"})]

    def test_no_tv_is_404(self, ha):
        with _client(ha) as client:
            assert client.post("/home-assistant/tv/on").status_code == 404

    def test_bad_action_is_rejected(self, ha):
        with _client(ha, tv="media_player.tv") as client:
            assert client.post("/home-assistant/tv/reboot").status_code == 422
        assert ha.requests == []

    def test_unreachable_is_502(self, ha):
        ha.online = False
        with _client(ha, tv="media_player.tv") as client:
            assert client.post("/home-assistant/tv/off").status_code == 502


class TestCors:
    def test_loopback_origin_may_post(self, ha):
        with _client(ha, tv="media_player.tv") as client:
            resp = client.options(
                "/home-assistant/tv/on",
                headers={
                    "Origin": "http://127.0.0.1:8085",
                    "Access-Control-Request-Method": "POST",
                    "Access-Control-Request-Headers": "content-type",
                },
            )
        assert resp.headers.get("access-control-allow-origin") == "http://127.0.0.1:8085"


class TestReceiverVolumeShown:
    """The UI draws a volume bar from what the backend tells it over /ws."""

    def _receiver(self, ha: FakeHA, published: list, **kwargs):
        from home_player.home_assistant import ReceiverVolume

        client = HomeAssistantClient(
            _config(receiver="media_player.receiver"),
            client=httpx.AsyncClient(transport=httpx.MockTransport(ha)),
        )

        async def publish(msg: dict) -> None:
            published.append(msg)

        return ReceiverVolume(client, "media_player.receiver", publish, delays=(0,), **kwargs)

    def test_reading_the_state(self):
        from home_player.home_assistant import volume_from_state

        on = _state("media_player.r", "on", volume_level=0.45, is_volume_muted=False)
        assert volume_from_state(on) == {"type": "receiver_volume", "level": 0.45, "muted": False}
        # An off receiver has no level to show.
        assert volume_from_state(_state("media_player.r", "off")) is None

    async def test_a_step_shows_the_confirmed_level(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.45
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        assert published[-1] == {"type": "receiver_volume", "level": 0.45, "muted": False}

    async def test_a_known_level_is_shown_at_once(self, ha):
        # Home Assistant takes a moment to report the new level; the bar
        # should move on the key press, not after it.
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.45
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        published.clear()
        await rv.step("up")
        assert published[0] == {"type": "receiver_volume", "level": 0.455, "muted": False}
        await rv.settled()

    async def test_mute_is_shown_at_once(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.45
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        published.clear()
        await rv.step("mute")
        assert published[0]["muted"] is True

    async def test_an_off_receiver_shows_nothing(self, ha):
        ha.states["media_player.receiver"]["state"] = "off"
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        assert published == []

    async def test_the_same_level_is_not_sent_twice(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.45
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        await rv.settled()
        assert len(published) == 1


class TestReceiverVolumeSafety:
    """Nothing — a stuck key, a hung shell, a loop — may drive the receiver
    loud without someone saying so."""

    def _receiver(self, ha: FakeHA, published: list, **kwargs):
        from home_player.home_assistant import ReceiverVolume

        client = HomeAssistantClient(
            _config(receiver="media_player.receiver"),
            client=httpx.AsyncClient(transport=httpx.MockTransport(ha)),
        )

        async def publish(msg: dict) -> None:
            published.append(msg)

        kwargs.setdefault("delays", (0,))
        return ReceiverVolume(client, "media_player.receiver", publish, **kwargs)

    def _ups(self, ha):
        return [c for c in ha.service_calls if c[0] == "media_player/volume_up"]

    async def test_muted_shows_only_after_a_mute_press(self, ha):
        # A Marantz reports itself muted while nothing is playing; that is
        # not something the bar should shout about on a volume press.
        attrs = ha.states["media_player.receiver"]["attributes"]
        attrs.update(volume_level=0.45, is_volume_muted=True)
        published: list = []
        rv = self._receiver(ha, published)
        await rv.step("up")
        await rv.settled()
        assert published[-1]["muted"] is False
        await rv.step("mute")
        await rv.settled()
        assert published[-1]["muted"] is True

    async def test_up_stops_at_the_limit(self, ha):
        from home_player.home_assistant import VolumeAboveLimit

        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.60
        published: list = []
        rv = self._receiver(ha, published, limit=0.60)
        with pytest.raises(VolumeAboveLimit):
            await rv.step("up")
        assert self._ups(ha) == []
        assert published[-1]["at_limit"] is True
        assert published[-1]["limit"] == 0.60

    async def test_down_is_always_allowed(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.70
        published: list = []
        rv = self._receiver(ha, published, limit=0.60)
        await rv.step("down")
        assert ha.service_calls[-1][0] == "media_player/volume_down"

    async def test_unlock_lets_it_past_until_it_comes_back_down(self, ha):
        from home_player.home_assistant import VolumeAboveLimit

        attrs = ha.states["media_player.receiver"]["attributes"]
        attrs["volume_level"] = 0.60
        published: list = []
        rv = self._receiver(ha, published, limit=0.60)
        rv.unlock()
        await rv.step("up")
        assert len(self._ups(ha)) == 1
        # Back under the limit, the next time over it asks again.
        attrs["volume_level"] = 0.55
        await rv.step("down")
        await rv.settled()
        attrs["volume_level"] = 0.60
        with pytest.raises(VolumeAboveLimit):
            await rv.step("up")

    async def test_rapid_ups_are_capped(self, ha):
        from home_player.home_assistant import VolumeTooFast

        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.20
        published: list = []
        rv = self._receiver(ha, published, limit=None)
        with pytest.raises(VolumeTooFast):
            for _ in range(rv.MAX_UPS + 5):
                await rv.step("up")
        assert len(self._ups(ha)) == rv.MAX_UPS

    async def test_the_limit_is_checked_against_what_the_receiver_says(self, ha):
        # Turned up elsewhere (the receiver's own knob): the box must not
        # trust a stale level and step past the limit.
        from home_player.home_assistant import VolumeAboveLimit

        attrs = ha.states["media_player.receiver"]["attributes"]
        attrs["volume_level"] = 0.30
        published: list = []
        rv = self._receiver(ha, published, limit=0.60)
        await rv.step("up")
        await rv.settled()
        attrs["volume_level"] = 0.62
        with pytest.raises(VolumeAboveLimit):
            await rv.step("up")


class TestVolumeLimitEndpoints:
    def test_above_the_limit_is_409(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.60
        with _client(ha, receiver="media_player.receiver", volume_limit=60) as client:
            resp = client.post("/home-assistant/receiver/volume", json={"step": "up"})
        assert resp.status_code == 409
        assert not [c for c in ha.service_calls if c[0] == "media_player/volume_up"]

    def test_unlock_then_up(self, ha):
        ha.states["media_player.receiver"]["attributes"]["volume_level"] = 0.60
        with _client(ha, receiver="media_player.receiver", volume_limit=60) as client:
            resp = client.post("/home-assistant/receiver/volume/unlock")
            assert resp.status_code == 200
        assert [c for c in ha.service_calls if c[0] == "media_player/volume_up"]

    def test_the_default_limit_is_60(self):
        assert _config().volume_limit == 60
