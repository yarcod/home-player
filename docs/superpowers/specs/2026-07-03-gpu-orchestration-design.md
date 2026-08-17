# GPU Orchestration Integration — Design

**Date:** 2026-07-03
**Status:** Draft — pending review
**Scope:** The gpu-manager daemon contract (new sibling repo) + home-player integration. Terranse changes are deployment-only and listed as prerequisites. The AI serving stack is out of scope; the contract supports it.

## 1. Context

The workstation (Proxmox host, RTX A5000 24 GB, NVIDIA vGPU) runs gaming VMs streamed via Sunshine/Moonlight. Two existing pieces:

- **game-sync** (port 9766, inside each gaming VM): Lutris↔Sunshine bridge and game-library API. Home-player's `GameSyncProvider` polls its `GET /games` read-only. Untouched by this design.
- **gpu-manager** (Proxmox host): today a set of bash scripts in terranse's Ansible role (`gpu-allocate.sh`, `gpu-reconfig.sh`, `gpu-preempt.sh`, `session-watcher.sh`) plus an optional inline `python3 -m http.server` API (disabled by default). Nothing in home-player calls it.

Problems this design solves:

1. The frontend cannot request a GPU slice for a game; the per-game profile choice only reaches a `moonlight --gpu-profile` CLI arg that nothing reads.
2. There is no way for an AI workload to claim the full 24 GB and displace gaming VMs. Existing docs treat AI only as preemptible background — the inverse of the desired policy.
3. App logic lives in the installer repo (terranse), as bash + an http.server hack. Principle going forward: **terranse only installs; applications interact.**

### Hard physical constraints (these shape the contract)

- **Homogeneous slices:** all active A5000 mdev slices must share one profile. Valid layouts: 1×Q-24C, 2×Q-12C, 3×Q-8C (plus smaller Q-1C/2C/4C). Changing profile = shut down **all** slice-holding VMs, destroy all mdevs, recreate, reattach (`qm set --hostpci0 ...,mdev=`), restart. Takes up to ~300 s.
- **Long-running everything:** wake-from-suspend, reconfigure, preempt. Request/response RPC cannot represent this; the contract is therefore declarative state + events.
- **Physical failures are normal:** mdev destroy timeouts, VMs refusing shutdown, vGPU licensing failures (see DLS/595 blocker). These must be first-class observable states.

## 2. Decision record

| Decision | Choice | Alternatives rejected |
|---|---|---|
| Contract style | Declarative: observed state + per-workload claims + events | Imperative RPC (breaks on long ops, poor pubsub fit); hybrid sugar (YAGNI) |
| Daemon home | New sibling repo, single **Go** binary on the Proxmox host | Python strict-tooling (env management on hypervisor); Rust (cost); staying in terranse (violates installer/app split) |
| Desired-state shape | **Claims per workload** (one claim per VM) | Global modes enum (multi-client write contention) |
| Arbitration | **Activity-aware tiers**: active-game > ai > idle-game > background | Static ai-on-top (kills live sessions); ask-the-user (blocks headless AI) |
| AI scope v1 | Contract + manual CLI claim only | Designing AI VM/stack now |
| gpu-manager client | **home-player backend mediates**; UI over existing WS | Shell direct (per-platform duplication); via game-sync (couples separate apps) |
| Launch UX | Progress overlay, auto-launch Moonlight at ready, preempt-active only behind explicit confirm, ~6 min budget | Manual final step; never-preempt |
| session-watcher | **Absorbed into daemon** (single qm/mdev mutator, activity is an arbitration input) | Separate watcher + locking |
| Auth v1 | **None — LAN-trusted** (accepted risk; IPID DHT later becomes transport + auth) | Static bearer token; management-VLAN bind |
| Transport thinness | HTTP/SSE veneer over a state doc + claims, designed for 1:1 replacement by owner's pubsub later | — |

## 3. Architecture

```
┌─ TV / phone (Leptos UI + Tauri shell) ─┐
│   launch overlay ── WS ──┐             │
└──────────────────────────┼─────────────┘
                           │
               home-player backend (FastAPI, :9600)
                 ├─ GameSyncProvider ── GET /games ──► game-sync (in each gaming VM, :9766)
                 └─ gpu_manager client ── HTTP + SSE ──► gpu-manager daemon (Proxmox host)
                                                           │  reconcile loop (sole mutator)
                                                           ├─ qm status/suspend/resume/set/stop
                                                           ├─ mdev sysfs create/destroy
                                                           └─ inotify: Sunshine session files (NFS)
```

