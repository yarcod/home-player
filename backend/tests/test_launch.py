import asyncio
import time

import httpx
import pytest

from home_player.launch import LaunchManager, derive_phase

DOC_PENDING = {
    "claims": [
        {
            "vm": "gaming-1",
            "profile": "Q-12C",
            "tier": "game",
            "status": "pending",
            "reason": "blocked by active session on gaming-2",
            "blocked_by_active": ["gaming-2"],
        }
    ]
}
# The daemon always includes started_at on an in-progress reconcile.
DOC_RECONF = {
    "claims": [{"vm": "gaming-1", "profile": "Q-12C", "tier": "game", "status": "reconciling"}],
    "reconcile": {
        "phase": "reconfiguring_gpu",
        "step": "destroy_mdevs",
        "started_at": "2026-07-05T12:00:00Z",
    },
}
DOC_READY = {
    "claims": [{"vm": "gaming-1", "profile": "Q-12C", "tier": "game", "status": "satisfied"}]
}
# `{"seq":0,...,"vms":null,"claims":null}` is what the daemon emits at boot.
DOC_BOOT = {
    "seq": 0,
    "gpu": {"layout_profile": "", "slices": None},
    "vms": None,
    "claims": None,
}


@pytest.mark.parametrize(
    ("doc", "vm", "expected"),
    [
        pytest.param(
            DOC_PENDING,
            "gaming-1",
            ("pending_confirmation", "blocked by active session on gaming-2", ["gaming-2"]),
            id="pending-blocked",
        ),
        pytest.param(
            DOC_RECONF,
            "gaming-1",
            ("reconfiguring_gpu", None, []),
            id="claim-reconciling-falls-through-to-phase-map",
        ),
        pytest.param(DOC_READY, "gaming-1", ("ready", None, []), id="satisfied"),
        pytest.param({"claims": []}, "gaming-1", ("allocating", None, []), id="empty-claims"),
        pytest.param({"claims": None}, "gaming-1", ("allocating", None, []), id="null-claims"),
        pytest.param(DOC_BOOT, "gaming-1", ("allocating", None, []), id="boot-doc-all-null"),
    ],
)
def test_derive_phase_mapping(doc, vm, expected):
    assert derive_phase(doc, vm) == expected


class FakeClient:
    def __init__(self):
        self.claims: list[tuple] = []
        self.deleted: list[str] = []
        self._queues: list[asyncio.Queue] = []

    async def put_claim(self, vm, profile, tier="game", preempt_active=False):
        self.claims.append((vm, profile, preempt_active))
        return DOC_PENDING

    async def delete_claim(self, vm):
        self.deleted.append(vm)

    def subscribe(self):
        q = asyncio.Queue()
        self._queues.append(q)
        return q

    def unsubscribe(self, q):
        self._queues.remove(q)

    def push(self, doc):
        for q in self._queues:
            q.put_nowait(doc)


def collector():
    sent = []

    async def broadcast(payload):
        sent.append(payload)

    return sent, broadcast


async def poll_until(predicate, timeout: float = 2.0, interval: float = 0.01) -> None:
    """Poll `predicate()` until it's truthy, instead of a fixed sleep - keeps
    these tests from flaking under CI load while still failing fast (within
    `timeout`) if the session task never reaches the expected state."""
    deadline = asyncio.get_running_loop().time() + timeout
    while not predicate():
        if asyncio.get_running_loop().time() >= deadline:
            raise AssertionError(f"condition not met within {timeout}s")
        await asyncio.sleep(interval)


async def test_full_flow_pending_confirm_ready():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={"gaming": "gaming-1"}, default_profile="Q-8C")

    await mgr.start("gamesync:7", "gaming", "Cyberpunk 2077", "Q-12C")
    await asyncio.sleep(0)  # let the session task run to its first await
    assert client.claims == [("gaming-1", "Q-12C", False)]
    assert sent[-1]["phase"] == "pending_confirmation"
    assert sent[-1]["blocked_by"] == ["gaming-2"]

    assert await mgr.confirm("gamesync:7")
    assert client.claims[-1] == ("gaming-1", "Q-12C", True)

    client.push(DOC_RECONF)
    await poll_until(lambda: sent and sent[-1]["phase"] == "reconfiguring_gpu")

    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    assert sent[-1] == {
        "type": "launch_session",
        "item_id": "gamesync:7",
        "phase": "ready",
        "reason": None,
        "blocked_by": [],
        "profile": "Q-12C",
        "release_at": None,
        "action": {"type": "moonlight", "value": "gaming\tCyberpunk 2077"},
    }
    assert mgr.status("gamesync:7")["phase"] == "ready"


