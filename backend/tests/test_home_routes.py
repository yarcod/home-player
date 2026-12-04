"""The /home routes, against an in-memory HomeControl."""

from __future__ import annotations

from fastapi.testclient import TestClient

from home_player.config import AppConfig
from home_player.home_control import Device, HomeControlError, Mood, Room, UnknownDevice
from home_player.main import create_app


def _dev(id: str = "lamp", kind="light", on=True, level=50) -> Device:
    return Device(id, id.title(), kind, on, level, True, False, "on")


class FakeControl:
    def __init__(self) -> None:
        self.calls: list[tuple] = []
        self.fail: Exception | None = None

    def _go(self, *call) -> None:
        self.calls.append(call)
        if self.fail:
            raise self.fail

    async def floor_rooms(self):
        self._go("floor_rooms")
        return [Room("vr", "Vardagsrum", [_dev()])]

    async def house(self):
        self._go("house")
        return [_dev("door", "lock", False, None)]

    async def moods(self):
        self._go("moods")
        return [Mood("kväll", "Kväll", "cozy")]

    async def activate(self, device_id):
        self._go("activate", device_id)
        if device_id.startswith("lock."):
            raise ValueError("a lock needs a direction")
        return _dev(device_id)

    async def set_level(self, device_id, pct):
        self._go("set_level", device_id, pct)
        return _dev(device_id, level=pct)

    async def lock(self, device_id):
        self._go("lock", device_id)
        return _dev(device_id, "lock", False, None)

    async def unlock(self, device_id):
        self._go("unlock", device_id)
        return _dev(device_id, "lock", True, None)

    async def run_mood(self, mood_id, fade_s=0):
        self._go("run_mood", mood_id)

    async def snapshot(self, name, of_mood): ...
    async def restore(self, name, fade_s=0): ...
    async def publish(self, event, data): ...


def _client(control=None) -> tuple[TestClient, FakeControl]:
    control = control or FakeControl()
    return TestClient(create_app(config=AppConfig(), home_control=control)), control


def test_home_lists_moods_house_rooms():
    client, _ = _client()
    body = client.get("/home").json()
    assert body["configured"] is True
    assert body["moods"] == [{"id": "kväll", "name": "Kväll", "icon": "cozy"}]
    assert body["house"][0]["id"] == "door"
    assert body["rooms"][0]["devices"][0]["id"] == "lamp"
    assert body["evening"] is None


def test_home_unconfigured_is_not_an_error():
    with TestClient(create_app(config=AppConfig())) as client:
        r = client.get("/home")
    assert r.status_code == 200
    assert r.json() == {
        "configured": False, "moods": [], "house": [], "rooms": [], "evening": None
    }


def test_activate_lock_is_400():
    client, _ = _client()
    assert client.post("/home/devices/lock.door/activate").status_code == 400


def test_level_out_of_range_is_422():
    client, control = _client()
    assert client.post("/home/devices/lamp/level", json={"pct": 101}).status_code == 422
    assert client.post("/home/devices/lamp/level", json={"pct": -1}).status_code == 422
    assert control.calls == []
    r = client.post("/home/devices/lamp/level", json={"pct": 30})
    assert r.status_code == 200 and r.json()["level"] == 30


def test_unlock_passes_through():
    client, control = _client()
    r = client.post("/home/devices/door/unlock", json={"confirmed": True})
    assert r.status_code == 200 and r.json()["on"] is True
    assert ("unlock", "door") in control.calls
    assert client.post("/home/devices/door/lock").json()["on"] is False


def test_home_control_error_is_502():
    client, control = _client()
    control.fail = HomeControlError("down")
    assert client.get("/home").status_code == 502
    assert client.post("/home/devices/lamp/activate").status_code == 502


def test_unknown_device_is_404():
    client, control = _client()
    control.fail = UnknownDevice("nope")
    assert client.post("/home/devices/nope/activate").status_code == 404


def test_mood_run_is_204():
    client, control = _client()
    r = client.post("/home/moods/kväll/run")
    assert r.status_code == 204 and r.content == b""
    assert ("run_mood", "kväll") in control.calls


def test_unlock_without_confirmation_is_422():
    client, control = _client()
    assert client.post("/home/devices/door/unlock").status_code == 422
    r = client.post("/home/devices/door/unlock", json={"confirmed": False})
    assert r.status_code == 422
    assert not [c for c in control.calls if c[0] == "unlock"]


def test_mood_run_refuses_anything_not_offered():
    # Only the moods on screen run; any other scene or script (one that
    # unlocks the door, say) is unknown here.
    client, control = _client()
    assert client.post("/home/moods/script.unlock_door/run").status_code == 404
    assert not [c for c in control.calls if c[0] == "run_mood"]
