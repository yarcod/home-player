import asyncio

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


async def test_cancel_after_ready_is_noop():
    sent, broadcast = collector()
    client = FakeClient()
    mgr = LaunchManager(client, broadcast, vm_map={}, default_profile="Q-8C")
    await mgr.start("gamesync:7", "gaming-1", "Elden Ring", None)
    await asyncio.sleep(0)  # let the session task make its first put_claim call
    client.push(DOC_READY)
    await poll_until(lambda: sent and sent[-1]["phase"] == "ready")
    sent_before = len(sent)

    assert not await mgr.cancel("gamesync:7")

    assert client.deleted == []
    assert len(sent) == sent_before
    assert sent[-1]["phase"] == "ready"
    assert mgr.status("gamesync:7")["phase"] == "ready"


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
