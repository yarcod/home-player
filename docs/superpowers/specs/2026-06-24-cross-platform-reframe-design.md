# Home Player — Cross-Platform Reframe — Design Spec

**Date:** 2026-06-24
**Status:** Draft for review
**Supersedes (frontend only):** `2026-05-16-home-player-design.md` — the backend/provider/data-model design from that spec stands; this document replaces the **frontend strategy** (QML containment) and adds **remote/mobile reach**.

## Problem

The original Home Player is a KDE Plasma 6 containment: a pure-QML renderer that replaces Bigscreen's homescreen. That ties the entire user-facing experience to a single desktop environment. It cannot run on a phone, a tablet, or a browser — so none of the "browse, manage, and watch from anywhere" use cases are possible.

We want the **best of both worlds**: keep a polished couch experience on the TV, *and* make the same product usable from an Android phone (and any browser) while away from home — including actually watching Jellyfin media on the phone.

## Goal

One product, reachable everywhere, with **a single source-of-truth UI implementation** and the **smallest possible platform-specific surface**.

User intents to support (confirmed):
- **Browse & manage** the library from anywhere (favorites, request downloads via Sonarr/Radarr, manage queue).
- **Actually watch/play** Jellyfin media on the phone itself while away.
- **Same homescreen, different device** — a faithful Netflix-style homescreen on mobile, behaving sensibly per-context.

Explicitly *not* a goal: using the phone as a remote control for the TV (casting-to-TV was not requested).

## Architecture

Three layers, each with one responsibility:

```
┌─ BACKEND — "the brain" (FastAPI) ─────────────────────────────────────┐
│  Aggregates Jellyfin / Sonarr / Radarr / games / apps into /rows + /ws │
│  Image proxy. Provider plugin system. (all unchanged from v1)          │
│  NEW: client-capability negotiation, configurable bind interface,      │
│       trusts IPID cryptographic identity (no auth layer of its own)    │
└──────────────────────────────────────────────────────────────────┬───┘
                                                                     │  /rows, /ws, /proxy
┌─ WEB UI — single source of truth (Rust → WASM, Leptos) ────────────┴───┐
│  The ENTIRE homescreen: rows, hero banner, cards, detail overlay,      │
│  playback. HTML5 <video> + hls.js for Jellyfin. Couch spatial-nav.     │
│  Calls native capabilities through a typed Bridge interface only.      │
└──────────────┬───────────────────────────────────────┬────────────────┘
        runs inside ...                          runs inside ...
┌──────────────▼─────────────────┐      ┌────────────────▼─────────────────┐
│ TV shell — Tauri kiosk (Linux) │      │ Mobile shell — same Tauri project │
│  • WebKitGTK webview, fullscreen│      │  • Android System WebView         │
│  • Rust bridge implements:      │      │  • Bridge: media-only (no local   │
│    launch app/game/Waydroid/    │      │    exec); play in-app             │
│    Moonlight, GPU-profile pick, │      │  • IPID client embedded           │
│    gamepad/CEC input forwarding │      │                                   │
│  • IPID client embedded         │      │                                   │
└─────────────────────────────────┘      └───────────────────────────────────┘
```

The crucial property: **rendering lives in exactly one place** (the web UI). The shells contribute *capabilities*, not UI. The only platform-specific code is the Bridge implementation per shell.

## Why this shape (decision record)

Each decision below was reached interactively; recorded here so the rationale survives.

1. **The v1 split already did the hard part.** The backend was always a plain HTTP/WebSocket API returning normalized rows/items; QML was a pure renderer. So "cross-platform" is a frontend change, not a backend rewrite.

2. **One web UI inside thin native shells**, not two parallel frontends. A separate QML-for-TV + web-for-mobile would duplicate the entire UI and split the (now client-aware) action logic across two codebases. A single web UI hosted in a per-platform shell removes that duplication.

