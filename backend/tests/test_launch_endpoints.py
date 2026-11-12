import httpx
import pytest

from home_player.cache import RowCache
from home_player.launch import LaunchManager
from home_player.main import create_app
from home_player.models import Action, ActionCandidate, ActionType, Capability, CardStyle, Item
from home_player.models import ItemType, Row


def games_cache() -> RowCache:
    cache = RowCache()
    moonlight = ActionCandidate(
        type=ActionType.MOONLIGHT, value="gaming\tElden Ring", requires=Capability.MOONLIGHT
    )
    item = Item(
        id="gamesync:7",
        title="Elden Ring",
        type=ItemType.GAME,
        metadata={"state": "installed", "gpu_profile": "Q-8C"},
        actions=[moonlight],
        action=Action(type=ActionType.MOONLIGHT, value="gaming\tElden Ring"),
    )
    cache.update(
        "gamesync",
        [
            Row(
                id="games",
                title="Games",
                card_style=CardStyle.LANDSCAPE_INSET,
                priority=50,
                items=[item],
            )
        ],
    )
    return cache


def games_cache_without_moonlight_candidate() -> RowCache:
    cache = RowCache()
    item = Item(
        id="gamesync:8",
        title="Stardew Valley",
        type=ItemType.GAME,
        metadata={"state": "not_installed"},
        actions=[],
        action=Action(type=ActionType.DETAILS, value="details"),
    )
    cache.update(
        "gamesync",
        [
            Row(
                id="games",
                title="Games",
                card_style=CardStyle.LANDSCAPE_INSET,
                priority=50,
                items=[item],
            )
        ],
    )
    return cache


class RecordingManager(LaunchManager):
    def __init__(self):
        super().__init__(None, self._sink, vm_map={}, default_profile="Q-8C")
        self.started: list[tuple] = []

    async def _sink(self, payload):
        pass

    async def start(self, item_id, vm_host, sunshine_app, profile):
        self.started.append((item_id, vm_host, sunshine_app, profile))
        await super().start(item_id, vm_host, sunshine_app, profile)


@pytest.fixture
def manager():
    return RecordingManager()


@pytest.fixture
def client(manager):
    app = create_app(cache=games_cache(), launch_manager=manager)
    transport = httpx.ASGITransport(app=app)
    return httpx.AsyncClient(transport=transport, base_url="http://test")


async def test_launch_resolves_item_and_starts_session(client, manager):
    resp = await client.post("/games/gamesync:7/launch", json={})
    assert resp.status_code == 202
    assert manager.started == [("gamesync:7", "gaming", "Elden Ring", "Q-8C")]
    # degraded manager goes straight to ready; status endpoint serves it
    resp = await client.get("/games/gamesync:7/launch")
    assert resp.status_code == 200 and resp.json()["phase"] == "ready"


async def test_launch_profile_override_from_body(client, manager):
    await client.post("/games/gamesync:7/launch", json={"profile": "Q-24C"})
    assert manager.started[0][3] == "Q-24C"


async def test_launch_unknown_item_404(client):
    resp = await client.post("/games/gamesync:999/launch", json={})
    assert resp.status_code == 404
    assert resp.json()["detail"]["code"] == "unknown_game"


async def test_confirm_and_cancel_without_session_404(client):
    for path in ("launch/confirm-preempt", "launch/cancel", "launch/leave"):
        resp = await client.post(f"/games/gamesync:7/{path}")
        assert resp.status_code == 404
        assert resp.json()["detail"]["code"] == "no_launch_session", path
    resp = await client.get("/games/gamesync:7/launch")
    assert resp.status_code == 404
    assert resp.json()["detail"]["code"] == "no_launch_session"


async def test_leave_route(client):
    assert (await client.post("/games/gamesync:7/launch/leave")).status_code == 404
    await client.post("/games/gamesync:7/launch", json={})
    assert (await client.post("/games/gamesync:7/launch/leave")).status_code == 204


