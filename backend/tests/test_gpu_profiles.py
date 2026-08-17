from pathlib import Path

import httpx
import pytest

from home_player import gpu_profiles as gpu_profiles_module
from home_player.gpu_profiles import GpuProfileStore
from home_player.main import create_app


def test_store_roundtrip_and_validation(tmp_path: Path):
    store = GpuProfileStore(tmp_path / "profiles.json")
    assert store.get("gamesync:1") is None
    store.set("gamesync:1", "Q-12C")
    assert store.get("gamesync:1") == "Q-12C"
    # survives reload
    assert GpuProfileStore(tmp_path / "profiles.json").get("gamesync:1") == "Q-12C"
    with pytest.raises(ValueError):
        store.set("gamesync:1", "Q-99C")


def test_set_cleans_up_temp_file_on_write_failure(tmp_path: Path, monkeypatch):
    store = GpuProfileStore(tmp_path / "profiles.json")

    def boom(*args, **kwargs):
        raise RuntimeError("disk full")

    monkeypatch.setattr(gpu_profiles_module.json, "dump", boom)

    with pytest.raises(RuntimeError, match="disk full"):
        store.set("gamesync:1", "Q-12C")

    # No stray mkstemp() file left behind, and the store itself was never written.
    assert list(tmp_path.iterdir()) == []


@pytest.fixture
def client(tmp_path):
    app = create_app(gpu_profile_store=GpuProfileStore(tmp_path / "profiles.json"))
    transport = httpx.ASGITransport(app=app)
    return httpx.AsyncClient(transport=transport, base_url="http://test")


async def test_profile_endpoints(client):
    resp = await client.get("/games/gamesync:1/gpu-profile")
    assert resp.status_code == 200 and resp.json() == {"profile": None}

    resp = await client.put("/games/gamesync:1/gpu-profile", json={"profile": "Q-24C"})
    assert resp.status_code == 204

    resp = await client.get("/games/gamesync:1/gpu-profile")
    assert resp.json() == {"profile": "Q-24C"}

    resp = await client.put("/games/gamesync:1/gpu-profile", json={"profile": "bogus"})
    assert resp.status_code == 422
