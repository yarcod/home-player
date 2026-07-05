"""Launch sessions: claim a GPU slice, narrate progress, hand over Moonlight."""

from __future__ import annotations

import asyncio
import contextlib
import logging
from dataclasses import dataclass, field

import httpx

from home_player.gpu_manager import GpuManagerClient

logger = logging.getLogger(__name__)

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

    @staticmethod
    def _is_terminal(s: _Session) -> bool:
        return s.last is not None and s.last["phase"] in ("ready", "failed")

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
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

    async def cancel(self, item_id: str) -> bool:
        s = self._sessions.get(item_id)
        if not s or self._is_terminal(s):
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
                    pass
        finally:
            self._client.unsubscribe(q)
