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
from home_player.home_assistant import HomeAssistantClient, HomeAssistantConfig, to_entity
from home_player.main import create_app

TOKEN = "long-lived-token"


def _state(entity_id: str, state: str, **attributes) -> dict:
    return {"entity_id": entity_id, "state": state, "attributes": attributes}


class FakeHA:
    def __init__(self, states: list[dict], labelled: list[str] | None = None):
        self.states = {s["entity_id"]: s for s in states}
        self.labelled = labelled or []
        self.requests: list[httpx.Request] = []
        self.online = True

    def __call__(self, request: httpx.Request) -> httpx.Response:
        self.requests.append(request)
        if not self.online:
            raise httpx.ConnectError("connection refused", request=request)
        if request.headers.get("authorization") != f"Bearer {TOKEN}":
            return httpx.Response(401)
        path = request.url.path
        if path == "/api/template":
            # HA renders templates to plain text, not JSON.
            return httpx.Response(200, text=json.dumps(self.labelled))
        if path == "/api/states":
            return httpx.Response(200, json=list(self.states.values()))
        if path.startswith("/api/states/"):
            found = self.states.get(path.removeprefix("/api/states/"))
            if found is None:
                return httpx.Response(404, json={"message": "Entity not found."})
            return httpx.Response(200, json=found)
        if path.startswith("/api/services/"):
            return httpx.Response(200, json=[])
        return httpx.Response(404)

    @property
    def service_calls(self) -> list[tuple[str, dict]]:
        return [
            (r.url.path.removeprefix("/api/services/"), json.loads(r.content))
            for r in self.requests
            if r.url.path.startswith("/api/services/")
        ]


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
        labelled=["switch.fan_plug", "sensor.temp", "light.lamp", "light.gone"],
    )


class TestConfig:
    def test_absent_means_off(self):
        assert AppConfig().home_assistant is None

    def test_defaults(self):
        cfg = _config()
        assert cfg.label == "home_player"
        assert cfg.entities == []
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


class TestToEntity:
    def test_light_brightness_is_a_percentage(self):
        e = to_entity(_state("light.lamp", "on", friendly_name="Lamp", brightness=255))
        assert e["brightness"] == 100
        assert e["on"] is True
        assert e["actionable"] is True

    def test_off_light_has_no_brightness(self):
        assert to_entity(_state("light.lamp", "off"))["brightness"] is None

    def test_name_falls_back_to_entity_id(self):
        assert to_entity(_state("switch.x", "off"))["name"] == "switch.x"

    def test_sensor_is_not_actionable_and_has_a_unit(self):
        e = to_entity(_state("sensor.temp", "21", unit_of_measurement="°C"))
        assert e == {
            "entity_id": "sensor.temp",
            "name": "sensor.temp",
            "domain": "sensor",
            "state": "21",
            "on": None,
            "actionable": False,
            "brightness": None,
            "unit": "°C",
        }

    @pytest.mark.parametrize(
        ("entity_id", "state", "on"),
        [
            ("cover.garage", "open", True),
            ("cover.garage", "closed", False),
            ("media_player.tv", "playing", True),
            ("media_player.tv", "paused", None),
            ("lock.door", "unlocked", True),
            ("lock.door", "locked", False),
            ("binary_sensor.door", "off", False),
            ("sensor.door", "closed", None),
        ],
    )
    def test_on(self, entity_id, state, on):
        assert to_entity(_state(entity_id, state))["on"] is on


class TestNotConfigured:
    def test_get_says_so(self):
        with TestClient(create_app(config=AppConfig())) as client:
            resp = client.get("/home-assistant")
        assert resp.status_code == 200
        assert resp.json() == {"configured": False, "entities": []}

    @pytest.mark.parametrize(
        ("path", "body"),
        [
            ("/home-assistant/entities/light.lamp/activate", None),
            ("/home-assistant/receiver/volume", {"step": "up"}),
            ("/home-assistant/tv/on", None),
        ],
    )
    def test_posts_are_404(self, path, body):
        with TestClient(create_app(config=AppConfig())) as client:
            resp = client.post(path, json=body)
        assert resp.status_code == 404
        assert resp.json() == {"detail": "Home Assistant is not configured"}