async def test_degraded_mode_is_instant_ready():
    sent, broadcast = collector()
    mgr = LaunchManager(None, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.start("gamesync:7", "gaming", "Elden Ring", None)
    assert sent[-1]["phase"] == "ready"
    assert sent[-1]["action"]["value"] == "gaming\tElden Ring"


async def test_timeout_deletes_claim_and_fails():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", timeout=0.05)
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await poll_until(lambda: sent and sent[-1]["phase"] == "failed")
    assert client.deleted == ["gaming-1"]


async def test_cancel():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert await mgr.cancel("gamesync:7")
    assert client.deleted == ["gaming-1"]
    assert sent[-1]["phase"] == "failed" and sent[-1]["reason"] == "cancelled"


async def ready_session(grace=0.05, vm="gaming-1"):
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", grace=grace)
    await mgr.start("gamesync:7", vm, "Elden Ring", None)
    await asyncio.sleep(0)
    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    return mgr, client, sent


async def test_cancel_after_ready_releases_now():
    mgr, client, sent = await ready_session(grace=60)
    assert await mgr.leave("gamesync:7")
    assert sent[-1]["release_at"] is not None
    assert await mgr.cancel("gamesync:7")
    assert client.deleted == ["gaming-1"]
    assert mgr._releases == {}
    assert sent[-1]["phase"] == "ready" and sent[-1]["release_at"] is None


async def test_leave_after_ready_keeps_claim_then_releases():
    mgr, client, sent = await ready_session(grace=0.05)
    assert await mgr.leave("gamesync:7")
    assert client.deleted == []
    assert sent[-1]["release_at"] is not None
    await poll_until(lambda: client.deleted == ["gaming-1"])
    await poll_until(lambda: mgr._releases == {})


async def test_leave_while_pending_confirmation_cancels():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", grace=60)
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert sent[-1]["phase"] == "pending_confirmation"
    assert not await mgr.leave("gamesync:7")
    assert client.deleted == ["gaming-1"]
    assert sent[-1]["reason"] == "cancelled"
    assert mgr._releases == {}


async def test_new_start_on_same_vm_cancels_pending_release():
    mgr, client, sent = await ready_session(grace=0.05)
    await mgr.leave("gamesync:7")
    await mgr.start("gamesync:8", "gaming-1", "Other", None)
    await asyncio.sleep(0.15)
    assert client.deleted == []
    assert mgr._releases == {}


async def test_leave_by_superseded_session_leaves_vm_claim_alone():
    mgr, client, sent = await ready_session(grace=0.05)
    await mgr.start("gamesync:8", "gaming-1", "Other", None)
    assert await mgr.leave("gamesync:7")
    assert mgr._releases == {}
    await asyncio.sleep(0.15)
    assert client.deleted == []


async def test_cancel_by_superseded_session_leaves_vm_claim_alone():
    mgr, client, sent = await ready_session(grace=60)
    await mgr.start("gamesync:8", "gaming-1", "Other", None)
    await mgr.cancel("gamesync:7")
    assert client.deleted == []


async def test_new_start_clears_stale_release_at_on_old_session():
    mgr, client, sent = await ready_session(grace=60)
    await mgr.leave("gamesync:7")
    assert mgr.status("gamesync:7")["release_at"] is not None
    await mgr.start("gamesync:8", "gaming-1", "Other", None)
    assert mgr.status("gamesync:7")["release_at"] is None
    await mgr.aclose()


async def test_emit_carries_profile_and_release_at():
    mgr, client, sent = await ready_session(grace=60)
    assert sent[-1]["profile"] == "Q-8C" and sent[-1]["release_at"] is None
    await mgr.leave("gamesync:7")
    assert sent[-1]["release_at"] > time.time() + 50
    await mgr.aclose()
    assert mgr._releases == {}


async def test_confirm_after_failed_is_noop():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", timeout=0.05)
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await poll_until(lambda: sent and sent[-1]["phase"] == "failed")
    claims_before = list(client.claims)

    assert not await mgr.confirm("gamesync:7")

    assert client.claims == claims_before


class RejectingClient:
    """put_claim raises an httpx.HTTPStatusError, like a daemon 400 rejection
    (e.g. an unmapped vm_host when gpu_manager.vm_map is missing an entry)."""

    def __init__(self, body: str):
        request = httpx.Request("PUT", "http://gpu-manager.test/v1/claims/gaming")
        response = httpx.Response(400, text=body, request=request)
        self._error = httpx.HTTPStatusError("rejected", request=request, response=response)

    async def put_claim(self, vm, profile, tier="game", preempt_active=False):
        raise self._error

    async def delete_claim(self, vm):
        pass

    def subscribe(self):
        return asyncio.Queue()

    def unsubscribe(self, q):
        pass


async def test_daemon_rejection_fails_loudly_no_action():
    sent, broadcast = collector()
    client = RejectingClient('unknown vm "gaming"')
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert sent[-1]["phase"] == "failed"
    assert "unknown vm" in sent[-1]["reason"]
    assert sent[-1]["action"] is None


class UnreachableClient:
    """put_claim raises a transport-level error, like the daemon being down."""

    async def put_claim(self, vm, profile, tier="game", preempt_active=False):
        raise httpx.ConnectError("connection refused")

    async def delete_claim(self, vm):
        pass

    def subscribe(self):
        return asyncio.Queue()

    def unsubscribe(self, q):
        pass


async def test_daemon_unreachable_still_degrades_to_ready():
    sent, broadcast = collector()
    client = UnreachableClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert sent[-1]["phase"] == "ready"


async def test_aclose_cancels_pending_session_task():
    """A session stuck awaiting q.get() forever (daemon never pushes another
    doc, no timeout hit) must not be left dangling at app shutdown - that's
    the "Task was destroyed but it is pending" teardown warning, and a
    timeout firing after the client closed would delete_claim against a dead
    client."""
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")

    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)  # let _run make its first put_claim call and block on q.get()
    task = mgr._sessions["gamesync:7"].task
    assert task is not None and not task.done()

    await mgr.aclose()  # must not raise

    assert task.done()
    assert task.cancelled()
    # Status endpoint may still be queried during shutdown - sessions survive.
    assert mgr.status("gamesync:7") is not None