## 4. Component: gpu-manager daemon (new repo)

### 4.1 Shape and deployment

- Single Go binary, `gpu-manager.service` on the Proxmox host. Subcommands: `serve` (daemon) and `ctl` (CLI client).
- Config `/etc/gpu-manager/config.yaml`: GPU PCI address, profile table (name → vram_mb, max_instances, mdev type), vm-map (name → VMID, tier), Sunshine session-file dir, idle grace period (default 300 s), listen address.
- Terranse's `gpu-manager` role shrinks to: install binary + render config + enable unit. `session-watcher.service` and the API unit are removed. Bash scripts retired (optionally kept unwired as break-glass during rollout).

### 4.2 State model

**Claims** — desired state, one per VM, keyed by VM name:

```json
{ "vm": "gaming-1", "profile": "Q-12C", "tier": "game", "preempt_active": false }
```

Tiers: `game`, `ai`, `background`. Claims persist until superseded (re-PUT) or deleted; no leases/heartbeats — stale claims are harmless because idle VMs are always preemptible.

**Observed state** — one JSON document, monotonically versioned:

```json
{
  "seq": 4127,
  "gpu": { "layout_profile": "Q-8C",
           "slices": [ {"uuid": "…", "vm": "gaming-1"}, {"uuid": "…", "vm": null} ] },
  "vms": [ { "name": "gaming-1", "vmid": 201, "power": "running",
             "session": "active", "slice": "…", "sunshine_reachable": true } ],
  "claims": [ { "vm": "gaming-1", "profile": "Q-12C", "tier": "game",
                "status": "reconciling", "reason": null } ],
  "reconcile": { "phase": "reconfiguring_gpu", "step": "destroying mdevs", "started_at": "…" }
}
```

Claim `status`: `satisfied | pending | reconciling | failed` with human-readable `reason` (e.g. `"blocked by active session on gaming-2"`, `"mdev destroy timeout"`).

Wire-format note (v1 implementation): fields shown as `null` above (`slices[].vm`, `reason`, `vms[].slice`, `reconcile`) are **omitted** from the JSON when empty rather than emitted as `null`; error responses are plain text, not JSON. Clients must treat missing and null as equivalent.

