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
