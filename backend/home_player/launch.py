"""Launch sessions: claim a GPU slice, narrate progress, hand over Moonlight."""

from __future__ import annotations

import asyncio
import contextlib
import logging
import time
from collections.abc import Awaitable, Callable
from dataclasses import dataclass, field

import httpx

from home_player.gpu_manager import GpuManagerClient

logger = logging.getLogger(__name__)

# How long the claim outlives the player's last visit to a game page, so
# picking another game doesn't mean waiting for the PC to spin up again.
CLAIM_GRACE_S = 600.0

_PHASE_MAP = {
    "displacing": "allocating",
    "reconfiguring_gpu": "reconfiguring_gpu",
    "waking_vm": "waking_vm",
    "starting_stream": "starting_stream",
}


def derive_phase(doc: dict, vm: str) -> tuple[str, str | None, list[str]]:
    claim = next((c for c in (doc.get("claims") or []) if c["vm"] == vm), None)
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
    # Set when this box still has to pair with Sunshine before it can stream.
    pin: str | None = None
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
        grace: float = CLAIM_GRACE_S,
        pairing: Callable[[str], Awaitable[str | None]] | None = None,
    ) -> None:
        self._client = client
        self._broadcast = broadcast
        self._vm_map = vm_map
        self._default_profile = default_profile
        self._timeout = timeout
        self._grace = grace
        # Asked once the PC is up: returns a PIN when this box isn't paired with
        # Sunshine yet (and starts feeding it to Sunshine), else None.
        self._pairing = pairing
        self._sessions: dict[str, _Session] = {}
        # Pending delayed releases, keyed by vm; the value carries the
        # wall-clock epoch second the release fires at.
        self._releases: dict[str, asyncio.Task] = {}
        self._release_at: dict[str, float] = {}
        # Sessions are per item but claims are per vm: the item that last
        # started on a vm is the only one entitled to touch its claim.
        self._owner: dict[str, str] = {}

    def status(self, item_id: str) -> dict | None:
        s = self._sessions.get(item_id)
        return s.last if s else None

    @staticmethod
    def _is_terminal(s: _Session) -> bool:
        return s.last is not None and s.last["phase"] in ("ready", "failed")

    def _action(self, s: _Session) -> dict:
        value = f"{s.vm_host}\t{s.sunshine_app}"
        if s.pin:
            value += f"\t{s.pin}"
        return {"type": "moonlight", "value": value}

    async def _ready(self, s: _Session) -> None:
        """The PC is up: pair first if this box never has, then hand over."""
        if self._pairing is not None:
            try:
                s.pin = await self._pairing(s.vm_host)
            except Exception:  # a stream may still work
                logger.exception("could not check pairing with Sunshine")
        await self._emit(s, "ready", None, [])

    async def _emit(self, s: _Session, phase: str, reason: str | None, blocked: list[str]) -> None:
        payload = {
            "type": "launch_session",
            "item_id": s.item_id,
            "phase": phase,
            "reason": reason,
            "blocked_by": blocked,
            "profile": s.profile,
            "release_at": self._release_at.get(s.vm) if self._owner.get(s.vm) == s.item_id else None,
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
        vm = self._vm_map.get(vm_host, vm_host)
        self._cancel_release(vm)
        prev = self._sessions.get(self._owner.get(vm, ""))
        if prev and prev.last and prev.last["release_at"] is not None:
            # Its countdown just ended; don't leave a stale one in its status.
            prev.last = {**prev.last, "release_at": None}
        self._owner[vm] = item_id
        s = _Session(
            item_id=item_id,
            vm=vm,
            vm_host=vm_host,
            sunshine_app=sunshine_app,
            profile=profile or self._default_profile,
        )
        self._sessions[item_id] = s
        if self._client is None:
            await self._ready(s)
            return
        s.task = asyncio.create_task(self._run(s))

    async def confirm(self, item_id: str) -> bool:
        s = self._sessions.get(item_id)
        if not s or self._client is None or self._is_terminal(s):
            return False
        await self._client.put_claim(s.vm, s.profile, tier="game", preempt_active=True)
        return True

    async def aclose(self) -> None:
        """Shut down every live session task cleanly. Wired into the app
        lifespan's shutdown, before the GPU client/proxy client close, so a
        `_run` still awaiting `q.get()` isn't destroyed pending at teardown,
        and a timeout-path `delete_claim` can't fire against an
        already-closed client. `_sessions` is left intact - the status
        endpoint may still be queried while shutdown is in progress."""
        tasks = [s.task for s in self._sessions.values() if s.task and not s.task.done()]
        tasks += [t for t in self._releases.values() if not t.done()]
        self._releases.clear()
        self._release_at.clear()
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

    def _cancel_release(self, vm: str) -> None:
        task = self._releases.pop(vm, None)
        self._release_at.pop(vm, None)
        if task and not task.done():
            task.cancel()

    async def _release_later(self, vm: str) -> None:
        try:
            await asyncio.sleep(self._grace)
            assert self._client is not None
            with contextlib.suppress(Exception):
                await self._client.delete_claim(vm)
        finally:
            # Only forget our own entry; a newer release may have replaced it.
            if self._releases.get(vm) is asyncio.current_task():
                del self._releases[vm]
                self._release_at.pop(vm, None)

    async def leave(self, item_id: str) -> bool:
        """The player backed out of the game page. A granted claim stays for
        the grace period, then is released; anything earlier is a cancel."""
        s = self._sessions.get(item_id)
        if not s:
            return False
        phase = s.last["phase"] if s.last else None
        if phase in (None, "pending_confirmation", "failed"):
            await self.cancel(item_id)
            return False
        if self._client is not None and self._owner.get(s.vm) == item_id:
            self._keep(s.vm)
            await self._emit(s, phase, s.last["reason"], s.last["blocked_by"])
        return True

    def _keep(self, vm: str) -> None:
        """Hold the vm's claim for the grace period from now, then let it go."""
        self._cancel_release(vm)
        self._release_at[vm] = time.time() + self._grace
        self._releases[vm] = asyncio.create_task(self._release_later(vm))

    async def prepare(
        self, item_id: str, vm_host: str, sunshine_app: str, profile: str | None
    ) -> None:
        """Claim the GPU and wake the PC with no game to stream yet, so it is
        ready by the time someone picks one. Kept from the start, as after Back
        on a game's page: every message says when the claim lets go, and a game
        started meanwhile takes the claim over (see `start`)."""
        await self.start(item_id, vm_host, sunshine_app, profile)
        # Before the session's task first runs, so its first message has it.
        if self._client is not None:
            self._keep(self._sessions[item_id].vm)

    async def cancel(self, item_id: str) -> bool:
        s = self._sessions.get(item_id)
        if not s or (self._is_terminal(s) and s.last["phase"] == "failed"):
            return False
        owns = self._owner.get(s.vm) == item_id
        if owns:
            self._cancel_release(s.vm)
        if s.task:
            s.task.cancel()
        if self._client is not None and owns:
            with contextlib.suppress(Exception):
                await self._client.delete_claim(s.vm)
        # A ready session has already handed over Moonlight; it stays ready
        # (minus its release countdown), only an unfinished one reads as cancelled.
        if s.last is not None and s.last["phase"] == "ready":
            await self._emit(s, "ready", None, [])
        else:
            await self._emit(s, "failed", "cancelled", [])
        return True

    async def _run(self, s: _Session) -> None:
        assert self._client is not None
        q = self._client.subscribe()
        try:
            try:
                doc = await self._client.put_claim(s.vm, s.profile, tier="game")
            except httpx.HTTPStatusError as exc:
                # The daemon is reachable and actively rejected the claim (e.g. an
                # unmapped vm_host). This is not "unreachable" - fail loudly instead
                # of silently launching without a claim.
                body = exc.response.text.strip() or "gpu-manager rejected claim"
                logger.error("gpu-manager rejected claim for %s: %s", s.vm, body)
                await self._emit(s, "failed", body, [])
                return
            except Exception as exc:  # noqa: BLE001 - degrade, don't block the launch
                # Fail-open here is intentional (review Minor #3): anything that
                # isn't an HTTPStatusError above is treated as "daemon
                # unreachable", not "daemon rejected the claim", so the game
                # still launches without a claim rather than getting stuck.
                logger.warning("gpu-manager unreachable (%s); launching directly", exc)
                await self._ready(s)
                return
            deadline = asyncio.get_running_loop().time() + self._timeout
            last = (None, None, None)
            while True:
                phase, reason, blocked = derive_phase(doc, s.vm)
                if phase == "ready":
                    await self._ready(s)
                    return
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
                    pass
        finally:
            self._client.unsubscribe(q)