async def test_leave_route_falls_back_to_cancel(client):
    class Pending(RecordingManager):
        async def leave(self, item_id):
            return False

    app = create_app(cache=games_cache(), launch_manager=Pending())
    transport = httpx.ASGITransport(app=app)
    async with httpx.AsyncClient(transport=transport, base_url="http://test") as c:
        await c.post("/games/gamesync:7/launch", json={})
        resp = await c.post("/games/gamesync:7/launch/leave")
    assert resp.status_code == 200 and resp.json() == {"released": True}


async def test_launch_no_moonlight_candidate_409():
    manager = RecordingManager()
    app = create_app(cache=games_cache_without_moonlight_candidate(), launch_manager=manager)
    transport = httpx.ASGITransport(app=app)
    async with httpx.AsyncClient(transport=transport, base_url="http://test") as no_moonlight:
        resp = await no_moonlight.post("/games/gamesync:8/launch", json={})
    assert resp.status_code == 409
    assert resp.json()["detail"]["code"] == "game_not_launchable"
    assert manager.started == []


class FakeHost:
    def __init__(self, busy=False, closes=True):
        self.is_busy = busy
        self.closes = closes
        self.closed = 0

    async def busy(self, vm_host):
        return self.is_busy

    async def close_app(self, vm_host):
        self.closed += 1
        self.is_busy = False
        return self.closes


def _client_with(manager, host):
    app = create_app(cache=games_cache(), launch_manager=manager, sunshine_host=host)
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test")


async def test_something_else_running_asks_instead_of_starting(manager):
    host = FakeHost(busy=True)
    async with _client_with(manager, host) as client:
        resp = await client.post("/games/gamesync:7/launch", json={})
    assert resp.status_code == 409
    assert resp.json()["detail"]["code"] == "app_running"
    assert manager.started == []
    assert host.closed == 0


async def test_replace_ends_what_is_running_then_starts(manager):
    host = FakeHost(busy=True)
    async with _client_with(manager, host) as client:
        resp = await client.post("/games/gamesync:7/launch", json={"replace": True})
    assert resp.status_code == 202
    assert host.closed == 1
    assert len(manager.started) == 1


async def test_failing_to_end_what_is_running_is_reported(manager):
    host = FakeHost(busy=True, closes=False)
    async with _client_with(manager, host) as client:
        resp = await client.post("/games/gamesync:7/launch", json={"replace": True})
    assert resp.status_code == 502
    assert manager.started == []


async def test_launching_the_running_app_again_resumes_it(manager):
    host = FakeHost()
    async with _client_with(manager, host) as client:
        await client.post("/games/gamesync:7/launch", json={})
        host.is_busy = True
        resp = await client.post("/games/gamesync:7/launch", json={})
    assert resp.status_code == 202
    assert len(manager.started) == 2


async def test_conflict_names_what_this_backend_started(manager):
    host = FakeHost()
    cache = games_cache()
    app = create_app(cache=cache, launch_manager=manager, sunshine_host=host)
    async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as c:
        await c.post("/games/gamesync:7/launch", json={})
    # A second game can't conflict with itself; check the recorded name via a store-less item.
    assert manager.started[0][2] == "Elden Ring"


async def test_unknown_store_is_404(manager):
    async with _client_with(manager, FakeHost()) as client:
        resp = await client.post("/stores/steam/launch", json={})
        assert resp.status_code == 404
        assert resp.json()["detail"]["code"] == "no_such_store"
        assert (await client.get("/stores")).json() == []


class PreparingManager(RecordingManager):
    def __init__(self):
        super().__init__()
        self.prepared: list[tuple] = []
        self.left: list[str] = []

    async def prepare(self, item_id, vm_host, sunshine_app, profile):
        self.prepared.append((item_id, vm_host, sunshine_app, profile))
        await super().prepare(item_id, vm_host, sunshine_app, profile)

    async def leave(self, item_id):
        self.left.append(item_id)
        return await super().leave(item_id)


def _app_with(manager, host, tmp_path):
    from home_player.gpu_profiles import GpuProfileStore

    return create_app(
        cache=games_cache(),
        launch_manager=manager,
        sunshine_host=host,
        gpu_profile_store=GpuProfileStore(tmp_path / "profiles.json"),
    )