3. **Tauri kiosk on the TV, not a Plasma containment + QtWebEngine.**
   - A Plasma/Qt host can only embed a webview via **QtWebEngine (Chromium)** — heavy, bundles a full browser. The light OS webview (WebKitGTK) is GTK and does not embed cleanly in Qt.
   - A **Tauri** app uses the OS webview directly (**WebKitGTK on Linux**, **Android System WebView** on phones), bundles no Chromium, and its **Rust layer is the native bridge**.
   - The "good parts of KDE" for a couch UI — gamepad input, CEC/remote, launching local apps/games, GPU picking, fullscreen-at-boot — are **not** exclusive to a Plasma containment; any native process (Tauri's Rust side) does them, and does local launching *better* (not sandboxed). The only thing lost is "being a containment inside Bigscreen's shell," which we were replacing anyway.
   - Result: **one shell codebase** retargeted to TV and Android, all-Rust, lighter, and the IPID client embeds in the same binary.

4. **Leptos for the web UI (decided).** A DOM-based Rust→WASM framework is required so HTML5 `<video>`/hls.js work for Jellyfin playback (canvas frameworks like Slint/egui can't). Once Tauri is the shell, Dioxus's multi-renderer advantage is moot, so Leptos's fine-grained reactivity (ideal for an animation-heavy media UI) wins. (Dioxus would have been the acceptable alternative.)

5. **IPID is the transport and the auth.** IPID (Identity-based Pastry DHT, the sibling Rust project) provides cryptographic `DID:IP` identity and — confirmed — full auth support. So we build **no bespoke auth layer**: the backend binds to the IPID-provided interface and trusts the identity boundary; the shells embed the IPID client. No public exposure, no generic VPN.

## Components

### 1. Backend changes (FastAPI)

The provider system, data model, image proxy, caching, and WebSocket fan-out from v1 are **unchanged**. Three additions:

#### a. Client-aware action model (the central change)

Today an `item.action` is a single opaque `{type, value}` where `type ∈ {url, exec, dbus}`. Local-machine actions (`exec`, `dbus`, Waydroid launch, Moonlight) are meaningless on a remote phone and would render as dead cards.

Change: a client announces its **capabilities**, and the backend resolves each item to an action that client can actually perform — or omits the item.

- Client sends capabilities on `GET /rows` (e.g. header `X-Client-Capabilities` or query param), drawn from a fixed vocabulary:
  - `play_video` — can play an HTTP video stream in-app (all clients).
  - `exec` — can launch local processes (TV shell only).
  - `dbus` — can make D-Bus calls (TV shell only).
  - `moonlight` — can launch a Moonlight game stream (TV shell only).
- The backend attaches, per item, the **best action the client supports**, and **drops items whose only action the client cannot perform** (e.g. a desktop-app card on a phone). Rows that become empty auto-hide (existing behavior).
- Providers express actions as an **ordered list of candidates** (most-preferred first); the backend picks the first the client supports:
  ```python
  # provider returns, per item:
  "actions": [
    {"type": "moonlight", "value": "...", "requires": "moonlight"},
    {"type": "url",       "value": "...", "requires": "play_video"},  # fallback
  ]
  ```
  Resolution lives in the backend so both shells (and any future client) stay thin and consistent.

This is backward-compatible: a client sending no capabilities is treated as a full-capability local client (today's QML behavior), so the existing/legacy path still works during migration.

#### b. Configurable bind interface

`backend.host` already exists in config; make the service bind cleanly to a non-loopback / IPID-provided interface and document it. No `0.0.0.0`-by-default; the operator (or IPID) chooses the interface.

#### c. IPID identity passthrough

The backend trusts the IPID identity at its boundary. Requests arriving over the IPID interface are authenticated by IPID; the backend reads the verified caller identity (header/socket-peer/IPID SDK) and may use it for per-user scoping later (multi-user is still out of scope for now). No password/token/OIDC code is written here.

### 2. Web UI (Leptos, Rust → WASM) — the single source of truth

Reimplements the v1 homescreen as a web app. Visual language, hero binge-velocity scoring, card styles, and detail overlays from the v1 spec carry over verbatim — only the rendering technology changes.

Responsibilities:
- Fetch `GET /rows` (with capabilities), render rows/hero/cards, subscribe to `/ws` for live updates, fall back to polling.
- Resolve images from the backend proxy (the v1 `resolveImageUrls` concern becomes "prepend backend base URL").
- **Playback:** Jellyfin via HTML5 `<video>` + **hls.js** for HLS/transcoded streams. Identical on TV and phone.
- **Couch spatial-navigation:** a focus/spatial-nav system driven by directional events. On the TV these events arrive from the shell's gamepad/CEC bridge; in a browser/phone they come from keyboard/touch. (This is functionality QML provided for free and must now be built — see Risks.)
- **Native actions:** when an item's resolved action is non-`play_video` (e.g. `exec`/`moonlight`), the UI calls the **Bridge** rather than handling it itself.

### 3. The Bridge contract

A small, typed, versioned interface the web UI depends on; each shell provides an implementation. This is the **only** platform-specific seam.

Indicative surface (final shape TBD in the plan):
```
Bridge {
  capabilities() -> Set<Capability>          // what this host can do
  launchExec(value)                          // TV only
  launchDbus(value)                          // TV only
  launchMoonlight(value)                     // TV only
  pickGpuProfile(gameId) -> Profile          // TV only
  onInput(callback)                          // directional/gamepad/CEC events → web UI
}
```
- On the **TV (Tauri)**: implemented in Rust — `exec`, D-Bus, Moonlight launch, GPU picker, and reading gamepad (evdev/SDL) + CEC (libcec), forwarding directional input to the web UI.
- On **mobile (Tauri Android)**: only media-capable methods are present; local-launch methods are absent, so the backend never offers those actions (capabilities negotiation keeps the two ends consistent).
- In a **plain browser** (no Tauri): a no-op/stub bridge advertising only `play_video`.

### 4. Shells (one Tauri project, two targets)

- **TV (Linux/WebKitGTK):** fullscreen kiosk, autostarted via systemd user service (reuse/replace the existing `home-player-backend.service` pattern). Hosts the web UI, implements the full Bridge, embeds the IPID client.
- **Android (System WebView):** the same Tauri project built for Android. Implements the media-only Bridge, embeds the IPID client.

## Data flow (unchanged in spirit)

1. Shell starts, opens the web UI pointed at the backend (over IPID).
2. Web UI `GET /rows` with its capability set → backend returns rows with client-appropriate actions, empty rows hidden.
3. Web UI subscribes to `/ws`; backend pushes `rows_updated` on cache change (existing dedupe-by-hash logic stands).
4. Selecting an item: `play_video` → in-app `<video>`; anything else → Bridge call.

## Project structure

```
home-player/
├─ backend/          # FastAPI — extended: capability negotiation, bind, IPID identity
├─ web/              # Leptos web UI — the single source-of-truth frontend
├─ shell/            # Tauri project — TV + Android targets, Rust Bridge, IPID client
├─ containment/      # LEGACY QML — kept for reference, no longer built/installed
├─ systemd/          # user services (backend + TV kiosk autostart)
└─ docs/superpowers/specs/
```

## What is kept / changed / retired

| Component | Disposition |
|---|---|
| Backend providers, data model, cache, proxy, WS | **Kept** as-is |
| Backend action model | **Changed** → client-aware, ordered action candidates |
| Backend bind / identity | **Added** → configurable bind, IPID identity trust |
| QML containment renderer (`HomeScreen`, `HeroBanner`, cards, etc.) | **Retired** — reimplemented once in the web UI |
| Couch features (gamepad/CEC, local launch, GPU picker) | **Relocated** from QML to the Tauri Rust bridge |
| Plasma Bigscreen containment integration | **Dropped** — replaced by a fullscreen Tauri kiosk |

## Risks & validation (sequenced first in implementation)

1. **WebKitGTK video HW-decode** for Jellyfin on the TV box. This is the known soft spot of dropping Chromium. *First milestone:* a spike confirming acceptable HW-accelerated playback of a representative Jellyfin stream in WebKitGTK on the target hardware. If it fails irrecoverably, the fallback is QtWebEngine for the TV shell only (mobile/browser unaffected) — but this would re-split the shell, so we validate before building broadly.
2. **Couch spatial-navigation in a web UI.** QML gave directional focus for free; here it's built and driven by bridge input events. Validate the focus model + input latency early on real gamepad/CEC input.
3. **IPID client embedding** in Tauri (TV + Android) and backend identity trust at the boundary. Validate a phone reaching the home backend over IPID with a verified identity.

## Out of scope (unchanged from v1, plus)

- Casting/remote-controlling the TV from the phone.
- Offline downloads, background audio, native push (PWA/WebView limits) — revisit if a need appears.
- Multi-user scoping (the IPID identity makes this *possible* later; not built now).
- Bespoke auth/OIDC (IPID owns this).

## Decisions confirmed by reviewer

- **Web framework: Leptos.** Confirmed 2026-06-24. (Dioxus was the alternative.)

## Reconciliation amendments (2026-06-24)

A cross-plan consistency review of the five implementation plans surfaced collisions and gaps. These amendments are now **authoritative** and override anything in the original sections or the plans that conflicts. (Items marked ⚠️ are sound defaults chosen during reconciliation, pending owner confirmation.)

### R1 — Plan A is a throwaway spike, off the canonical paths
Plan A (walking skeleton) must NOT create or edit the canonical files owned by B/C/D. It builds its minimal slice under a dedicated `spike/` directory (`spike/web-min/`, `spike/shell-min/`) and makes **no** changes to `backend/home_player/capabilities.py` or the real request handlers — any backend capability gate it needs is a clearly-marked temporary inline block, reverted at the end. A ends by recording its findings (esp. the WebKitGTK HW-decode result) into the spec/risk notes; its `spike/` artifacts are disposable and are deleted before C/D land. The canonical `web/`, `shell/`, and backend changes are owned by B/C/D/E only.

### R2 — Canonical Rust Bridge trait (owned by Plan D)
Plan D defines, in `shell/src-tauri/src/bridge.rs`, the single Rust bridge contract that E implements:
```rust
#[derive(serde::Deserialize)]
pub struct Action { #[serde(rename = "type")] pub r#type: String, pub value: String }
pub enum BridgeError { Unsupported(String), Failed(String) }
pub trait Bridge: Send + Sync {
    fn capabilities(&self) -> Vec<String>;
    fn launch(&self, action: Action) -> Result<(), BridgeError>;
    fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>;
}
pub fn select_bridge() -> Box<dyn Bridge>;   // cfg-selects Desktop vs Android
```
D's `DesktopBridge` and E's `AndroidBridge` both `impl Bridge`. The Tauri command layer and the injected `window.__HOMEPLAYER_BRIDGE__` call through `dyn Bridge`. The JSON field name is `type` everywhere (`r#type` in Rust).

### R3 — Single IPID seam (owned by Plan D), one crate
Plan D defines once, in `shell/src-tauri/src/ipid.rs`: `pub trait IpidTransport` (resolves the backend base URL / provides the connection) and `pub enum IpidError`. Exactly **one** real implementation, `RealIpidTransport` (`ipid_real.rs`), wraps a **single** IPID crate — `ipid-ipc` (the gRPC daemon client). D drops `ipid_node`/`DirectController`. The real method calls are confirmed at integration via an explicit task step (`cargo doc -p ipid-ipc` to verify the `DaemonController`/client surface) — flagged as an integration-verification step, not a silent placeholder.

### R4 — ⚠️ Video transport: a streaming media endpoint (Plan B)
The image `/proxy/{provider}/{path}` (buffered, 20 MB-capped) is for images only. Plan B adds a separate streaming endpoint `GET /stream/{provider_id}/{path}` that does a **range-aware streaming passthrough** (forwards `Range` request headers and upstream `Content-Range`/`Accept-Ranges`, no size cap, streamed not buffered) with the provider's auth headers. All `play_video` action values are real HTTP(S) URLs routed through `/stream/...`. *Default rationale:* keeps playback inside the IPID identity boundary rather than exposing Jellyfin directly. ⚠️ Confirm streaming-through-backend vs direct-to-Jellyfin.

### R5 — Action vocabulary gains `details`; `play_video` values must be real video URLs
Capability/vocabulary becomes: `play_video`, `exec`, `dbus`, `moonlight`, **`details`**. `details` is **universally supported** — the backend treats every client as having it (it just opens the in-UI detail overlay; no native capability required). Provider action assignments:
- **Jellyfin media** → `[{type:"url", value:"<real /stream URL>", requires:"play_video"}, {type:"details", value:"<item-id>", requires:"details"}]`.
- **Sonarr/Radarr upcoming, and any non-streamable/browse-only item** → `[{type:"details", value:"<item-id>", requires:"details"}]` (no `play_video` candidate; they were never playable).
- **GameSync** → `[{type:"moonlight", ...}, {type:"details", ...}]` (no fake `play_video` fallback unless/until a real game-stream HTTP endpoint exists).
An item always resolves to at least `details`, so nothing silently vanishes. The web UI dispatch: `url`→play in `<video>`; `details`→open detail overlay; `exec|dbus|moonlight`→`bridge.launch(action)`.

### R6 — WebSocket is a refetch signal, not a payload (Plans B + C)
`/ws` broadcasts a lightweight signal `{type:"rows_updated"}` (no row payload). On receipt the web UI **re-fetches `GET /rows` with its own `X-Client-Capabilities` header**, guaranteeing per-client-correct resolution on live updates. This removes the dead-card-over-WS gap and simplifies the broadcast (no per-connection resolution needed).

### R7 — Detail-overlay open trigger; input vocabulary gains `info`
The shared input event `dir` vocabulary becomes: `up`, `down`, `left`, `right`, `select`, `back`, **`info`**. The web UI opens the detail overlay for the focused item on `info` (and the hero "Details" button's `on:click`). Shells (D/E) forward an info affordance (gamepad Y / CEC equivalent) as `dir:"info"`.

### R8 — Dependency graph (authoritative)
`A` is an independent throwaway spike (blocks nothing). `B` is the backend foundation (no sibling deps). `C` depends on `B`. `D` depends on `B` and `C`. `E` depends on `B`, `C`, and `D`. Plan D's earlier "depends on Plan A for the backend action model" is wrong — that is **Plan B**.

### R9 — IPID seam shape, run_shell, and backend test contract (Plans D + E + B)
A second review found D and E diverged on the IPID seam and E's backend test assumed a non-existent API. These are now authoritative; **Plans D and E must both conform** (D owns the files; the *shape* below wins regardless of D's earlier draft).

**IpidTransport seam (async), defined once in `shell/src-tauri/src/ipid.rs`:**
```rust
#[async_trait::async_trait]
pub trait IpidTransport: Send + Sync {
    fn local_did(&self) -> String;                                  // this node's DID:IP
    async fn backend_base_url(&self) -> Result<String, IpidError>;  // resolve home backend over the overlay
}
#[derive(Debug)]
pub enum IpidError { Unavailable(String) }
```
**Real impl (`ipid_real.rs`, owned by D), wrapping the single `ipid-ipc` crate:**
```rust
impl RealIpidTransport {
    pub async fn connect(daemon_endpoint: &str, backend_did: &str) -> Result<Self, IpidError> { /* ... */ }
}
```
Until the `ipid-ipc` surface is confirmed by the `cargo doc -p ipid-ipc` integration step, `connect()` and `backend_base_url()` **return `Err(IpidError::Unavailable("ipid-ipc wiring pending integration".into()))` — never `unimplemented!()`/panic**, so the shell degrades gracefully and `run()` exits cleanly on `Err`.

**Builder hook (D), called by both desktop main and the Android entry:**
```rust
pub fn run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>);
```
Callers box the transport: `run_shell(select_bridge(), Box::new(RealIpidTransport::connect(daemon, did).await?))`.

**Backend test contract (binds E's e2e test to the real backend):** `create_app(*, cache=None, config=None, registry=None, proxy_client=None)` is keyword-only with **no `providers` parameter**; tests populate data by pre-loading the cache (`cache = RowCache(); cache.update(provider_id, rows)`) and/or registering a `ProviderRegistry`, mirroring Plan B's fixtures. `GET /rows` returns a **bare JSON array** (not `{"rows": [...]}`); read it as `resp.json()[i]["items"]`. Any shell-side mock of the rows body must also be a bare array.

**capabilities() description alignment:** a host's `bridge.capabilities()` returns the full set that host supports (always includes `play_video`; `exec`/`dbus`/`moonlight` additionally on the TV). The web UI always adds `play_video` + `details` and de-duplicates, so the resolved client capability set is correct regardless. (Implementation was already correct; this only fixes the prose in Plan B's dependency note.)