class TestEntities:
    def test_label_entities_sorted_by_name(self, ha):
        with _client(ha) as client:
            resp = client.get("/home-assistant")
        assert resp.status_code == 200
        body = resp.json()
        assert body["configured"] is True
        # Sorted by friendly name; the id HA has no state for is dropped.
        assert [e["entity_id"] for e in body["entities"]] == [
            "sensor.temp", "switch.fan_plug", "light.lamp",
        ]
        template = json.loads(ha.requests[0].content)["template"]
        assert template == '{{ label_entities("home_player") | list | tojson }}'
        # One states call for the lot, not one per entity.
        assert [r.url.path for r in ha.requests] == ["/api/template", "/api/states"]

    def test_custom_label(self, ha):
        with _client(ha, label="living_room") as client:
            client.get("/home-assistant")
        assert "living_room" in json.loads(ha.requests[0].content)["template"]

    def test_explicit_list_wins_and_keeps_its_order(self, ha):
        with _client(ha, entities=["light.lamp", "light.gone", "sensor.temp"]) as client:
            body = client.get("/home-assistant").json()
        assert [e["entity_id"] for e in body["entities"]] == ["light.lamp", "sensor.temp"]
        assert "/api/template" not in [r.url.path for r in ha.requests]

    def test_unreachable_is_502(self, ha):
        ha.online = False
        with _client(ha) as client:
            resp = client.get("/home-assistant")
        assert resp.status_code == 502
        assert resp.json()["detail"]

    def test_bad_token_is_502(self, ha):
        config = _config(token="wrong")
        client = HomeAssistantClient(
            config, client=httpx.AsyncClient(transport=httpx.MockTransport(ha))
        )
        app = create_app(config=AppConfig(home_assistant=config), home_assistant=client)
        with TestClient(app) as c:
            resp = c.get("/home-assistant")
        assert resp.status_code == 502
        assert "token" in resp.json()["detail"]

    def test_unreadable_label_list_is_502(self, ha):
        def handler(request: httpx.Request) -> httpx.Response:
            return httpx.Response(200, text="not json")

        config = _config()
        client = HomeAssistantClient(
            config, client=httpx.AsyncClient(transport=httpx.MockTransport(handler))
        )
        app = create_app(config=AppConfig(home_assistant=config), home_assistant=client)
        with TestClient(app) as c:
            assert c.get("/home-assistant").status_code == 502


class TestActivate:
    @pytest.mark.parametrize(
        ("entity_id", "service"),
        [
            ("light.lamp", "light/toggle"),
            ("switch.fan_plug", "switch/toggle"),
            ("scene.movie", "scene/turn_on"),
            ("media_player.tv", "media_player/media_play_pause"),
        ],
    )
    def test_calls_the_domain_service(self, ha, entity_id, service):
        with _client(ha) as client:
            resp = client.post(f"/home-assistant/entities/{entity_id}/activate")
        assert resp.status_code == 200
        assert ha.service_calls == [(service, {"entity_id": entity_id})]
        # The answer is read after the call, so it shows the new state.
        assert ha.requests[-1].url.path == f"/api/states/{entity_id}"
        assert resp.json()["entity_id"] == entity_id

    def test_button_is_pressed(self):
        ha = FakeHA([_state("input_button.doorbell", "unknown")])
        with _client(ha) as client:
            assert client.post(
                "/home-assistant/entities/input_button.doorbell/activate"
            ).status_code == 200
        assert ha.service_calls == [("input_button/press", {"entity_id": "input_button.doorbell"})]

    def test_locked_lock_unlocks(self, ha):
        with _client(ha) as client:
            client.post("/home-assistant/entities/lock.front_door/activate")
        assert ha.service_calls == [("lock/unlock", {"entity_id": "lock.front_door"})]

    def test_unlocked_lock_locks(self, ha):
        ha.states["lock.front_door"]["state"] = "unlocked"
        with _client(ha) as client:
            client.post("/home-assistant/entities/lock.front_door/activate")
        assert ha.service_calls == [("lock/lock", {"entity_id": "lock.front_door"})]

    def test_returns_the_fresh_entity(self, ha):
        with _client(ha) as client:
            body = client.post("/home-assistant/entities/light.lamp/activate").json()
        assert body == {
            "entity_id": "light.lamp",
            "name": "Lamp",
            "domain": "light",
            "state": "on",
            "on": True,
            "actionable": True,
            "brightness": 50,
            "unit": None,
        }

    def test_sensor_is_400_and_never_reaches_ha(self, ha):
        with _client(ha) as client:
            resp = client.post("/home-assistant/entities/sensor.temp/activate")
        assert resp.status_code == 400
        assert ha.requests == []

    @pytest.mark.parametrize("entity_id", ["light", "Light.Lamp", "light.lamp-1", "light..x"])
    def test_malformed_id_is_400(self, ha, entity_id):
        with _client(ha) as client:
            resp = client.post(f"/home-assistant/entities/{entity_id}/activate")
        assert resp.status_code == 400
        assert ha.requests == []

    def test_unknown_entity_is_404(self, ha):
        with _client(ha) as client:
            resp = client.post("/home-assistant/entities/light.gone/activate")
        assert resp.status_code == 404

    def test_unreachable_is_502(self, ha):
        ha.online = False
        with _client(ha) as client:
            resp = client.post("/home-assistant/entities/light.lamp/activate")
        assert resp.status_code == 502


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


class TestOwnClient:
    def test_built_from_config_without_injection(self, monkeypatch):
        # No client handed in: the app makes its own from the config.
        seen = []

        async def fake_entities(self):
            seen.append(self.config.url)
            return []

        monkeypatch.setattr(HomeAssistantClient, "entities", fake_entities)
        app = create_app(config=AppConfig(home_assistant=_config()))
        with TestClient(app) as client:
            assert client.get("/home-assistant").json() == {"configured": True, "entities": []}
        assert seen == ["http://ha.local:8123"]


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