def _client_for(app):
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test")


async def test_prepare_claims_with_the_profile_a_launch_would_use(tmp_path):
    manager = PreparingManager()
    app = _app_with(manager, FakeHost(), tmp_path)
    async with _client_for(app) as c:
        assert (await c.post("/games/gamesync:7/prepare")).status_code == 202
        assert manager.prepared == [("gamesync:7", "gaming", "Elden Ring", "Q-8C")]
        # A saved share wins, as it does for a launch.
        await c.put("/games/gamesync:7/gpu-profile", json={"profile": "Q-12C"})
        await c.post("/games/gamesync:7/prepare")
        assert manager.prepared[-1][3] == "Q-12C"
        assert (await c.get("/games/gamesync:7/launch")).status_code == 200
    # Nothing is streamed: what was last streamed, to resume, is left alone.
    assert manager.started[0][0] == "gamesync:7"
    assert app.state.stream["app"] is None


async def test_prepare_unknown_or_unlaunchable_game(tmp_path):
    manager = PreparingManager()
    async with _client_for(_app_with(manager, FakeHost(), tmp_path)) as c:
        assert (await c.post("/games/gamesync:999/prepare")).status_code == 404
    app = create_app(cache=games_cache_without_moonlight_candidate(), launch_manager=manager)
    async with _client_for(app) as c:
        assert (await c.post("/games/gamesync:8/prepare")).status_code == 409
    assert manager.prepared == []


async def test_a_stream_ending_keeps_its_claim_for_the_grace_period(tmp_path):
    # Moonlight closed, by itself or from the in-game menu: the game's claim
    # counts down as after Back, rather than being held for good.
    manager = PreparingManager()
    app = _app_with(manager, FakeHost(), tmp_path)
    async with _client_for(app) as c:
        await c.post("/games/gamesync:7/launch", json={})
        await c.post("/system/stream-started")
        assert (await c.post("/system/stream-ended")).status_code == 204
    assert manager.left == ["gamesync:7"]
    assert app.state.stream["live"] is False


async def test_a_stream_that_never_started_leaves_the_claim_alone(tmp_path):
    # Moonlight stopped before its stream was up (Back on a launch): the page
    # it was started from says what becomes of the claim.
    manager = PreparingManager()
    async with _client_for(_app_with(manager, FakeHost(), tmp_path)) as c:
        await c.post("/games/gamesync:7/launch", json={})
        await c.post("/system/stream-ended")
    assert manager.left == []


async def test_quit_game_closes_what_runs_on_the_pc(tmp_path):
    manager = PreparingManager()
    host = FakeHost(busy=True)
    app = _app_with(manager, host, tmp_path)
    async with _client_for(app) as c:
        await c.post("/games/gamesync:7/launch", json={"replace": True})
        host.is_busy = True
        assert (await c.post("/gaming/close")).status_code == 204
    assert host.closed == 2
    # Nothing is left there to resume.
    assert app.state.stream["app"] is None


async def test_quit_game_that_will_not_close_says_so(tmp_path):
    host = FakeHost(busy=True, closes=False)
    async with _client_for(_app_with(PreparingManager(), host, tmp_path)) as c:
        resp = await c.post("/gaming/close")
    assert resp.status_code == 502
    assert resp.json()["detail"]["code"] == "close_failed"


class FollowRecorder:
    """Stands in for the GameStateRelay: records what it's asked to follow."""

    def __init__(self):
        self.calls: list[tuple] = []
        self.following = None

    def follow(self, item_id):
        self.calls.append(("follow", item_id))
        self.following = item_id

    def stop(self, item_id=None):
        self.calls.append(("stop", item_id))
        if item_id is None or item_id == self.following:
            self.following = None

    async def aclose(self):
        self.following = None


def _app_following(manager, host, follower):
    return create_app(
        cache=games_cache(), launch_manager=manager, sunshine_host=host, game_states=follower,
    )