async def test_aclose_is_a_noop_with_no_sessions():
    sent, broadcast = collector()
    mgr = LaunchManager(None, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.aclose()  # must not raise


async def test_aclose_skips_already_finished_session_tasks():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")

    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    task = mgr._sessions["gamesync:7"].task
    assert task.done() and not task.cancelled()

    await mgr.aclose()  # must not raise or re-cancel a finished task

    assert task.done() and not task.cancelled()


async def test_ready_carries_a_pin_when_this_box_is_not_paired():
    sent, broadcast = collector()
    asked = []

    async def pairing(vm_host):
        asked.append(vm_host)
        return "0421"

    mgr = LaunchManager(None, broadcast, vm_map={}, default_profile="Q-8C", pairing=pairing)
    await mgr.start("gamesync:7", "gaming", "Elden Ring", None)
    assert sent[-1]["action"]["value"] == "gaming\tElden Ring\t0421"
    assert asked == ["gaming"]


async def test_ready_has_no_pin_when_already_paired():
    sent, broadcast = collector()

    async def pairing(vm_host):
        return None

    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", pairing=pairing)
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    assert sent[-1]["action"]["value"] == "gaming-1\tElden Ring"


async def test_pairing_is_checked_once_the_pc_is_ready_not_before():
    sent, broadcast = collector()
    asked = []

    async def pairing(vm_host):
        asked.append(vm_host)
        return "0421"

    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", pairing=pairing)
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert asked == []  # the PC is still asleep; Sunshine can't answer yet
    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    assert asked == ["gaming-1"]
    assert sent[-1]["action"]["value"] == "gaming-1\tElden Ring\t0421"


async def test_prepare_keeps_the_claim_counting_down_from_the_start():
    # "Prepare the gaming PC": claimed and waking with no game to stream, kept
    # as after Back, so every message already says when it lets go.
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", grace=0.2)
    await mgr.prepare("gamesync:7", "gaming-1", "Elden Ring", "Q-12C")
    await asyncio.sleep(0)
    assert client.claims == [("gaming-1", "Q-12C", False)]
    assert sent[-1]["release_at"] is not None
    client.push(DOC_READY)
    await poll_until(lambda: sent[-1]["phase"] == "ready")
    assert sent[-1]["release_at"] is not None
    await poll_until(lambda: client.deleted == ["gaming-1"])


async def test_prepare_blocked_by_something_outranking_a_game_names_it():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", grace=60)
    await mgr.prepare("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    assert sent[-1]["phase"] == "pending_confirmation"
    assert sent[-1]["blocked_by"] == ["gaming-2"]
    assert sent[-1]["release_at"] is not None
    await mgr.aclose()


async def test_a_game_started_after_prepare_takes_over_the_warm_claim():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C", grace=0.05)
    await mgr.prepare("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)
    await mgr.start("gamesync:8", "gaming-1", "Other", None)
    await asyncio.sleep(0.15)
    assert client.deleted == []
    assert mgr._releases == {}
    await mgr.aclose()


async def test_prepare_without_a_gpu_manager_is_ready_at_once():
    sent, broadcast = collector()
    mgr = LaunchManager(None, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.prepare("gamesync:7", "gaming", "Elden Ring", None)
    assert sent[-1]["phase"] == "ready"
    assert mgr._releases == {}