Arbitration note (v1 implementation): claims are in-memory only. At each reconcile pass the daemon synthesizes implicit claims (at the VM's configured tier, current layout profile) for running slice-holders that have no explicit claim, so a daemon restart never strips arbitration protection from a live session, and unclaimed-but-active VMs still outrank non-preempting claims.

### 4.3 Reconcile loop

A single serialized loop — the **only** process that mutates VMs or mdevs (this is why session-watcher is absorbed; two `qm` writers race).

Each pass:

1. **Observe:** `qm status` per mapped VM, mdev sysfs, Sunshine session files (inotify + rescan), TCP-probe Sunshine port on running VMs.
2. **Prioritize:** effective priority = tier adjusted by activity: `active-game > ai > idle-game > background`. `preempt_active: true` on a claim lets it outrank an active session (only ever set after explicit user confirmation upstream).
3. **Solve:** choose the homogeneous layout satisfying the highest-priority claims (prefer current layout when it fits — no gratuitous reconfigures). Unsatisfiable claims → `pending` with reason.
4. **Plan & execute:** ordered steps — suspend-to-disk displaced gaming VMs / shut down background VMs (`qm shutdown` → `qm stop` fallback, as today) → destroy mdevs → **safety gate:** verify `/sys/bus/mdev/devices/` empty within timeout → create mdevs → `qm set` attach → start/resume claimants → wait for `sunshine_reachable` on game-tier VMs. Emit an event after every step.
5. **Idle-suspend:** a running gaming VM with no session for `grace_period` and no unsatisfied higher-priority claim is suspended to disk (current session-watcher behavior, now an ordinary reconcile action).

Failures mark the claim `failed` with the step and stderr excerpt in `reason`, leave the system in the safest observed state, and never retry destructive steps in a tight loop (exponential backoff, cap).

### 4.4 HTTP API (thin veneer — designed for later 1:1 pubsub replacement)

No auth; binds to LAN (accepted risk, superseded by IPID DHT transport+auth later).

- `GET /v1/state` → the state document above.
- `PUT /v1/claims/{vm}` body `{profile, tier, preempt_active?}` → upsert; returns updated state doc. 400 on unknown VM/profile.
- `DELETE /v1/claims/{vm}` → withdraw.
- `GET /v1/events` → SSE; each state change emits the **full state doc** with its `seq` (small enough; clients never diff). Reconnect-safe: client just resyncs from the latest event.

Pubsub mapping (future): state doc = retained message on a state topic; claims = messages on per-VM desire topics. No verb translation needed.

### 4.5 CLI

`gpu-manager ctl status | watch | claim <vm> --profile <P> --tier <T> [--preempt-active] | release <vm>` against the local daemon. This is the v1 lever for the AI scenario: `gpu-manager ctl claim ai-vm --profile Q-24C --tier ai` suspends idle gaming VMs, reconfigures to 1×Q-24C, and hands the AI VM the whole card — exercisable before any AI stack exists.

## 5. Component: home-player backend

### 5.1 gpu-manager client

New module (e.g. `home_player/gpu_manager.py`): httpx client + background SSE-consumer task caching the latest state doc. New config key:

```yaml
gpu_manager:
  url: http://proxmox-host:8080
  vm_map:                 # game-sync vm_hostname -> gpu-manager VM name (identity when omitted).
    gaming: gaming-1      # REQUIRED in practice when the names differ: an unmapped host is
  default_profile: Q-8C   # rejected by the daemon (400 unknown vm) and the launch fails loudly.
```

`default_profile` is home-player's own final fallback in the profile-resolution chain — the daemon is never asked for a default.

**Graceful degradation:** if the key is absent, or the daemon is unreachable at launch time, the launch flow falls back to today's behavior — direct Moonlight action, no claim, warning logged. The TV never bricks because the hypervisor daemon is down.

### 5.2 Launch sessions

- `POST /games/{id}/launch` body `{profile?: str}` (optional) → **202** `{"status": "started"}`; **404** unknown game; **409** game has no Moonlight candidate (not installed / no Sunshine app). Flow:
  1. Resolve target VM from game-sync's `vm_hostname` via `gpu_manager.vm_map`; resolve profile: request override → stored per-game override → `gpu_profile_recommended` → `gpu_manager.default_profile`.
  2. `PUT` the claim with `tier: game`; subscribe the session to daemon events.
  3. Relay progress to the client over the **existing backend↔client WebSocket** as `launch_session` messages (schema below): `allocating → reconfiguring_gpu → waking_vm → starting_stream → ready | pending_confirmation | failed`. The claim's `reason` text is forwarded; the daemon's low-level `reconcile.step` detail is not relayed in v1.
  4. On `ready`: final WS message carries the Moonlight action payload (`"{vm_host}\t{sunshine_app}"`, same format the shell already parses).
  5. On `pending_confirmation` (claim blocked by another VM's active session): wait for `POST /games/{id}/launch/confirm-preempt` (**204**; **404** when no live session; re-PUT with `preempt_active: true`), queue (keep waiting), or `POST .../cancel` (**204**/**404**; DELETE claim). Confirm/cancel on a session already `ready`/`failed` is a no-op **404** — a late cancel never tears down a live claim.
  6. **Budget:** 6 minutes to `ready`, else emit `failed` with last daemon state and DELETE the claim.
  7. A daemon **rejection** (4xx, e.g. unmapped VM) emits `failed` with the daemon's error text — only transport-level failures degrade to the direct-launch fallback.

- `GET /games/{id}/launch` → current session's last `launch_session` payload (for WS-reconnect rebuild); 404 when none.

**`launch_session` WS message schema** (also returned by `GET .../launch`):

```json
{ "type": "launch_session", "item_id": "gamesync:7", "phase": "pending_confirmation",
  "reason": "blocked by active session on gaming-2" ,
  "blocked_by": ["gaming-2"],
  "action": null }
```

`reason` is null when not applicable; `blocked_by` (renamed from the daemon's `blocked_by_active`) is `[]` except in `pending_confirmation`; `action` is non-null only on `ready` and nests `{"type": "moonlight", "value": "{vm_host}\t{sunshine_app}"}`. Clients must ignore messages for items they did not initiate (the backend broadcasts to all WS clients in v1).

**Per-game profile endpoints:** `GET /games/{id}/gpu-profile` → **200** `{"profile": "Q-12C" | null}`; `PUT` body `{"profile": "Q-8C"|"Q-12C"|"Q-24C"}` → **204**, **422** on any other value. No clear-override affordance in v1.

Launch claims are not withdrawn on success; the daemon's idle-suspend reclaims the VM after the session ends.

### 5.3 Per-game GPU profile override

Moves server-side so all clients share it: small persisted JSON store next to the config (`~/.config/home-player/gpu-profiles.json`), API `GET/PUT /games/{id}/gpu-profile`. The Tauri shell's profile persistence and `--gpu-profile` Moonlight arg are **deleted**.

## 6. Component: frontend (Leptos) + shell (Tauri)

- **Launch overlay** (full-screen, driven by `launch_session` WS messages): step label + spinner with honest text ("Reconfiguring GPU — this takes a few minutes"); on `pending_confirmation` a focused dialog: **Suspend it / Wait / Cancel**; on `failed` the daemon's reason; on `ready` it auto-dispatches the Moonlight action to the shell — no extra keypress.
- **Game details view:** one GPU status line (current layout / VM power) from backend cache, plus the profile picker (Q-8C / Q-12C / Q-24C, recommended highlighted) wired to `PUT /games/{id}/gpu-profile`. Gamepad Y opens it, per the original design intent.
- **No GPU dashboard** (non-goal). No badges on cards in v1.
- **Shell:** `dispatch.rs` drops profile lookup/persistence; Moonlight launch is unchanged otherwise.

## 7. Error handling summary

| Failure | Surface |
|---|---|
| Daemon unreachable / not configured | Backend falls back to direct Moonlight, logs warning |
| Claim unsatisfiable (active session holds GPU) | `pending_confirmation` → user chooses suspend/wait/cancel |
| Reconfigure step fails (mdev/qm/licensing) | Claim `failed` + reason → overlay shows it; daemon backs off, no destructive retry loop |
| VM boots but Sunshine never reachable | `starting_stream` stalls → 6 min budget → `failed` with last state |
| Backend restarts mid-session | SSE resubscribe + state resync by `seq`; in-flight launch session is lost (user re-launches; claim already in place makes retry fast) |
| WS client disconnects | Overlay state rebuilt from `GET /games/{id}/launch` status on reconnect (session kept server-side for its lifetime) |

## 8. Testing

- **Daemon (Go):** the reconciler depends on interfaces (`VMDriver`, `MdevDriver`, `ActivitySource`, `Clock`) — unit-test the solver and step-planner against fakes: layout choice, priority/preemption cases, failure paths, idle-suspend timing. Golden tests for the state doc JSON. An integration smoke mode against a real host is manual.
- **Backend (pytest, existing conventions):** respx-mock the daemon API; test launch-session state machine, fallback-when-unconfigured, profile resolution order, confirm-preempt path, budget timeout.
- **Frontend (existing wasm test setup):** overlay renders each `launch_session` state; dialog actions dispatch the right calls.
- **Manual gates (MANUAL-GATES.md):** real end-to-end on the workstation — launch requiring reconfigure; AI claim via `ctl` suspending gaming VMs and taking Q-24C; recovery after daemon restart.

## 9. Rollout & prerequisites

1. Build gpu-manager repo (daemon + ctl), deploy manually to the host alongside existing scripts (scripts unwired, kept as break-glass).
2. Terranse: replace the role internals (install binary + config + unit; remove session-watcher and API units). *Terranse work is deployment-only and planned in that repo.*
3. Home-player backend + frontend + shell changes behind the `gpu_manager` config key.
4. Prove manual gates; delete bash scripts.

## 10. Risks & open questions

- **`qm suspend --todisk` with attached vGPU:** current session-watcher already relies on it, but hibernation with mdev devices is historically fragile across driver versions. If it proves unreliable, the fallback is clean shutdown for displaced VMs (slower resume). Verify early in daemon development.
- **vGPU licensing (DLS/595 blocker):** a VM can start with a slice but fail to license, degrading performance. v1 surfaces this only indirectly (Sunshine reachable but bad experience). Out of scope to detect; noted for a future `licensed` field in VM state.
- **No auth (accepted):** anyone on the LAN can move GPU claims. Accepted for v1; IPID DHT transport+auth is the planned successor for all remote surfaces.
- **AI VM does not exist yet:** the `ai` tier is exercised only via `ctl` until the AI serving VM/wrapper is designed (separate future project; it will publish claims like any actor).

## 11. Non-goals

- Game install/uninstall flow (game-sync install API) — separate feature.
- GPU dashboard UI, card badges.
- Intel iGPU SR-IOV slices (config keeps the section; reconciler targets the A5000 only in v1).
- Multi-GPU, multi-host.
- Designing the AI serving stack or its auto-claimer.