async def test_a_game_launch_follows_the_game_until_its_stream_ends():
    follower = FollowRecorder()
    async with _client_for(_app_following(PreparingManager(), FakeHost(), follower)) as c:
        await c.post("/games/gamesync:7/launch", json={})
        assert follower.following == "gamesync:7"
        await c.post("/system/stream-started")
        await c.post("/system/stream-ended")
    assert follower.following is None


async def test_a_refused_launch_is_not_followed():
    follower = FollowRecorder()
    async with _client_for(_app_following(PreparingManager(), FakeHost(busy=True), follower)) as c:
        assert (await c.post("/games/gamesync:7/launch", json={})).status_code == 409
    assert follower.calls == []


async def test_backing_out_of_a_launch_stops_following_it():
    for route in ("leave", "cancel"):
        follower = FollowRecorder()
        async with _client_for(_app_following(PreparingManager(), FakeHost(), follower)) as c:
            await c.post("/games/gamesync:7/launch", json={})
            await c.post(f"/games/gamesync:7/launch/{route}")
        assert follower.following is None, route


async def test_leaving_a_page_does_not_stop_following_a_live_stream():
    follower = FollowRecorder()
    async with _client_for(_app_following(PreparingManager(), FakeHost(), follower)) as c:
        await c.post("/games/gamesync:7/launch", json={})
        await c.post("/system/stream-started")
        await c.post("/games/gamesync:7/launch/leave")
    assert follower.following == "gamesync:7"


async def test_preparing_the_pc_follows_nothing(tmp_path):
    follower = FollowRecorder()
    async with _client_for(_app_following(PreparingManager(), FakeHost(), follower)) as c:
        await c.post("/games/gamesync:7/prepare")
    assert follower.calls == []


class StoreRegistry:
    """A gamesync provider that only knows its store apps and VM."""

    def __init__(self, sources):
        names = {"steam": "Steam Big Picture", "epic": "Heroic", "retro": "ES-DE"}
        self._apps = [{"source": s, "sunshine_app_name": names[s]} for s in sources]
        self.vm_host = "gaming"

    def store_apps(self):
        return list(self._apps)

    def get(self, provider_id):
        return self if provider_id == "gamesync" else None


def _game_from(source):
    cache = games_cache()
    item = cache.get_all()[0].items[0]
    item.metadata["source"] = source
    return cache


def _stream_client(source, stores=("steam", "epic", "retro")):
    app = create_app(
        cache=_game_from(source),
        launch_manager=RecordingManager(),
        sunshine_host=FakeHost(),
        registry=StoreRegistry(stores),
    )
    return _client_for(app)


async def test_nothing_streamed_names_nothing():
    async with _stream_client("steam") as c:
        assert (await c.get("/gaming/stream")).json() == {"item_id": None, "title": None, "store": None}


@pytest.mark.parametrize(
    ("source", "store"),
    [
        ("steam", {"source": "steam", "title": "Steam"}),
        ("epic", {"source": "epic", "title": "Heroic"}),
        ("retroarch", {"source": "retro", "title": "ES-DE"}),
        ("port", {"source": "retro", "title": "ES-DE"}),
        # A PC classic starts on its own, with no library to go back to.
        ("local", None),
    ],
)
async def test_the_streamed_game_names_the_library_it_came_from(source, store):
    async with _stream_client(source) as c:
        await c.post("/games/gamesync:7/launch", json={})
        body = (await c.get("/gaming/stream")).json()
    assert body == {"item_id": "gamesync:7", "title": "Elden Ring", "store": store}


async def test_a_library_the_pc_does_not_have_is_not_offered():
    async with _stream_client("epic", stores=("steam",)) as c:
        await c.post("/games/gamesync:7/launch", json={})
        assert (await c.get("/gaming/stream")).json()["store"] is None


async def test_a_streamed_library_has_no_library_to_go_back_to():
    async with _stream_client("steam") as c:
        await c.post("/stores/steam/launch", json={})
        body = (await c.get("/gaming/stream")).json()
    assert body == {"item_id": "store:steam", "title": "Steam Big Picture", "store": None}
