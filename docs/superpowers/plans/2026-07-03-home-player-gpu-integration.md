# home-player GPU Orchestration Integration Plan (Plan 2 of 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pressing Play on a game claims a GPU slice through the gpu-manager daemon, streams progress to the TV as a launch overlay, and auto-launches Moonlight when the VM is ready; per-game GPU profile overrides move server-side.

**Architecture:** The FastAPI backend is gpu-manager's only client: an httpx+SSE client caches the daemon's state doc; a launch-session manager maps claim/reconcile states to `launch_session` WebSocket messages on the existing `/ws` channel. The Leptos UI shows a full-screen overlay and dispatches the final Moonlight action to the shell, which loses all GPU-profile plumbing.

**Tech Stack:** Python 3.13/FastAPI/httpx/pydantic (backend, `uv`), Rust/Leptos/wasm-bindgen-test (web), Rust/Tauri 2 (shell).

**Spec:** `docs/superpowers/specs/2026-07-03-gpu-orchestration-design.md` (§5–§7). **Depends on Plan 1** (`2026-07-03-gpu-manager-daemon.md`) for the daemon contract, but every task here is testable against mocks — the real daemon is only needed for the manual gate.

## Global Constraints

- Daemon contract (Plan 1): `GET /v1/state` → `{seq, gpu:{layout_profile, slices}, vms:[{name, power, session, sunshine_reachable,...}], claims:[{vm, profile, tier, status, reason?, blocked_by_active?}], reconcile?:{phase, step}}`; `PUT /v1/claims/{vm}` `{profile, tier, preempt_active}`; `DELETE /v1/claims/{vm}`; `GET /v1/events` SSE `data: <state doc>`.
- Launch WS message (new, alongside the existing `{"type": "rows_updated"}` signal): `{"type": "launch_session", "item_id": str, "phase": str, "reason": str|null, "blocked_by": [str], "action": {"type": "moonlight", "value": "<vm_host>\t<sunshine_app>"}|null}`. Phases: `allocating | reconfiguring_gpu | waking_vm | starting_stream | pending_confirmation | ready | failed`.
- Profile resolution order: request override → stored per-game override → item's `gpu_profile_recommended` → `gpu_manager.default_profile` config (default `Q-8C`).
- Launch budget: 360 s to `ready`, then `failed` + claim DELETEd. Graceful degradation: no `gpu_manager` config or daemon unreachable → immediate `ready` with the Moonlight action (today's behavior).
- Valid profiles: `Q-8C`, `Q-12C`, `Q-24C`.
- Backend: `uv run pytest` from `backend/`, asyncio_mode auto, ruff line-length 100. Web: `cargo test --target wasm32-unknown-unknown` from `web/`. Shell: `cargo test` in `shell/core` and `shell/src-tauri`.
- Conventional commits, one topic per commit, high-level bodies (IPID conventions).

---

### Task 1: Backend config — `gpu_manager` key

**Files:**
- Modify: `backend/home_player/config.py` (AppConfig at line 78)
- Test: `backend/tests/test_config.py`

**Interfaces:**
- Produces: `GpuManagerConfig(BaseModel)` with `url: str`, `vm_map: dict[str, str] = {}` (gamesync `vm_hostname` → gpu-manager VM name; identity when missing), `default_profile: str = "Q-8C"`; `AppConfig.gpu_manager: GpuManagerConfig | None = None`.

- [ ] **Step 1: Write the failing test** — append to `backend/tests/test_config.py`:

```python
def test_gpu_manager_config_parses(tmp_path):
    p = tmp_path / "config.yaml"
    p.write_text(
        """
backend: {port: 9600}
gpu_manager:
  url: http://proxmox:8080
  vm_map: {gaming: gaming-1}
"""
    )
    cfg = load_config(p)
    assert cfg.gpu_manager is not None
    assert cfg.gpu_manager.url == "http://proxmox:8080"
    assert cfg.gpu_manager.vm_map == {"gaming": "gaming-1"}
    assert cfg.gpu_manager.default_profile == "Q-8C"


def test_gpu_manager_config_absent_is_none(tmp_path):
    p = tmp_path / "config.yaml"
    p.write_text("backend: {port: 9600}\n")
    assert load_config(p).gpu_manager is None
```

- [ ] **Step 2: Run test to verify it fails** — `cd backend && uv run pytest tests/test_config.py -v` — Expected: FAIL (`gpu_manager` attribute missing / validation error).

- [ ] **Step 3: Implement** — in `backend/home_player/config.py`, above `AppConfig`:

```python
class GpuManagerConfig(BaseModel):
    """Connection to the gpu-manager daemon on the Proxmox host."""

    url: str
    vm_map: dict[str, str] = {}
    default_profile: str = "Q-8C"
```

and add to `AppConfig`:

```python
    gpu_manager: GpuManagerConfig | None = None
```

- [ ] **Step 4: Run test to verify it passes** — `uv run pytest tests/test_config.py -v` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend && git commit -m "feat(backend): gpu-manager connection config

Optional top-level key wiring the backend to the workstation's GPU
daemon, with a hostname map and a default slice profile. Absent key
means orchestration is disabled and launches behave as before.

Co-authored-by: Claude"
```

---

### Task 2: Backend gpu-manager client (state cache + SSE watcher)

**Files:**
- Create: `backend/home_player/gpu_manager.py`
- Test: `backend/tests/test_gpu_manager.py`

**Interfaces:**
- Produces: `GpuManagerClient(url: str, client: httpx.AsyncClient | None = None)` with:
  - `state: dict | None` — latest daemon state doc.
  - `async get_state() -> dict`, `async put_claim(vm, profile, tier="game", preempt_active=False) -> dict`, `async delete_claim(vm) -> None`.
  - `subscribe() -> asyncio.Queue[dict]` / `unsubscribe(q)` — every state update is pushed to all queues.
  - `async watch_events() -> None` — long-running task: streams `/v1/events`, parses `data:` lines, updates `state`, fans out to subscribers; on connection error sleeps 5 s and reconnects; exits on `asyncio.CancelledError`.
  - `async aclose()`.
- Test convention: build the httpx client with `httpx.MockTransport` (transport-level; no live server), matching the project's no-respx style.

- [ ] **Step 1: Write the failing test** — `backend/tests/test_gpu_manager.py`:

```python
import asyncio
import json

import httpx
import pytest

from home_player.gpu_manager import GpuManagerClient

STATE = {
    "seq": 3,
    "gpu": {"layout_profile": "Q-8C", "slices": []},
    "vms": [],
    "claims": [{"vm": "gaming-1", "profile": "Q-8C", "tier": "game", "status": "satisfied"}],
}


def make_client(handler) -> GpuManagerClient:
    transport = httpx.MockTransport(handler)
    http = httpx.AsyncClient(transport=transport, base_url="http://gm")
    return GpuManagerClient("http://gm", client=http)


async def test_put_claim_sends_body_and_returns_doc():
    seen = {}

    def handler(request: httpx.Request) -> httpx.Response:
        seen["method"] = request.method
        seen["path"] = request.url.path
        seen["body"] = json.loads(request.content)
        return httpx.Response(200, json=STATE)

    client = make_client(handler)
    doc = await client.put_claim("gaming-1", "Q-12C", preempt_active=True)
    assert seen == {
        "method": "PUT",
        "path": "/v1/claims/gaming-1",
        "body": {"profile": "Q-12C", "tier": "game", "preempt_active": True},
    }
    assert doc["seq"] == 3
    await client.aclose()


async def test_watch_events_updates_state_and_notifies():
    body = f"id: 3\ndata: {json.dumps(STATE)}\n\n"

    def handler(request: httpx.Request) -> httpx.Response:
        return httpx.Response(200, content=body, headers={"content-type": "text/event-stream"})

    client = make_client(handler)
    q = client.subscribe()
    task = asyncio.create_task(client.watch_events())
    doc = await asyncio.wait_for(q.get(), timeout=2)
    assert doc["claims"][0]["vm"] == "gaming-1"
    assert client.state["seq"] == 3
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task
    client.unsubscribe(q)
    await client.aclose()
```

- [ ] **Step 2: Run test to verify it fails** — `uv run pytest tests/test_gpu_manager.py -v` — Expected: FAIL (module not found).

- [ ] **Step 3: Implement** — `backend/home_player/gpu_manager.py`:

```python
"""Client for the gpu-manager daemon: claims out, state documents in."""

from __future__ import annotations

import asyncio
import json
import logging

import httpx

logger = logging.getLogger(__name__)


class GpuManagerClient:
    def __init__(self, url: str, client: httpx.AsyncClient | None = None) -> None:
        self._client = client or httpx.AsyncClient(base_url=url, timeout=10)
        self.state: dict | None = None
        self._subscribers: set[asyncio.Queue] = set()

    async def get_state(self) -> dict:
        resp = await self._client.get("/v1/state")
        resp.raise_for_status()
        return resp.json()

    async def put_claim(
        self, vm: str, profile: str, tier: str = "game", preempt_active: bool = False
    ) -> dict:
        resp = await self._client.put(
            f"/v1/claims/{vm}",
            json={"profile": profile, "tier": tier, "preempt_active": preempt_active},
        )
        resp.raise_for_status()
        return resp.json()

    async def delete_claim(self, vm: str) -> None:
        resp = await self._client.delete(f"/v1/claims/{vm}")
        resp.raise_for_status()

    def subscribe(self) -> asyncio.Queue:
        q: asyncio.Queue = asyncio.Queue(maxsize=64)
        self._subscribers.add(q)
        return q

    def unsubscribe(self, q: asyncio.Queue) -> None:
        self._subscribers.discard(q)

    def _publish(self, doc: dict) -> None:
        self.state = doc
        for q in self._subscribers:
            try:
                q.put_nowait(doc)
            except asyncio.QueueFull:  # slow consumer resyncs from the next doc
                pass

    async def watch_events(self) -> None:
        while True:
            try:
                async with self._client.stream("GET", "/v1/events", timeout=None) as resp:
                    async for line in resp.aiter_lines():
                        if line.startswith("data: "):
                            self._publish(json.loads(line[len("data: ") :]))
            except asyncio.CancelledError:
                raise
            except Exception as exc:  # noqa: BLE001 - reconnect on any transport error
                logger.warning("gpu-manager event stream lost: %s; reconnecting", exc)
                await asyncio.sleep(5)

    async def aclose(self) -> None:
        await self._client.aclose()
```

- [ ] **Step 4: Run test to verify it passes** — `uv run pytest tests/test_gpu_manager.py -v` — Expected: PASS (2 tests).

- [ ] **Step 5: Commit**

```bash
git add backend && git commit -m "feat(backend): gpu-manager client with live state cache

Speaks the daemon's declarative contract: publish claims, mirror the
state document from the event stream, and fan updates out to launch
sessions. Reconnects quietly so a daemon restart is a non-event.

Co-authored-by: Claude"
```

---

### Task 3: Backend per-game GPU profile store + endpoints

**Files:**
- Create: `backend/home_player/gpu_profiles.py`
- Modify: `backend/home_player/main.py` (`create_app`, near the other endpoints ~line 152)
- Test: `backend/tests/test_gpu_profiles.py`

**Interfaces:**
- Produces: `GpuProfileStore(path: Path)` with `get(item_id) -> str | None`, `set(item_id, profile) -> None` (validates against `VALID_PROFILES = ("Q-8C", "Q-12C", "Q-24C")`, raises `ValueError` otherwise; atomic JSON write via temp file + rename — mirror of the shell's `FileProfileStore` it replaces). HTTP: `GET /games/{item_id}/gpu-profile` → `{"profile": str|null}`; `PUT /games/{item_id}/gpu-profile` body `{"profile": "Q-12C"}` → 204, 422 on invalid.
- `create_app` gains keyword arg `gpu_profile_store: GpuProfileStore | None = None`; default `GpuProfileStore(Path.home() / ".config" / "home-player" / "gpu-profiles.json")`. Exposed as `app.state.gpu_profiles`.

- [ ] **Step 1: Write the failing test** — `backend/tests/test_gpu_profiles.py`:

```python
from pathlib import Path

import httpx
import pytest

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
```

- [ ] **Step 2: Run test to verify it fails** — `uv run pytest tests/test_gpu_profiles.py -v` — Expected: FAIL (module not found).

- [ ] **Step 3: Implement** — `backend/home_player/gpu_profiles.py`:

```python
"""Server-side per-game GPU profile overrides (replaces the shell-local store)."""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path

VALID_PROFILES = ("Q-8C", "Q-12C", "Q-24C")


class GpuProfileStore:
    def __init__(self, path: Path) -> None:
        self._path = path

    def _read(self) -> dict[str, str]:
        try:
            return json.loads(self._path.read_text())
        except (OSError, ValueError):
            return {}

    def get(self, item_id: str) -> str | None:
        return self._read().get(item_id)

    def set(self, item_id: str, profile: str) -> None:
        if profile not in VALID_PROFILES:
            raise ValueError(f"invalid profile {profile!r}")
        data = self._read()
        data[item_id] = profile
        self._path.parent.mkdir(parents=True, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=self._path.parent)
        with os.fdopen(fd, "w") as f:
            json.dump(data, f)
        os.replace(tmp, self._path)
```

In `backend/home_player/main.py`: add the keyword arg and default in `create_app`, `app.state.gpu_profiles = _gpu_profiles`, and endpoints (pydantic body model keeps 422 semantics):

```python
class GpuProfileBody(BaseModel):
    profile: Literal["Q-8C", "Q-12C", "Q-24C"]


@app.get("/games/{item_id}/gpu-profile")
async def get_gpu_profile(item_id: str) -> dict:
    return {"profile": _gpu_profiles.get(item_id)}


@app.put("/games/{item_id}/gpu-profile", status_code=204)
async def put_gpu_profile(item_id: str, body: GpuProfileBody) -> None:
    _gpu_profiles.set(item_id, body.profile)
```

(`BaseModel`/`Literal` imports at top; follow existing import grouping.)

- [ ] **Step 4: Run test to verify it passes** — `uv run pytest tests/test_gpu_profiles.py -v` — Expected: PASS. Also run `uv run pytest` — full suite still green.

- [ ] **Step 5: Commit**

```bash
git add backend && git commit -m "feat(backend): server-side per-game GPU profile overrides

Profile choices now live with the backend so every client shares them,
replacing the shell-local store; validated read/write endpoints for
the details-view picker.

Co-authored-by: Claude"
```

---

### Task 4: Backend launch-session manager

**Files:**
- Create: `backend/home_player/launch.py`
- Test: `backend/tests/test_launch.py`

**Interfaces:**
- Consumes: `GpuManagerClient` (Task 2), broadcast callable (same shape as `ConnectionManager.broadcast`).
- Produces: `LaunchManager(client: GpuManagerClient | None, broadcast, vm_map: dict[str, str], default_profile: str, timeout: float = 360.0)` with:
  - `async start(item_id: str, vm_host: str, sunshine_app: str, profile: str | None) -> None` — creates/replaces the session for `item_id`, spawns its task. `profile=None` uses `default_profile`. `client=None` (degraded mode) or PUT failure → immediately broadcast `ready` with the action.
  - `async confirm(item_id) -> bool` — re-PUT with `preempt_active=True` (False when no session).
  - `async cancel(item_id) -> bool` — DELETE claim, broadcast `failed` with reason `"cancelled"`, end session.
  - `status(item_id) -> dict | None` — last broadcast payload (for WS-reconnect rebuild).
  - `derive_phase(doc: dict, vm: str) -> tuple[str, str | None, list[str]]` — module-level pure function mapping a state doc to `(phase, reason, blocked_by)`: claim `satisfied` → `ready`; `failed` → `failed`; `pending` + `blocked_by_active` → `pending_confirmation`; `pending` otherwise → `allocating`; else daemon `reconcile.phase` via `{"displacing": "allocating", "reconfiguring_gpu": "reconfiguring_gpu", "waking_vm": "waking_vm", "starting_stream": "starting_stream"}` (default `allocating`).
- Every broadcast payload follows the Global Constraints `launch_session` shape; `action` only on `ready`. On timeout: `delete_claim`, broadcast `failed` / `"launch timed out"`.

- [ ] **Step 1: Write the failing test** — `backend/tests/test_launch.py`:

```python
import asyncio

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
DOC_RECONF = {
    "claims": [{"vm": "gaming-1", "profile": "Q-12C", "tier": "game", "status": "reconciling"}],
    "reconcile": {"phase": "reconfiguring_gpu", "step": "destroy_mdevs"},
}
DOC_READY = {
    "claims": [{"vm": "gaming-1", "profile": "Q-12C", "tier": "game", "status": "satisfied"}]
}


def test_derive_phase_mapping():
    assert derive_phase(DOC_PENDING, "gaming-1") == (
        "pending_confirmation",
        "blocked by active session on gaming-2",
        ["gaming-2"],
    )
    assert derive_phase(DOC_RECONF, "gaming-1") == ("reconfiguring_gpu", None, [])
    assert derive_phase(DOC_READY, "gaming-1") == ("ready", None, [])
    assert derive_phase({"claims": []}, "gaming-1") == ("allocating", None, [])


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
    await asyncio.sleep(0.01)
    assert sent[-1]["phase"] == "reconfiguring_gpu"

    client.push(DOC_READY)
    await asyncio.sleep(0.01)
    assert sent[-1]["phase"] == "ready"
    assert sent[-1]["action"] == {"type": "moonlight", "value": "gaming\tCyberpunk 2077"}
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
    await asyncio.sleep(0.2)
    assert sent[-1]["phase"] == "failed"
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
```

- [ ] **Step 2: Run test to verify it fails** — `uv run pytest tests/test_launch.py -v` — Expected: FAIL (module not found).

- [ ] **Step 3: Implement** — `backend/home_player/launch.py`:

```python
"""Launch sessions: claim a GPU slice, narrate progress, hand over Moonlight."""

from __future__ import annotations

import asyncio
import contextlib
import logging
from dataclasses import dataclass, field

from home_player.gpu_manager import GpuManagerClient

logger = logging.getLogger(__name__)

_PHASE_MAP = {
    "displacing": "allocating",
    "reconfiguring_gpu": "reconfiguring_gpu",
    "waking_vm": "waking_vm",
    "starting_stream": "starting_stream",
}


def derive_phase(doc: dict, vm: str) -> tuple[str, str | None, list[str]]:
    claim = next((c for c in doc.get("claims", []) if c["vm"] == vm), None)
    if claim is not None:
        status = claim["status"]
        if status == "satisfied":
            return "ready", None, []
        if status == "failed":
            return "failed", claim.get("reason"), []
        if status == "pending":
            blocked = claim.get("blocked_by_active") or []
            if blocked:
                return "pending_confirmation", claim.get("reason"), blocked
            return "allocating", claim.get("reason"), []
    reconcile = doc.get("reconcile") or {}
    return _PHASE_MAP.get(reconcile.get("phase", ""), "allocating"), None, []


@dataclass
class _Session:
    item_id: str
    vm: str
    vm_host: str
    sunshine_app: str
    profile: str
    last: dict | None = None
    task: asyncio.Task | None = field(default=None, repr=False)


class LaunchManager:
    def __init__(
        self,
        client: GpuManagerClient | None,
        broadcast,
        vm_map: dict[str, str],
        default_profile: str,
        timeout: float = 360.0,
    ) -> None:
        self._client = client
        self._broadcast = broadcast
        self._vm_map = vm_map
        self._default_profile = default_profile
        self._timeout = timeout
        self._sessions: dict[str, _Session] = {}

    def status(self, item_id: str) -> dict | None:
        s = self._sessions.get(item_id)
        return s.last if s else None

    def _action(self, s: _Session) -> dict:
        return {"type": "moonlight", "value": f"{s.vm_host}\t{s.sunshine_app}"}

    async def _emit(self, s: _Session, phase: str, reason: str | None, blocked: list[str]) -> None:
        payload = {
            "type": "launch_session",
            "item_id": s.item_id,
            "phase": phase,
            "reason": reason,
            "blocked_by": blocked,
            "action": self._action(s) if phase == "ready" else None,
        }
        s.last = payload
        await self._broadcast(payload)

    async def start(
        self, item_id: str, vm_host: str, sunshine_app: str, profile: str | None
    ) -> None:
        old = self._sessions.get(item_id)
        if old and old.task:
            old.task.cancel()
        s = _Session(
            item_id=item_id,
            vm=self._vm_map.get(vm_host, vm_host),
            vm_host=vm_host,
            sunshine_app=sunshine_app,
            profile=profile or self._default_profile,
        )
        self._sessions[item_id] = s
        if self._client is None:
            await self._emit(s, "ready", None, [])
            return
        s.task = asyncio.create_task(self._run(s))

    async def confirm(self, item_id: str) -> bool:
        s = self._sessions.get(item_id)
        if not s or self._client is None:
            return False
        await self._client.put_claim(s.vm, s.profile, preempt_active=True)
        return True

    async def cancel(self, item_id: str) -> bool:
        s = self._sessions.get(item_id)
        if not s:
            return False
        if s.task:
            s.task.cancel()
        if self._client is not None:
            with contextlib.suppress(Exception):
                await self._client.delete_claim(s.vm)
        await self._emit(s, "failed", "cancelled", [])
        return True

    async def _run(self, s: _Session) -> None:
        assert self._client is not None
        q = self._client.subscribe()
        try:
            try:
                doc = await self._client.put_claim(s.vm, s.profile)
            except Exception as exc:  # noqa: BLE001 - degrade, don't block the launch
                logger.warning("gpu-manager unreachable (%s); launching directly", exc)
                await self._emit(s, "ready", None, [])
                return
            deadline = asyncio.get_running_loop().time() + self._timeout
            last = (None, None, None)
            while True:
                phase, reason, blocked = derive_phase(doc, s.vm)
                if (phase, reason, blocked) != last:
                    await self._emit(s, phase, reason, blocked)
                    last = (phase, reason, blocked)
                if phase in ("ready", "failed"):
                    return
                remaining = deadline - asyncio.get_running_loop().time()
                if remaining <= 0:
                    with contextlib.suppress(Exception):
                        await self._client.delete_claim(s.vm)
                    await self._emit(s, "failed", "launch timed out", [])
                    return
                try:
                    doc = await asyncio.wait_for(q.get(), timeout=remaining)
                except asyncio.TimeoutError:
                    doc = {"claims": []} if s.last is None else doc
        finally:
            self._client.unsubscribe(q)
```

Wait-timeout note: on `asyncio.wait_for` timeout the loop falls through to the deadline check on the next iteration (the `doc` reassignment keeps the last doc; the deadline check fires because `remaining <= 0`). Keep exactly this structure — the timeout test pins it.

- [ ] **Step 4: Run test to verify it passes** — `uv run pytest tests/test_launch.py -v` — Expected: PASS (5 tests).

- [ ] **Step 5: Commit**

```bash
git add backend && git commit -m "feat(backend): launch sessions map GPU claims to client progress

Translates the daemon's claim lifecycle into launch phases the TV can
narrate, including the confirm-preempt handshake, cancellation, a
hard launch budget, and instant fallback when no daemon is configured.

Co-authored-by: Claude"
```

---

### Task 5: Backend launch endpoints + app wiring

**Files:**
- Modify: `backend/home_player/main.py` (`create_app` signature ~line 72, `lifespan` ~line 103, endpoints, `build_app` ~line 314)
- Test: `backend/tests/test_launch_endpoints.py`

**Interfaces:**
- `create_app` gains `gpu_client: GpuManagerClient | None = None` and `launch_manager: LaunchManager | None = None` kwargs. Default `launch_manager` when not injected: `LaunchManager(gpu_client, _ws_manager.broadcast, vm_map, default_profile)` where `vm_map`/`default_profile` come from `_config.gpu_manager` (empty/`"Q-8C"` when absent). `build_app` constructs `GpuManagerClient(config.gpu_manager.url)` when configured; `lifespan` spawns `asyncio.create_task(gpu_client.watch_events())` alongside the poll tasks and cancels it on shutdown (and `aclose()`s the client).
- Endpoints:
  - `POST /games/{item_id}/launch` body `{"profile": str | null}` (optional) → 202 `{"status": "started"}`. Resolves the item from the cache (same accessor `GET /rows` uses, main.py:162): item must exist in the `games` row and have a MOONLIGHT candidate in `item.actions` (value `"{vm_host}\t{sunshine_app}"`) → else 404/409. Profile resolution: body → `app.state.gpu_profiles.get(item_id)` → `item.metadata["gpu_profile"]` → None (manager applies `default_profile`).
  - `POST /games/{item_id}/launch/confirm-preempt` → 204, 404 if no session.
  - `POST /games/{item_id}/launch/cancel` → 204, 404 if no session.
  - `GET /games/{item_id}/launch` → last `launch_session` payload, 404 if none.

- [ ] **Step 1: Write the failing test** — `backend/tests/test_launch_endpoints.py`:

```python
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
        [Row(id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50, items=[item])],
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


async def test_confirm_and_cancel_without_session_404(client):
    assert (await client.post("/games/gamesync:7/launch/confirm-preempt")).status_code == 404
    assert (await client.post("/games/gamesync:7/launch/cancel")).status_code == 404
```

Note: `RowCache` import path — confirm at `backend/home_player/` (the module that defines it; `main.py` imports it already). Adjust the import to match.

- [ ] **Step 2: Run test to verify it fails** — `uv run pytest tests/test_launch_endpoints.py -v` — Expected: FAIL (`create_app` has no `launch_manager` kwarg).

- [ ] **Step 3: Implement in `main.py`** — inside `create_app`, after the profile endpoints. Item resolution helper and endpoints:

```python
def _find_game(item_id: str):
    for row in _cache.snapshot():  # match the accessor used by GET /rows (main.py:162)
        if row.id != "games":
            continue
        for item in row.items:
            if item.id == item_id:
                return item
    return None


class LaunchBody(BaseModel):
    profile: Literal["Q-8C", "Q-12C", "Q-24C"] | None = None


@app.post("/games/{item_id}/launch", status_code=202)
async def launch_game(item_id: str, body: LaunchBody | None = None) -> dict:
    item = _find_game(item_id)
    if item is None:
        raise HTTPException(status_code=404, detail="unknown game")
    moonlight = next(
        (a for a in item.actions if a.type == ActionType.MOONLIGHT and "\t" in a.value), None
    )
    if moonlight is None:
        raise HTTPException(status_code=409, detail="game is not launchable")
    vm_host, sunshine_app = moonlight.value.split("\t", 1)
    profile = (body.profile if body else None) or _gpu_profiles.get(item_id) or (
        item.metadata.get("gpu_profile") if isinstance(item.metadata, dict) else None
    )
    await _launch_manager.start(item_id, vm_host, sunshine_app, profile)
    return {"status": "started"}


@app.post("/games/{item_id}/launch/confirm-preempt", status_code=204)
async def launch_confirm(item_id: str) -> None:
    if not await _launch_manager.confirm(item_id):
        raise HTTPException(status_code=404, detail="no launch session")


@app.post("/games/{item_id}/launch/cancel", status_code=204)
async def launch_cancel(item_id: str) -> None:
    if not await _launch_manager.cancel(item_id):
        raise HTTPException(status_code=404, detail="no launch session")


@app.get("/games/{item_id}/launch")
async def launch_status(item_id: str) -> dict:
    payload = _launch_manager.status(item_id)
    if payload is None:
        raise HTTPException(status_code=404, detail="no launch session")
    return payload
```

Wiring (all in `create_app` / `lifespan` / `build_app`):

```python
# create_app signature additions
    gpu_client: GpuManagerClient | None = None,
    launch_manager: LaunchManager | None = None,

# after _config is set
    gm_cfg = _config.gpu_manager
    _launch_manager = launch_manager or LaunchManager(
        gpu_client,
        _ws_manager.broadcast,
        vm_map=gm_cfg.vm_map if gm_cfg else {},
        default_profile=gm_cfg.default_profile if gm_cfg else "Q-8C",
    )
    app.state.launch_manager = _launch_manager

# lifespan: alongside poll task startup
    if gpu_client is not None:
        _poll_tasks.append(asyncio.create_task(gpu_client.watch_events()))
# lifespan shutdown additionally:
    if gpu_client is not None:
        await gpu_client.aclose()

# build_app: before create_app(...)
    gpu_client = None
    if config.gpu_manager is not None:
        gpu_client = GpuManagerClient(config.gpu_manager.url)
    return create_app(..., gpu_client=gpu_client)
```

If `_cache.snapshot()` is not the accessor's real name, use whatever `GET /rows` calls at main.py:162 — do not invent a second accessor.

- [ ] **Step 4: Run test to verify it passes** — `uv run pytest tests/test_launch_endpoints.py -v && uv run pytest` — Expected: new tests PASS, full suite green.

- [ ] **Step 5: Commit**

```bash
git add backend && git commit -m "feat(backend): game launch endpoints wired to GPU claims

Play on a game now flows through the backend: resolve the game's VM
and stream target, claim the slice, and narrate progress over the
existing WebSocket. Includes preempt confirmation, cancel and a
status endpoint for reconnecting clients.

Co-authored-by: Claude"
```

---

### Task 6: Web — launch model, live parsing, API calls

**Files:**
- Modify: `web/src/model.rs`, `web/src/live.rs`, `web/src/api.rs`
- Test: `web/tests/model_test.rs`, `web/tests/live_test.rs`

**Interfaces:**
- Produces in `model.rs`:

```rust
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct LaunchSession {
    #[serde(rename = "type")]
    pub msg_type: String, // "launch_session"
    pub item_id: String,
    pub phase: String,
    pub reason: Option<String>,
    #[serde(default)]
    pub blocked_by: Vec<String>,
    pub action: Option<Action>,
}
```

- Produces in `live.rs`: `pub fn parse_launch_session(text: &str) -> Option<LaunchSession>` (None unless `msg_type == "launch_session"`); `spawn_live_updates` gains an `on_launch: impl Fn(LaunchSession) + 'static` parameter invoked for those messages (refetch behavior unchanged; update `lib.rs` call site in Task 7).
- Produces in `api.rs`: `pub async fn launch_game(base: &str, item_id: &str, profile: Option<&str>) -> Result<(), String>` (POST `{base}/games/{item_id}/launch`, JSON body `{"profile": ...}`), `pub async fn launch_confirm(base, item_id)`, `pub async fn launch_cancel(base, item_id)`, `pub async fn get_gpu_profile(base, item_id) -> Result<Option<String>, String>`, `pub async fn put_gpu_profile(base, item_id, profile) -> Result<(), String>`.

- [ ] **Step 1: Write the failing tests** — append to `web/tests/model_test.rs`:

```rust
#[wasm_bindgen_test]
fn launch_session_parses() {
    let json = r#"{"type":"launch_session","item_id":"gamesync:7","phase":"pending_confirmation",
        "reason":"blocked by active session on gaming-2","blocked_by":["gaming-2"],"action":null}"#;
    let msg: home_player_web::model::LaunchSession = serde_json::from_str(json).unwrap();
    assert_eq!(msg.phase, "pending_confirmation");
    assert_eq!(msg.blocked_by, vec!["gaming-2"]);
    assert!(msg.action.is_none());
}

#[wasm_bindgen_test]
fn launch_session_ready_carries_action() {
    let json = r#"{"type":"launch_session","item_id":"gamesync:7","phase":"ready",
        "reason":null,"blocked_by":[],"action":{"type":"moonlight","value":"gaming\tElden Ring"}}"#;
    let msg: home_player_web::model::LaunchSession = serde_json::from_str(json).unwrap();
    assert_eq!(msg.phase, "ready");
    assert_eq!(msg.action.unwrap().value, "gaming\tElden Ring");
}
```

Append to `web/tests/live_test.rs`:

```rust
#[wasm_bindgen_test]
fn parse_launch_session_filters_other_messages() {
    use home_player_web::live::parse_launch_session;
    assert!(parse_launch_session(r#"{"type":"rows_updated"}"#).is_none());
    let msg = parse_launch_session(
        r#"{"type":"launch_session","item_id":"g","phase":"allocating","reason":null,"blocked_by":[],"action":null}"#,
    )
    .unwrap();
    assert_eq!(msg.phase, "allocating");
}
```

- [ ] **Step 2: Run tests to verify they fail** — `cd web && cargo test --target wasm32-unknown-unknown` — Expected: compile FAIL (`LaunchSession` unknown).

- [ ] **Step 3: Implement** — add the `LaunchSession` struct to `model.rs` (next to `RowsUpdated`, line 86). In `live.rs`:

```rust
pub fn parse_launch_session(text: &str) -> Option<LaunchSession> {
    let msg: LaunchSession = serde_json::from_str(text).ok()?;
    (msg.msg_type == "launch_session").then_some(msg)
}
```

and in `spawn_live_updates`'s message loop, before the refetch check:

```rust
if let Some(launch) = parse_launch_session(&text) {
    on_launch(launch);
    continue;
}
```

In `api.rs`, follow the existing `gloo_net::http::Request` style, e.g.:

```rust
pub async fn launch_game(base: &str, item_id: &str, profile: Option<&str>) -> Result<(), String> {
    let body = match profile {
        Some(p) => format!(r#"{{"profile":"{p}"}}"#),
        None => "{}".to_string(),
    };
    Request::post(&format!("{base}/games/{item_id}/launch"))
        .header("Content-Type", "application/json")
        .body(body)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
```

(`launch_confirm`/`launch_cancel` are bodyless POSTs to `/launch/confirm-preempt` and `/launch/cancel`; `get_gpu_profile` GETs and deserializes `{"profile": Option<String>}`; `put_gpu_profile` PUTs `{"profile": "..."}`.)

- [ ] **Step 4: Run tests to verify they pass** — `cargo test --target wasm32-unknown-unknown` — Expected: PASS (all web tests; the changed `spawn_live_updates` signature must compile at its `lib.rs` call site — pass a no-op closure `|_| {}` there for now).

- [ ] **Step 5: Commit**

```bash
git add web && git commit -m "feat(web): launch-session messages and launch API calls

The UI can now receive launch progress over the live channel and drive
the backend's launch, confirmation, cancel and profile endpoints.

Co-authored-by: Claude"
```

---

### Task 7: Web — launch overlay + Play-on-game flow

**Files:**
- Create: `web/src/components/launch_overlay.rs`
- Modify: `web/src/components/mod.rs`, `web/src/lib.rs` (App, `activate` closure line ~74), `web/styles/app.scss`
- Test: `web/tests/launch_overlay_test.rs`

**Interfaces:**
- Produces `#[component] pub fn LaunchOverlay(session: RwSignal<Option<LaunchSession>>, on_confirm: Callback<()>, on_cancel: Callback<()>) -> impl IntoView`:
  - `None` → renders nothing.
  - Progress phases → full-screen `.launch-overlay` with `.launch-step` label: `allocating`→"Allocating GPU…", `reconfiguring_gpu`→"Reconfiguring GPU — this takes a few minutes", `waking_vm`→"Waking VM…", `starting_stream`→"Starting stream…".
  - `pending_confirmation` → the reason plus buttons `.launch-confirm` ("Suspend it") and `.launch-cancel` ("Cancel"); doing nothing = waiting in queue.
  - `failed` → reason text + `.launch-cancel` ("Close", clears the signal via `on_cancel`).
- App wiring in `lib.rs`:
  - New signal `launch: RwSignal<Option<LaunchSession>>`.
  - `spawn_live_updates(base, caps, on_rows, on_launch)` where `on_launch` sets the signal; when `phase == "ready"` with an action: call `bridge::launch(&action)` (spawn_local) and clear the signal.
  - `activate(item)`: when `item.item_type == ItemType::Game && item.action.action_type == ActionType::Moonlight` → `api::launch_game(...)` + set `launch` to an immediate synthetic `allocating` state (instant feedback) instead of dispatching directly. All other items unchanged.
  - Overlay callbacks: confirm → `api::launch_confirm`; cancel → `api::launch_cancel` + clear signal.
- Styles: flat rules appended to `app.scss` following existing conventions (`.launch-overlay` fixed full-screen, dark scrim, centered column; `.launch-step` large `--text`; buttons reuse the overlay button look).

- [ ] **Step 1: Write the failing test** — `web/tests/launch_overlay_test.rs` (follow `overlay_test.rs` render-and-inspect pattern):

```rust
use home_player_web::model::{Action, ActionType, LaunchSession};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn session(phase: &str) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:7".into(),
        phase: phase.into(),
        reason: Some("blocked by active session on gaming-2".into()),
        blocked_by: vec!["gaming-2".into()],
        action: (phase == "ready").then(|| Action {
            action_type: ActionType::Moonlight,
            value: "gaming\tElden Ring".into(),
        }),
    }
}

#[wasm_bindgen_test]
fn overlay_hidden_when_no_session() {
    let doc = mount_overlay(None);
    assert!(doc.query_selector(".launch-overlay").unwrap().is_none());
}

#[wasm_bindgen_test]
fn overlay_shows_reconfigure_step() {
    let doc = mount_overlay(Some(session("reconfiguring_gpu")));
    let step = doc.query_selector(".launch-step").unwrap().unwrap();
    assert!(step.text_content().unwrap().contains("Reconfiguring GPU"));
}

#[wasm_bindgen_test]
fn overlay_pending_shows_confirm_and_cancel() {
    let doc = mount_overlay(Some(session("pending_confirmation")));
    assert!(doc.query_selector(".launch-confirm").unwrap().is_some());
    assert!(doc.query_selector(".launch-cancel").unwrap().is_some());
    let text = doc.query_selector(".launch-overlay").unwrap().unwrap().text_content().unwrap();
    assert!(text.contains("gaming-2"));
}
```

with a `mount_overlay(Option<LaunchSession>) -> web_sys::Document` helper that mounts `LaunchOverlay` with an `RwSignal` and no-op callbacks, mirroring how `overlay_test.rs` mounts `DetailOverlay`.

- [ ] **Step 2: Run test to verify it fails** — `cargo test --target wasm32-unknown-unknown` — Expected: compile FAIL (`LaunchOverlay` unknown).

- [ ] **Step 3: Implement** — `web/src/components/launch_overlay.rs`:

```rust
use leptos::prelude::*;

use crate::model::LaunchSession;

fn step_label(phase: &str) -> &'static str {
    match phase {
        "allocating" => "Allocating GPU…",
        "reconfiguring_gpu" => "Reconfiguring GPU — this takes a few minutes",
        "waking_vm" => "Waking VM…",
        "starting_stream" => "Starting stream…",
        _ => "",
    }
}

#[component]
pub fn LaunchOverlay(
    session: RwSignal<Option<LaunchSession>>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    move || {
        session.get().map(|s| {
            let phase = s.phase.clone();
            let reason = s.reason.clone().unwrap_or_default();
            view! {
                <div class="launch-overlay">
                    {match phase.as_str() {
                        "pending_confirmation" => view! {
                            <p class="launch-step">{reason.clone()}</p>
                            <button class="launch-confirm" on:click=move |_| on_confirm.run(())>
                                "Suspend it"
                            </button>
                            <button class="launch-cancel" on:click=move |_| on_cancel.run(())>
                                "Cancel"
                            </button>
                        }.into_any(),
                        "failed" => view! {
                            <p class="launch-step">{format!("Launch failed: {reason}")}</p>
                            <button class="launch-cancel" on:click=move |_| on_cancel.run(())>
                                "Close"
                            </button>
                        }.into_any(),
                        p => view! {
                            <p class="launch-step">{step_label(p)}</p>
                            <div class="launch-spinner"></div>
                        }.into_any(),
                    }}
                </div>
            }
        })
    }
}
```

(Adapt view/Callback idioms to the exact Leptos version used by the existing components — copy the patterns from `components/overlay.rs`.) Register in `components/mod.rs`; wire signals, `activate` branch, ready-dispatch, and callbacks in `lib.rs` as described in Interfaces; append styles to `app.scss`.

- [ ] **Step 4: Run tests to verify they pass** — `cargo test --target wasm32-unknown-unknown` — Expected: PASS (new + existing).

- [ ] **Step 5: Commit**

```bash
git add web && git commit -m "feat(web): launch overlay drives claim-backed game starts

Play on a game now shows honest progress (allocation, reconfigure,
wake, stream) instead of dispatching blind, asks before suspending
someone's live session, and auto-starts Moonlight when the VM is ready.

Co-authored-by: Claude"
```

---

### Task 8: Web — GPU profile picker in details view

**Files:**
- Modify: `web/src/components/overlay.rs` (DetailOverlay), `web/src/bridge.rs`, `web/styles/app.scss`
- Test: `web/tests/overlay_test.rs`

**Interfaces:**
- For `ItemType::Game` items, DetailOverlay renders a `.gpu-profile-picker` row with buttons `Q-8C | Q-12C | Q-24C`; the recommended one (item `metadata.gpu_profile`) gets class `.recommended`, the currently stored override (fetched via `api::get_gpu_profile` on open) gets `.selected`; clicking a button calls `api::put_gpu_profile`. Non-game items render no picker.
- `bridge.rs`: remove `pick_gpu_profile` and its stub entry (the JS bridge keeps only `capabilities`/`launch`); gamepad Y ("Info"/details) already opens the overlay via existing input handling — no new input wiring.

- [ ] **Step 1: Write the failing test** — append to `web/tests/overlay_test.rs`:

```rust
#[wasm_bindgen_test]
fn game_details_show_profile_picker_with_recommendation() {
    let item = game_item_with_metadata(serde_json::json!({"gpu_profile": "Q-12C"}));
    let doc = mount_detail_overlay(item);
    let buttons = doc.query_selector_all(".gpu-profile-picker button").unwrap();
    assert_eq!(buttons.length(), 3);
    let rec = doc.query_selector(".gpu-profile-picker .recommended").unwrap().unwrap();
    assert_eq!(rec.text_content().unwrap(), "Q-12C");
}

#[wasm_bindgen_test]
fn non_game_details_have_no_picker() {
    let doc = mount_detail_overlay(movie_item());
    assert!(doc.query_selector(".gpu-profile-picker").unwrap().is_none());
}
```

(reuse/extend the file's existing item-builder helpers).

- [ ] **Step 2: Run test to verify it fails** — `cargo test --target wasm32-unknown-unknown` — Expected: FAIL (no picker rendered).

- [ ] **Step 3: Implement** — in DetailOverlay, when `item.item_type == ItemType::Game`: render the three-button row; recommended = `item.metadata.get("gpu_profile").and_then(|v| v.as_str())`; on mount `spawn_local(api::get_gpu_profile(...))` into a `selected: RwSignal<Option<String>>`; click handler sets signal + `spawn_local(api::put_gpu_profile(...))`. Remove `pick_gpu_profile` from `bridge.rs` (fn + stub) and delete its test in `web/tests/bridge_test.rs`. Style `.gpu-profile-picker` flat in `app.scss`.

- [ ] **Step 4: Run tests to verify they pass** — `cargo test --target wasm32-unknown-unknown` — Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add web && git commit -m "feat(web): per-game GPU profile picker in details view

Slice choice is now made on the TV and stored by the backend for all
clients; the recommended profile stays highlighted. Drops the old
shell dialog hook.

Co-authored-by: Claude"
```

---

### Task 9: Shell — remove GPU profile plumbing

**Files:**
- Modify: `shell/core/src/bridge/dispatch.rs`, `shell/core/src/bridge/mod.rs`
- Delete: `shell/core/src/bridge/profiles.rs`, `shell/src-tauri/src/bridge/gpu_picker.rs`
- Modify: `shell/src-tauri/src/bridge/desktop.rs`, `shell/src-tauri/src/bridge/mod.rs`, `shell/src-tauri/src/commands.rs`, `shell/src-tauri/src/bridge/os_launcher.rs`, `shell/src-tauri/src/lib.rs`, the bridge init script (`bridge/inject.rs`)
- Test: existing inline `#[cfg(test)]` modules in each file

**Interfaces (after):**
- `core::bridge::dispatch(launcher: &dyn OsLauncher, action: &Action) -> Result<(), BridgeError>` — the `ProfileStore` parameter is gone; the moonlight arm becomes:

```rust
"moonlight" => {
    let (vm_host, sunshine_app) = action.value.split_once('\t')
        .ok_or_else(|| BridgeError::Failed("moonlight value must be '<vm_host>\\t<sunshine_app>'".into()))?;
    launcher.moonlight(vm_host, sunshine_app)
}
```

- `OsLauncher::moonlight(&self, vm_host: &str, sunshine_app: &str)` — no profile param; `build_moonlight_args(vm_host, sunshine_app) -> Vec<String>` returns exactly `["stream", vm_host, sunshine_app]`.
- `Bridge` trait loses `pick_gpu_profile`; `ProfileStore` trait, `FileProfileStore`, `GpuPicker`, `DialogGpuPicker`, `pick_and_persist`, and the `bridge_pick_gpu_profile` Tauri command are deleted; `DesktopBridge` keeps only the launcher; the injected JS bridge object drops `pickGpuProfile`.

- [ ] **Step 1: Update tests first** — in `shell/core/src/bridge/dispatch.rs` tests: drop the fake `ProfileStore` and the profile-passing assertions; assert `launcher.moonlight` receives `(vm_host, sunshine_app)` only. Delete `profiles.rs` (and its tests). In `shell/src-tauri`: update `os_launcher.rs` tests for the two-arg `build_moonlight_args` (no `--gpu-profile` case remains), delete `gpu_picker.rs` and `pick_and_persist` tests.

- [ ] **Step 2: Run tests to verify they fail** — `cd shell/core && cargo test; cd ../src-tauri && cargo test` — Expected: compile FAIL (signatures still old).

- [ ] **Step 3: Implement the removals** as listed in Interfaces. Compiler-error-driven: chase every caller (`desktop.rs` `launch`, `commands.rs`, `lib.rs` command registration + `select_bridge`, `inject.rs` script string, the `mod.rs` re-exports).

- [ ] **Step 4: Run tests to verify they pass** — `cargo test` in both crates — Expected: PASS; total test count drops by the deleted store/picker tests only.

- [ ] **Step 5: Commit**

```bash
git add shell && git commit -m "refactor(shell): drop GPU profile persistence and picker

The slice profile now travels in the backend's claim, not the
Moonlight command line, so the shell sheds its per-game profile store,
dialog picker and bridge hook. Moonlight launch is a pure handoff.

Co-authored-by: Claude"
```

---

### Task 10: Manual gates

**Files:**
- Modify: `shell/MANUAL-GATES.md` (append rows to the "Remaining gates" table)

- [ ] **Step 1: Append gates** (match the existing `| Gate | What's left | Needs |` table):

```markdown
| GPU claim launch | Play on an installed game shows the overlay, claims via gpu-manager, auto-starts Moonlight at ready | gpu-manager daemon live on the Proxmox host (Plan 1 Task 12), `gpu_manager:` key in config.yaml |
| Preempt confirmation | Launch while another VM has an active session → "Suspend it / Cancel" dialog; confirm suspends and proceeds | two gaming VMs + an active Sunshine session |
| Degraded launch | Stop the daemon → Play still launches Moonlight directly (no overlay stall) | daemon stopped or `gpu_manager:` removed |
| Profile override end-to-end | Set Q-12C in details view → daemon reconfigures to 2×Q-12C on next launch | real reconfigure on hardware |
```

- [ ] **Step 2: Commit**

```bash
git add shell/MANUAL-GATES.md && git commit -m "docs(shell): manual gates for GPU-orchestrated launches

Co-authored-by: Claude"
```

---

## Verification checklist (plan self-review — done)

- Spec §5.1 (client, config, degradation) → Tasks 1, 2, 5. §5.2 (launch sessions, phases, confirm/cancel/status, budget) → Tasks 4, 5. §5.3 (server-side profile store) → Task 3. §6 (overlay, picker, shell cleanup) → Tasks 7, 8, 9. §7 error table → Tasks 2 (reconnect), 4 (fallback/timeout), 5 (status for reconnect), 7 (failed UI). §8 manual gates → Task 10.
- Wire-format consistency: `launch_session` payload identical in Task 4 (producer), Task 5 (status), Task 6 (parser), Task 7 (consumer); claim body identical to Plan 1 Task 9.
- Two flagged verify-points for implementers: the `RowCache` accessor name (Task 5) and Leptos view idioms (Task 7) must be copied from the real code, not from this plan.
