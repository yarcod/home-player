"""The mood seeder: creates missing HA scenes/script, never overwrites."""

from __future__ import annotations

import json

import httpx

from home_player.seed_moods import seed

URL = "http://ha.test:8123"
TOKEN = "tok"
ALL_IDS = [
    "scene:home_player_film",
    "scene:home_player_paus",
    "scene:home_player_mys",
    "scene:home_player_allt_ljust",
    "script:home_player_godnatt",
]


class Fake:
    """Config store plus entity states that appear after a scene is posted."""

    def __init__(self, existing: set[str] = frozenset(), state_delay: int = 0):
        self.config: dict[str, dict] = {k: {"id": k} for k in existing}
        self.states: set[str] = set()
        self.log: list[tuple[str, str, dict | None]] = []
        self.state_delay = state_delay
        self._polls: dict[str, int] = {}

    def __call__(self, request: httpx.Request) -> httpx.Response:
        assert request.headers["authorization"] == f"Bearer {TOKEN}"
        path = request.url.path
        body = json.loads(request.content) if request.content else None
        self.log.append((request.method, path, body))
        if path.startswith("/api/states/"):
            ent = path.removeprefix("/api/states/")
            n = self._polls[ent] = self._polls.get(ent, 0) + 1
            ok = ent in self.states and n > self.state_delay
            return httpx.Response(200 if ok else 404)
        _, _, _, kind, _, cid = path.split("/")
        key = f"{kind}:{cid}"
        if request.method == "GET":
            return httpx.Response(200 if key in self.config else 404, json=self.config.get(key))
        self.config[key] = body
        if kind == "scene":
            self.states.add(f"scene.{cid}")
        return httpx.Response(200, json={"result": "ok"})


async def run(fake: Fake, **kw) -> list[str]:
    async def nosleep(_):
        pass

    async with httpx.AsyncClient(transport=httpx.MockTransport(fake)) as c:
        return await seed(c, URL, TOKEN, sleep=nosleep, **kw)


async def test_creates_missing_moods():
    fake = Fake()
    created = await run(fake)
    assert set(created) == {
        "scene.home_player_film",
        "scene.home_player_paus",
        "scene.home_player_mys",
        "scene.home_player_allt_ljust",
        "script.home_player_godnatt",
    }
    assert fake.config["scene:home_player_film"] == {
        "id": "home_player_film",
        "name": "Film",
        "icon": "mdi:movie-open",
        "entities": {
            "light.vardagsrum_vardagsrum": {"state": "on", "brightness": 38},
            "light.kok_kok": {"state": "on", "brightness": 26, "color_temp_kelvin": 2700},
            "light.hall_hall": {"state": "off"},
            "light.android_tv_ambilight": {"state": "on"},
        },
    }
    assert fake.config["script:home_player_godnatt"] == {
        "alias": "Godnatt",
        "icon": "mdi:weather-night",
        "sequence": [
            {
                "action": "light.turn_off",
                "target": {
                    "entity_id": [
                        "light.vardagsrum_vardagsrum",
                        "light.kok_kok",
                        "light.hall_hall",
                    ]
                },
            },
            {"action": "lock.lock", "target": {"entity_id": "lock.ytterdorr"}},
        ],
    }
    assert fake.config["scene:home_player_allt_ljust"]["name"] == "Allt ljust"
    icons = {k: v["icon"] for k, v in fake.config.items() if k.startswith("scene:")}
    assert icons == {
        "scene:home_player_film": "mdi:movie-open",
        "scene:home_player_paus": "mdi:pause-circle",
        "scene:home_player_mys": "mdi:candle",
        "scene:home_player_allt_ljust": "mdi:white-balance-sunny",
    }


async def test_scene_is_created_under_full_name_then_renamed():
    fake = Fake(existing={"scene:home_player_paus", "scene:home_player_mys",
                          "scene:home_player_allt_ljust", "script:home_player_godnatt"},
                state_delay=1)
    await run(fake)
    base = "/api/config/scene/config/home_player_film"
    assert [(m, p) for m, p, _ in fake.log if "film" in p] == [
        ("GET", base),
        ("POST", base),
        ("GET", "/api/states/scene.home_player_film"),
        ("GET", "/api/states/scene.home_player_film"),
        ("POST", base),
    ]
    posts = [b for m, p, b in fake.log if m == "POST"]
    assert [b["name"] for b in posts] == ["Home Player Film", "Film"]
    assert posts[0]["entities"] == posts[1]["entities"]
    assert [b["icon"] for b in posts] == ["mdi:movie-open", "mdi:movie-open"]


async def test_never_overwrites_existing():
    fake = Fake(existing=set(ALL_IDS))
    assert await run(fake) == []
    assert all(m == "GET" for m, _, _ in fake.log)


async def test_dry_run_writes_nothing():
    fake = Fake()
    created = await run(fake, dry_run=True)
    assert len(created) == 5
    assert all(m == "GET" for m, _, _ in fake.log)


async def test_lookup_error_creates_nothing_and_is_reported():
    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(401) if request.method == "GET" else httpx.Response(200)

    errors: list[str] = []
    async with httpx.AsyncClient(transport=httpx.MockTransport(handler)) as c:
        assert await seed(c, URL, TOKEN, errors=errors) == []
    assert len(errors) == 5


async def test_scene_that_never_appears_is_an_error_and_others_continue():
    fake = Fake()
    orig = fake.__call__

    def handler(request: httpx.Request) -> httpx.Response:
        if request.url.path == "/api/states/scene.home_player_film":
            return httpx.Response(404)
        return orig(request)

    errors: list[str] = []

    async def nosleep(_):
        pass

    async with httpx.AsyncClient(transport=httpx.MockTransport(handler)) as c:
        created = await seed(c, URL, TOKEN, sleep=nosleep, errors=errors)
    assert "scene.home_player_film" not in created
    assert "script.home_player_godnatt" in created
    assert len(errors) == 1
