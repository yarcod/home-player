"""Evening lights wired into the app: playback, streams, moods and settings."""

from __future__ import annotations

import time
from datetime import datetime

from fastapi.testclient import TestClient

from home_player.config import AppConfig
from home_player.evening_lights import EveningConfig
from home_player.home_control import Device, HomeControlError, Mood
from home_player.main import create_app
from home_player.settings_store import SettingsStore

FILM = "scene.home_player_film"
GODNATT = "script.home_player_godnatt"


class FakeControl:
    def __init__(self) -> None:
        self.calls: list[tuple] = []
        self.failing: set[str] = set()

    def _go(self, name, *args) -> None:
        self.calls.append((name, *args))
        if name in self.failing:
            raise HomeControlError(f"{name} failed")

    async def run_mood(self, mood_id, fade_s=0):
        self._go("run_mood", mood_id, fade_s)

    async def snapshot(self, name, of_mood):
        self._go("snapshot", name, of_mood)

    async def restore(self, name, fade_s=0):
        self._go("restore", name, fade_s)

    async def publish(self, event, data):
        self._go("publish", event, data)

    async def floor_rooms(self):
        return []

    async def house(self):
        return []

    async def moods(self):
        return [Mood("kväll", "Kväll", "mood")]

    async def activate(self, device_id):
        kind = "lock" if device_id.startswith("lock.") else "light"
        return Device(device_id, device_id, kind, True, 50, True, False, "on")

    async def lock(self, device_id):
        return Device(device_id, device_id, "lock", False, None, True, False, "locked")

    def lights(self) -> list[tuple]:
        return [c for c in self.calls if c[0] != "publish"]


def _client(tmp_path, at=datetime(2026, 12, 4, 20, 0), config=True):
    control = FakeControl()
    store = SettingsStore(tmp_path / "settings.json")
    app = create_app(
        config=AppConfig(evening_lights=EveningConfig() if config else None),
        home_control=control,
        settings_store=store,
        evening_clock=lambda: at,
    )
    return TestClient(app), control, store


def _report(client, session="s1", event="started", paused=False, from_tv=True):
    return client.post(
        "/play/jellyfin/" + "a" * 32 + "/report",
        json={
            "event": event,
            "play_session_id": session,
            "media_source_id": "m",
            "is_paused": paused,
            "from_tv": from_tv,
        },
    )


def _wait(cond, seconds=2.0) -> None:
    # The evening call runs in the background, on the app's own loop.
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if cond():
            return
        time.sleep(0.01)
    raise AssertionError("timed out waiting")


class FakeJellyfin:
    id = "jellyfin"
    poll_interval = 3600

    async def setup(self, config):
        return None

    async def poll(self):
        return []

    async def teardown(self):
        return None

    async def report_playback(self, **kwargs):
        return None


def _app(tmp_path, **kw):
    from home_player.providers import ProviderRegistry

    control = FakeControl()
    store = SettingsStore(tmp_path / "settings.json")
    reg = ProviderRegistry()
    reg.register(FakeJellyfin())
    app = create_app(
        config=AppConfig(evening_lights=EveningConfig()),
        registry=reg,
        home_control=control,
        settings_store=store,
        evening_clock=lambda: datetime(2026, 12, 4, 20, 0),
        **kw,
    )
    return TestClient(app), control, store


def test_tv_report_after_seven_dims(tmp_path):
    client, control, _ = _app(tmp_path)
    with client:
        assert _report(client).status_code == 204
        _wait(lambda: ("run_mood", FILM, 4) in control.calls)
        assert client.get("/home/evening").json()["run"] == "dimmed"


def test_report_without_from_tv_is_ignored(tmp_path):
    client, control, _ = _app(tmp_path)
    with client:
        assert _report(client, from_tv=False).status_code == 204
        time.sleep(0.1)
        assert control.lights() == []


def test_stopped_report_ends_the_session(tmp_path):
    client, control, _ = _app(tmp_path)
    with client:
        _report(client)
        _wait(lambda: ("run_mood", FILM, 4) in control.calls)
        _report(client, event="stopped", paused=True)
        _wait(lambda: client.get("/home/evening").json()["run"] == "ending")


def test_stream_started_from_tv_dims(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        assert client.post("/system/stream-started", json={"from_tv": True}).status_code == 204
        _wait(lambda: ("run_mood", FILM, 4) in control.calls)


def test_old_stream_started_without_body_still_204(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        assert client.post("/system/stream-started").status_code == 204
        assert client.post("/system/stream-ended").status_code == 204
        time.sleep(0.1)
        assert control.lights() == []


def test_mood_press_is_hands_off(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        client.post("/system/stream-started", json={"from_tv": True})
        _wait(lambda: ("run_mood", FILM, 4) in control.calls)
        assert client.post("/home/moods/kväll/run").status_code == 204
        assert client.get("/home/evening").json()["run"] == "hands_off"


def test_touched_fires_for_lights_and_moods_not_locks(tmp_path):
    client, control, _ = _app(tmp_path)

    def start(session):
        _report(client, session=session)
        _wait(lambda: client.get("/home/evening").json()["run"] == "dimmed")

    with client:
        start("s1")
        client.post("/home/devices/lock.door/lock")
        time.sleep(0.1)
        assert client.get("/home/evening").json()["run"] == "dimmed"
        client.post("/home/devices/lamp/activate")
        _wait(lambda: client.get("/home/evening").json()["run"] == "hands_off")
        client.post("/home/evening/sleeping")
        start("s2")
        client.post("/home/moods/kväll/run")
        _wait(lambda: client.get("/home/evening").json()["run"] == "hands_off")


def test_chip_off_persists_in_settings(tmp_path):
    client, _, store = _client(tmp_path)
    with client:
        r = client.post("/home/evening", json={"following": False})
        assert r.json()["following"] is False
        assert store.evening_off_until() == datetime(2026, 12, 5, 5, 0)
        assert client.get("/home").json()["evening"]["following"] is False
        assert client.post("/home/evening", json={"following": True}).json()["following"]
        assert store.evening_off_until() is None


def test_goodnight_route_runs_script(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        assert client.post("/home/goodnight").status_code == 204
    assert ("run_mood", GODNATT, 0) in control.calls


def test_goodnight_ha_down_is_502(tmp_path):
    client, control, _ = _client(tmp_path)
    control.failing.add("run_mood")
    with client:
        assert client.post("/home/goodnight").status_code == 502


def test_sleeping_ends_run_without_restore(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        client.post("/system/stream-started", json={"from_tv": True})
        _wait(lambda: client.get("/home/evening").json()["run"] == "dimmed")
        assert client.post("/home/evening/sleeping").status_code == 204
        assert client.get("/home/evening").json()["run"] == "idle"
    assert not [c for c in control.calls if c[0] == "restore"]


def test_unconfigured_evening_is_404_and_hooks_are_noops(tmp_path):
    client, control, _ = _client(tmp_path, config=False)
    with client:
        assert client.get("/home/evening").status_code == 404
        assert client.post("/home/evening/sleeping").status_code == 404
        assert client.post("/home/goodnight").status_code == 404
        assert client.post("/system/stream-started", json={"from_tv": True}).status_code == 204
        assert client.post("/home/moods/kväll/run").status_code == 204
        assert client.get("/home").json()["evening"] is None
    assert control.lights() == [("run_mood", "kväll", 0)]


def test_ticker_started_and_cancelled(tmp_path, monkeypatch):
    from home_player import evening_lights

    ticks = []
    orig = evening_lights.EveningLights.tick

    async def spy(self):
        ticks.append(1)
        await orig(self)

    monkeypatch.setattr(evening_lights.EveningLights, "tick", spy)
    client, _, _ = _client(tmp_path)
    with client:
        _wait(lambda: len(ticks) >= 2, seconds=3)


def test_second_stream_dims_again(tmp_path):
    from datetime import timedelta

    now = [datetime(2026, 12, 4, 20, 0)]
    control = FakeControl()
    app = create_app(
        config=AppConfig(evening_lights=EveningConfig()),
        home_control=control,
        settings_store=SettingsStore(tmp_path / "settings.json"),
        evening_clock=lambda: now[0],
    )
    snaps = lambda: [c for c in control.calls if c[0] == "snapshot"]  # noqa: E731
    with TestClient(app) as client:
        client.post("/system/stream-started", json={"from_tv": True})
        _wait(lambda: len(snaps()) == 1)
        client.post("/system/stream-ended", json={"from_tv": True})
        # The grace period passes; the ticker sees it and restores.
        now[0] += timedelta(seconds=90)
        _wait(lambda: client.get("/home/evening").json()["run"] == "idle", 3)
        client.post("/system/stream-started", json={"from_tv": True})
        _wait(lambda: len(snaps()) == 2)
        assert [c for c in control.calls if c[:2] == ("run_mood", FILM)][-1]


def test_second_start_without_end_still_restores(tmp_path):
    # Moonlight restarted without an end in between: the first stream must
    # not stay in the run, or the room stays dim all night.
    from datetime import timedelta

    now = [datetime(2026, 12, 4, 20, 0)]
    control = FakeControl()
    app = create_app(
        config=AppConfig(evening_lights=EveningConfig()),
        home_control=control,
        settings_store=SettingsStore(tmp_path / "settings.json"),
        evening_clock=lambda: now[0],
    )
    with TestClient(app) as client:
        client.post("/system/stream-started", json={"from_tv": True})
        _wait(lambda: client.get("/home/evening").json()["run"] == "dimmed")
        client.post("/system/stream-started", json={"from_tv": True})
        client.post("/system/stream-ended", json={"from_tv": True})
        _wait(lambda: client.get("/home/evening").json()["run"] == "ending")
        now[0] += timedelta(seconds=90)
        _wait(lambda: client.get("/home/evening").json()["run"] == "idle", 3)
    assert [c for c in control.calls if c[0] == "restore"]
    assert len([c for c in control.calls if c[0] == "snapshot"]) == 1


def test_first_report_as_progress_does_not_dim(tmp_path):
    client, control, _ = _app(tmp_path)
    with client:
        assert _report(client, event="progress").status_code == 204
        time.sleep(0.2)
        assert control.lights() == []
        assert client.get("/home/evening").json()["run"] == "idle"


def test_mood_run_takes_the_evening_moods_too(tmp_path):
    client, control, _ = _client(tmp_path)
    with client:
        assert client.post(f"/home/moods/{FILM}/run").status_code == 204
        assert client.post("/home/moods/scene.home_player_paus/run").status_code == 204
        assert client.post(f"/home/moods/{GODNATT}/run").status_code == 204
        assert client.post("/home/moods/script.unlock_door/run").status_code == 404
    assert ("run_mood", "script.unlock_door", 0) not in control.calls
