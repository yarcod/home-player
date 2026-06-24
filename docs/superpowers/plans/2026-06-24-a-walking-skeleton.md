# Walking Skeleton (Cross-Platform Reframe — Plan A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Build the thinnest end-to-end vertical slice that DE-RISKS the architecture before broad investment: a Tauri WebKitGTK fullscreen kiosk on the TV box loads a minimal Leptos UI that fetches `GET /rows` (sending `X-Client-Capabilities`), renders a flat list of item titles, and plays ONE Jellyfin video via HTML5 `<video>` + hls.js when an item is selected. The slice exists to validate three spec risks: (1) **PRIMARY** — WebKitGTK hardware-accelerated video decode of a real Jellyfin stream on the target hardware; (2) the backend → web → shell loop works at all; (3) a stub IPID-less local connection is wired so Plan E can later drop the real IPID client into the same seam.

**THIS IS A THROWAWAY SPIKE (spec amendment R1).** Plan A is an independent, disposable spike. It does NOT create or own the canonical `web/`, `shell/`, or `backend/home_player/capabilities.py` artifacts — those belong to Plans B/C/D/E. ALL spike code lives under a dedicated `spike/` directory (`spike/web-min/` and `spike/shell-min/`) and is **deleted before Plan C/D land**. The backend is NOT modified to gate capabilities canonically; the spike simply sends the `X-Client-Capabilities` header and the backend ignores it (a clearly-marked TEMPORARY inline demo gate in `main.py` is the fallback, reverted in the plan's final task). For video, the spike points `<video>` at a real Jellyfin stream URL directly (documented); the canonical `/stream/{provider_id}/{path}` endpoint is Plan B's job.

**Architecture:** Three layers as in the design spec, but Plan A only builds throwaway minimal versions under `spike/`. A `spike/web-min/` minimal Leptos CSR crate renders titles and plays video. A `spike/shell-min/` minimal Tauri 2 project hosts the web build fullscreen on Linux/WebKitGTK and injects the stub bridge. The backend is left untouched (header ignored) except possibly a clearly-marked TEMPORARY inline demo gate that is reverted before the plan ends. Everything here is explicitly marked SPIKE/DISPOSABLE; nothing in this plan is consumed by a later plan.

**Tech Stack:** Python 3.13 / FastAPI (backend, managed with `uv`, pytest `asyncio_mode="auto"`); Rust nightly → `wasm32-unknown-unknown` with Leptos 0.6 + Trunk (web); Rust + Tauri 2 (shell, desktop-linux WebKitGTK target); hls.js via wasm-bindgen JS interop; Jellyfin HLS/direct streams.

## Global Constraints (verbatim values — do not deviate)

- **Repo layout** (create ONLY under `spike/`; never touch `containment/`, and never create the canonical `web/`/`shell/` or `backend/home_player/capabilities.py`):
  - `backend/` — existing FastAPI service. **NOT modified canonically** by this plan: the spike sends the header and the backend ignores it. If a demo gate is unavoidable it is a clearly-marked TEMPORARY inline block in `main.py`, reverted in the final task. Run tests **from the `backend/` directory** with `uv run pytest`.
  - `spike/web-min/` — NEW throwaway minimal Leptos CSR crate (Rust → WASM, built with Trunk, target `wasm32-unknown-unknown`). DISPOSABLE — deleted before Plan C/D. NOT the canonical `web/`.
  - `spike/shell-min/` — NEW throwaway minimal Tauri 2 project (`spike/shell-min/src-tauri`). Targets desktop-linux (WebKitGTK). Hosts `spike/web-min/` build output. DISPOSABLE — deleted before Plan C/D. NOT the canonical `shell/`.
  - `web/`, `shell/`, `backend/home_player/capabilities.py` — CANONICAL artifacts owned by Plans B/C/D/E. **DO NOT create or edit in this plan.**
  - `containment/` — LEGACY QML. **DO NOT modify or build.** Reference only.
  - `systemd/` — user services.
- **Capability vocabulary (exact strings, fixed — spec amendment R5):** `"play_video"`, `"exec"`, `"dbus"`, `"moonlight"`, `"details"`. (`"details"` is universally supported — every client is treated as having it; it just opens the in-UI detail overlay.) Plan A only exercises `"play_video"`; the full vocabulary and its resolution are owned by Plan B.
- **Capability transport:** HTTP header `X-Client-Capabilities` = comma-separated subset of the vocabulary, sent on `GET /rows`. In the spike the backend **ignores** this header (canonical parsing/resolution is Plan B). Plan A only verifies the header is sent and reaches the backend.
- **Bridge global surface (web UI ↔ native shell — the only platform-specific seam, owned canonically by Plan D per spec amendment R2):** the spike shell injects a throwaway `window.__HOMEPLAYER_BRIDGE__` mirroring the canonical shape (Plan D's `dyn Bridge` with JSON field `type` / Rust `r#type`):
  - `capabilities(): string[]` — subset of the vocabulary this host supports.
  - `launch(action: {type:string, value:string}): Promise<void>` — execute a NON-video action; rejects if unsupported.
  - `pickGpuProfile(gameId: string): Promise<string|null>` — open native picker; resolves chosen profile id or null.
  - Input: shell calls `window.__HOMEPLAYER_INPUT__(evt)` where `evt = { dir: "up"|"down"|"left"|"right"|"select"|"back"|"info", source: "gamepad"|"cec"|"key" }` (the `dir` vocabulary including `"info"` is spec amendment R7; canonical owner is Plan D).
  - In a plain browser (no Tauri) a stub bridge is present advertising only `["play_video"]`; `launch()` rejects; `pickGpuProfile()` resolves null.
  - This spike surface is throwaway; the canonical Rust `Bridge` trait + injected `window.__HOMEPLAYER_BRIDGE__` are defined by Plan D (`shell/src-tauri/src/bridge.rs`).
- **Backend bind:** uses existing config key `backend.host` (default `127.0.0.1`, port `9600`). No `0.0.0.0` default.
- **Toolchain floors:** Rust nightly (already installed: `rustc 1.98.0-nightly`), `wasm32-unknown-unknown` target (already installed), `trunk` (already installed), Tauri CLI 2.x, hls.js 1.5.x (pinned via CDN tag in `index.html`).
- **Commit conventions:** backend commits use `fix(...)` / `feat(...)`; web commits use `feat(web)`; shell commits use `feat(shell)`. Conventional-commit format. Commit after every green test.
- **SPIKE marker:** every new file created in this plan starts with a comment line `// SPIKE (Plan A walking skeleton): DISPOSABLE — deleted before Plan C/D land.` (Rust/JS) or `# SPIKE ...` (Python/TOML). Nothing in this plan is consumed by a later plan.

## Dependencies

**(Spec amendment R8 — authoritative.)** Plan A is an **independent throwaway spike**. It **blocks nothing** and is **not a prerequisite for B, C, D, or E**. The authoritative graph is: `A` independent (blocks nothing); `B` backend foundation (no sibling deps); `C` depends on `B`; `D` depends on `B` and `C`; `E` depends on `B`, `C`, and `D`.

Plan A does NOT own or hand any artifact to a sibling plan. Everything it produces lives under `spike/` and is **deleted before Plan C/D land**. The canonical equivalents are built independently by the later plans:

- **Plan B (backend)** owns the canonical `backend/home_player/capabilities.py` (vocabulary incl. `"details"` + parse), the full ordered `ActionCandidate` resolution on `/rows`, and the new streaming endpoint `GET /stream/{provider_id}/{path}` (range-aware passthrough) that produces real `play_video` URLs. Plan A does NOT create any of these; it only sends the header (ignored) and points the spike `<video>` at a real Jellyfin stream URL directly.
- **Plan C (web UI)** owns the canonical `web/` Leptos crate: full Netflix-style rows/hero/cards/detail-overlay and spatial-nav, and re-fetching `GET /rows` with its own `X-Client-Capabilities` on a `{type:"rows_updated"}` WebSocket signal (R6). Plan A's `spike/web-min/` is thrown away, not reused.
- **Plan D (shell bridge)** owns the canonical `shell/` Tauri project and the Rust `Bridge` trait (`shell/src-tauri/src/bridge.rs`, R2), the IPID seam (`shell/src-tauri/src/ipid.rs`, R3), and the real injected `window.__HOMEPLAYER_BRIDGE__` / `window.__HOMEPLAYER_INPUT__` (incl. `dir:"info"`, R7). Plan A's `spike/shell-min/` stub bridge is thrown away, not reused.
- **Plan E (IPID)** wires the real `ipid-ipc` transport into Plan D's seam and backend identity trust. Plan A only proves an IPID-less direct-`localhost` connection works for the spike.

What this plan **produces**: a recorded WebKitGTK HW-decode finding written into the spec risk notes (the PRIMARY de-risking output), and disposable `spike/` artifacts that are deleted before Plan C/D land. It hands **no frozen contract** to any sibling.

---

## Task 1 — Backend: leave the canonical backend untouched; confirm the header is simply ignored

**(Spec amendment R1.)** Plan A does NOT create `backend/home_player/capabilities.py`, does NOT add capability parsing, and does NOT rewrite the `/rows` handler — those are canonical artifacts owned by Plan B. The spike merely *sends* the `X-Client-Capabilities` header; the backend ignores it. This task just verifies that the existing backend serves rows and tolerates an unknown header, so the spike's web client can fetch against it unchanged.

**Files:**
- No backend source files created or modified.
- (Optional, only if a demo gate proves necessary — see Task 2.)

**Interfaces:**
- Consumes: the existing `GET /rows` endpoint as-is.
- Produces: nothing canonical.

**Steps:**

- [ ] Confirm the existing backend ignores an unknown request header (no code change). Start the backend:
  ```
  cd backend && uv run home-player-backend
  ```
- [ ] In another shell, send the header and confirm rows still return 200 and the header is ignored (no filtering):
  ```
  curl -s -o /dev/null -w "%{http_code}\n" -H "X-Client-Capabilities: play_video" http://127.0.0.1:9600/rows
  ```
  Expected: `200`. (FastAPI ignores unknown headers; no parsing exists.)
- [ ] Confirm the canonical capability module is NOT present (Plan B owns it):
  ```
  test ! -e backend/home_player/capabilities.py && echo "absent (correct)"
  ```
  Expected: `absent (correct)`.
- [ ] No commit (no source change). Proceed to Task 2.

---

## Task 2 — (OPTIONAL) Backend: clearly-marked TEMPORARY inline demo gate — reverted before the plan ends

**(Spec amendment R1.)** PREFERRED PATH: skip this task entirely — the spike sends the header and the backend ignores it (Task 1). Only if the spike demo genuinely needs to *show* capability gating do you add a clearly-marked TEMPORARY inline block in `main.py`. It must NOT import or create `capabilities.py`, must NOT touch the real ordered-candidate resolution (Plan B owns that), and MUST be reverted in the plan's final task (Task 11). This is throwaway demo glue, not a contract.

**Files:**
- Modify (TEMPORARY, reverted in Task 11): `backend/home_player/main.py`

**Interfaces:**
- Produces: nothing canonical. A temporary inline drop of `action.type == "url"` items when the header lacks `play_video`, used only for the live demo, removed before the plan completes.

**Steps:**

- [ ] ONLY IF NEEDED: in `backend/home_player/main.py`, inside the existing `get_rows` handler, add a clearly-marked TEMPORARY inline block. Add `Request` to the FastAPI import (`from fastapi import ..., Request, ...`) and read the header inline (no new module):
  ```python
      @app.get("/rows")
      async def get_rows(request: Request):
          rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
          # >>> TEMPORARY SPIKE DEMO GATE (Plan A) — REVERT IN TASK 11 <<<
          # Plan A does NOT own capability resolution; this inline block only
          # exists so the spike can demo gating. Plan B builds the real
          # ActionCandidate resolution in backend/home_player/capabilities.py.
          caps_header = request.headers.get("X-Client-Capabilities")
          if caps_header is not None and "play_video" not in {
              p.strip() for p in caps_header.split(",")
          }:
              rows = [
                  r.model_copy(
                      update={
                          "items": [i for i in r.items if i.action.type != "url"]
                      }
                  )
                  for r in rows
              ]
              rows = [r for r in rows if r.items]
          # >>> END TEMPORARY SPIKE DEMO GATE <<<
          return [row.model_dump() for row in rows]
  ```
- [ ] Manually confirm the demo gate (no automated test — this is throwaway): with the backend running, `curl -s -H "X-Client-Capabilities: exec" http://127.0.0.1:9600/rows` returns fewer/empty rows than with `play_video`.
- [ ] If you added this block, DO NOT commit it as a feature. Either leave it uncommitted in the working tree for the live demo, or commit with a clearly-temporary message and revert in Task 11:
  ```
  git add backend/home_player/main.py
  git commit -m "chore(spike): TEMPORARY X-Client-Capabilities demo gate (reverted in Task 11)"
  ```

---

## Task 3 — Spike video source: use a real Jellyfin stream URL directly (canonical /stream is Plan B)

**(Spec amendments R1 + R4.)** Plan A does NOT modify `backend/home_player/providers/jellyfin.py` and does NOT add the canonical streaming endpoint. The canonical `GET /stream/{provider_id}/{path}` (range-aware streaming passthrough, no size cap) is **Plan B's** job; that is what produces real `play_video` URLs in production. For the spike, point `<video>` at a **real Jellyfin stream URL directly** (documented), bypassing the backend entirely for the media bytes.

**Files:**
- No backend source files created or modified.
- The spike video URL is supplied at runtime to `spike/web-min/` (see Tasks 5/7/9), not hard-coded into any canonical provider.

**Interfaces:**
- Produces: nothing canonical.
- Documents: a real direct Jellyfin stream URL of the form `http://<jellyfin-host>/Videos/{id}/master.m3u8?MediaSourceId={id}&api_key=<token>` used ONLY by the spike. Note explicitly in the spike notes (Task 9) that this is a direct-to-Jellyfin shortcut and that the canonical path routes through Plan B's `/stream/{provider_id}/{path}` inside the IPID identity boundary (R4).

**Steps:**

- [ ] Obtain a real Jellyfin HLS master URL for one item from the configured server (use the existing config in `~/.config/home-player/config.yaml`):
  ```
  curl -s "http://<jellyfin-host>/Videos/<item-id>/master.m3u8?MediaSourceId=<item-id>&api_key=<token>" -o /dev/null -w "%{http_code}\n"
  ```
  Expected: `200` (a playable HLS master playlist). Record this URL for the spike player.
- [ ] Confirm NO canonical backend file was changed for video:
  ```
  git status --porcelain backend/home_player/providers/jellyfin.py
  ```
  Expected: empty output (untouched).
- [ ] No commit (no source change). The URL is fed to the spike web client in Task 7 and exercised in the Task 9 spike.

> NOTE (R4): the canonical image proxy `/proxy/{provider_id}/{path}` buffers and 20 MB-caps responses — for images only, never video. Video bytes go through Plan B's separate `GET /stream/{provider_id}/{path}` (range-aware, streamed, no cap) inside the IPID boundary. Plan A neither builds nor exercises `/stream`; it streams direct-from-Jellyfin for the spike and documents that as a deliberate shortcut.

---

## Task 4 — Spike web: scaffold the throwaway minimal Leptos crate (Trunk → WASM)

**Files:**
- Create: `spike/web-min/Cargo.toml`
- Create: `spike/web-min/rust-toolchain.toml`
- Create: `spike/web-min/Trunk.toml`
- Create: `spike/web-min/index.html`
- Create: `spike/web-min/src/main.rs`
- Create: `spike/web-min/.gitignore`

**Interfaces:**
- Produces: a Trunk-buildable minimal Leptos CSR app mounting `<App/>` into `<body>`; `spike/web-min/dist/` build output consumed by `spike/shell-min/`. DISPOSABLE — NOT the canonical `web/` (Plan C owns that).

**Steps:**

- [ ] Create `spike/web-min/.gitignore`:
  ```
  /dist
  /target
  ```
- [ ] Create `spike/web-min/rust-toolchain.toml`:
  ```toml
  [toolchain]
  channel = "nightly"
  targets = ["wasm32-unknown-unknown"]
  ```
- [ ] Create `spike/web-min/Cargo.toml`:
  ```toml
  # SPIKE (Plan A walking skeleton): DISPOSABLE minimal Leptos CSR crate.
  # Deleted before Plan C/D land. NOT the canonical web/ crate (Plan C owns that).
  [package]
  name = "home-player-web-spike"
  version = "0.1.0"
  edition = "2021"

  [dependencies]
  leptos = { version = "0.6", features = ["csr"] }
  wasm-bindgen = "0.2"
  wasm-bindgen-futures = "0.4"
  serde = { version = "1", features = ["derive"] }
  serde_json = "1"
  gloo-net = { version = "0.6", features = ["http"] }
  web-sys = { version = "0.3", features = ["console"] }

  [profile.release]
  opt-level = "z"
  lto = true
  ```
- [ ] Create `spike/web-min/Trunk.toml`:
  ```toml
  [build]
  target = "index.html"

  [serve]
  address = "127.0.0.1"
  port = 8080
  ```
- [ ] Create `spike/web-min/index.html`:
  ```html
  <!DOCTYPE html>
  <!-- SPIKE (Plan A walking skeleton): DISPOSABLE — deleted before Plan C/D. -->
  <html>
    <head>
      <meta charset="utf-8" />
      <meta name="viewport" content="width=device-width, initial-scale=1" />
      <title>Home Player</title>
      <link data-trunk rel="rust" />
      <script src="https://cdn.jsdelivr.net/npm/hls.js@1.5.13/dist/hls.min.js"></script>
      <style>
        body { background:#111; color:#eee; font-family:sans-serif; margin:0; padding:24px; }
        .row-title { font-size:1.4rem; margin:16px 0 8px; }
        .item { padding:8px 12px; cursor:pointer; border-radius:6px; }
        .item:hover, .item.focused { background:#2a6; color:#fff; }
        video { width:100%; max-height:70vh; background:#000; margin-top:16px; }
      </style>
    </head>
    <body></body>
  </html>
  ```
- [ ] Create `spike/web-min/src/main.rs` (compiles, renders a placeholder; real components arrive in later tasks):
  ```rust
  // SPIKE (Plan A walking skeleton): DISPOSABLE minimal title-list + single video.
  // Deleted before Plan C/D land. The canonical homescreen is Plan C's web/ crate.
  use leptos::*;

  fn main() {
      console_error_panic_hook_noop();
      leptos::mount_to_body(|| view! { <App/> });
  }

  fn console_error_panic_hook_noop() {}

  #[component]
  fn App() -> impl IntoView {
      view! { <h1>"Home Player — walking skeleton"</h1> }
  }
  ```
- [ ] Build with Trunk and expect SUCCESS (this is the "does the toolchain work" gate):
  ```
  cd spike/web-min && trunk build
  ```
  Expected: `... compiling ...` then `Compiling home-player-web-spike` and a final line like `success ... dist`. A `spike/web-min/dist/index.html` exists afterward:
  ```
  ls spike/web-min/dist
  ```
  Expected: `index.html` plus `home-player-web-spike-*.js` and `home-player-web-spike-*_bg.wasm`.
- [ ] Commit:
  ```
  git add spike/web-min/Cargo.toml spike/web-min/rust-toolchain.toml spike/web-min/Trunk.toml spike/web-min/index.html spike/web-min/src/main.rs spike/web-min/.gitignore
  git commit -m "chore(spike): scaffold throwaway Leptos crate building to WASM via Trunk"
  ```

---

## Task 5 — Spike web: DTO types + `fetch_rows` API client sending `X-Client-Capabilities`

**Files:**
- Create: `spike/web-min/src/api.rs`
- Modify: `spike/web-min/src/main.rs`

**Interfaces:**
- Produces (DISPOSABLE — NOT frozen for any sibling; Plan C owns the canonical `web/src/api.rs`): `spike/web-min/src/api.rs`
  - `pub const BACKEND_BASE_URL: &str = "http://127.0.0.1:9600";`
  - `pub struct RowDto { pub id: String, pub title: String, pub items: Vec<ItemDto> }`
  - `pub struct ItemDto { pub id: String, pub title: String, pub action: ActionDto }`
  - `pub struct ActionDto { pub type_: String, pub value: String }` — JSON field name is `"type"` everywhere (serde-renamed; matches the canonical R2/R5 `type` field).
  - `pub async fn fetch_rows(caps: &[&str]) -> Result<Vec<RowDto>, String>` — issues `GET {BACKEND_BASE_URL}/rows` with header `X-Client-Capabilities` = `caps.join(",")` (the backend ignores it; this just proves the header is sent over the wire).

**Steps:**

- [ ] Create `spike/web-min/src/api.rs`:
  ```rust
  // SPIKE (Plan A walking skeleton): DISPOSABLE minimal DTOs (id/title/action only).
  // Deleted before Plan C/D land. The canonical api.rs (with full item fields and
  // the WebSocket rows_updated refetch in R6) is Plan C's web/src/api.rs.
  use gloo_net::http::Request;
  use serde::Deserialize;

  pub const BACKEND_BASE_URL: &str = "http://127.0.0.1:9600";

  #[derive(Debug, Clone, Deserialize, PartialEq)]
  pub struct ActionDto {
      #[serde(rename = "type")]
      pub type_: String,
      pub value: String,
  }

  #[derive(Debug, Clone, Deserialize, PartialEq)]
  pub struct ItemDto {
      pub id: String,
      pub title: String,
      pub action: ActionDto,
  }

  #[derive(Debug, Clone, Deserialize, PartialEq)]
  pub struct RowDto {
      pub id: String,
      pub title: String,
      #[serde(default)]
      pub items: Vec<ItemDto>,
  }

  pub async fn fetch_rows(caps: &[&str]) -> Result<Vec<RowDto>, String> {
      let url = format!("{BACKEND_BASE_URL}/rows");
      let resp = Request::get(&url)
          .header("X-Client-Capabilities", &caps.join(","))
          .send()
          .await
          .map_err(|e| format!("request failed: {e}"))?;
      if !resp.ok() {
          return Err(format!("backend returned {}", resp.status()));
      }
      resp.json::<Vec<RowDto>>()
          .await
          .map_err(|e| format!("decode failed: {e}"))
  }

  /// Resolve a backend-relative path (e.g. an action value starting with "/")
  /// into an absolute URL the browser/webview can load.
  pub fn resolve_url(value: &str) -> String {
      if value.starts_with("http://") || value.starts_with("https://") {
          value.to_string()
      } else {
          format!("{BACKEND_BASE_URL}{value}")
      }
  }
  ```
- [ ] Wire the module into `spike/web-min/src/main.rs` by adding at the top (below the SPIKE comment, above `use leptos::*;`):
  ```rust
  mod api;
  ```
- [ ] Build to prove it compiles (DTOs/serde derive resolve under wasm):
  ```
  cd spike/web-min && trunk build
  ```
  Expected: `success` (a `dead_code`/`unused` warning for `resolve_url`/`fetch_rows` is fine — they are used next task).
- [ ] Commit:
  ```
  git add spike/web-min/src/api.rs spike/web-min/src/main.rs
  git commit -m "chore(spike): add row DTOs and fetch_rows client sending X-Client-Capabilities"
  ```

---

## Task 6 — Spike web: hls.js interop module (`attach_hls`)

**Files:**
- Create: `spike/web-min/src/player.rs`
- Modify: `spike/web-min/src/main.rs`

**Interfaces:**
- Produces (DISPOSABLE — NOT consumed by any sibling): `spike/web-min/src/player.rs::pub fn attach_hls(video_id: &str, src: &str)` — looks up the `<video>` element by id; if the browser natively plays HLS (Safari/WebKit `canPlayType('application/vnd.apple.mpegurl')`) sets `video.src` directly; otherwise uses the global `window.Hls` (hls.js from `index.html`) to attach the source. Direct (non-`.m3u8`) URLs are set as `video.src` regardless. Plan C builds the canonical player component.

**Steps:**

- [ ] Create `spike/web-min/src/player.rs`:
  ```rust
  // SPIKE (Plan A walking skeleton): DISPOSABLE single-video HLS attach.
  // Deleted before Plan C/D land. Plan C builds the canonical player component.
  use wasm_bindgen::prelude::*;
  use wasm_bindgen::JsCast;

  #[wasm_bindgen(inline_js = r#"
  export function __hp_attach_hls(videoId, src) {
      const video = document.getElementById(videoId);
      if (!video) { console.error("attach_hls: no element", videoId); return; }
      const isHls = src.includes(".m3u8");
      const canNative = video.canPlayType("application/vnd.apple.mpegurl") !== "";
      if (!isHls || canNative) {
          video.src = src;
          video.play().catch(e => console.error("play failed", e));
          return;
      }
      if (window.Hls && window.Hls.isSupported()) {
          const hls = new window.Hls();
          hls.loadSource(src);
          hls.attachMedia(video);
          hls.on(window.Hls.Events.MANIFEST_PARSED, () => {
              video.play().catch(e => console.error("play failed", e));
          });
          video.__hp_hls = hls;
      } else {
          console.error("attach_hls: no HLS support and not native");
      }
  }
  "#)]
  extern "C" {
      #[wasm_bindgen(js_name = __hp_attach_hls)]
      fn js_attach_hls(video_id: &str, src: &str);
  }

  pub fn attach_hls(video_id: &str, src: &str) {
      // JsCast import kept so future element-typed helpers compile.
      let _ = JsValue::from_str(video_id).dyn_into::<JsValue>();
      js_attach_hls(video_id, src);
  }
  ```
- [ ] Add the module to `spike/web-min/src/main.rs` (below `mod api;`):
  ```rust
  mod player;
  ```
- [ ] Build:
  ```
  cd spike/web-min && trunk build
  ```
  Expected: `success` (unused-warning for `attach_hls` acceptable until next task).
- [ ] Commit:
  ```
  git add spike/web-min/src/player.rs spike/web-min/src/main.rs
  git commit -m "chore(spike): add hls.js interop attach_hls for HLS/direct playback"
  ```

---

## Task 7 — Spike web: render the flat title list and play the selected item

This is the visible deliverable: fetch rows on mount, render every item title as a clickable line, and on click swap to a `<video>` and call `attach_hls`. For the spike, the played source is the real direct Jellyfin stream URL from Task 3 (the backend `/stream` endpoint is Plan B).

**Files:**
- Modify: `spike/web-min/src/main.rs`

**Interfaces:**
- Consumes: `api::{fetch_rows, resolve_url, RowDto, ItemDto}`, `player::attach_hls`.
- Capabilities sent: `["play_video"]` (the spike advertises only video; the backend ignores the header — see Task 1).

**Steps:**

- [ ] Replace the whole `App` component (and the `console_error_panic_hook_noop` placeholder) in `spike/web-min/src/main.rs`. The file becomes:
  ```rust
  // SPIKE (Plan A walking skeleton): DISPOSABLE minimal title-list + single video.
  // Deleted before Plan C/D land. Plan C builds the canonical homescreen.
  mod api;
  mod player;

  use leptos::*;

  use api::{fetch_rows, resolve_url, ItemDto, RowDto};

  fn main() {
      leptos::mount_to_body(|| view! { <App/> });
  }

  #[component]
  fn App() -> impl IntoView {
      // Selected playable source URL (None => show the list).
      let (selected, set_selected) = create_signal::<Option<String>>(None);

      let rows = create_resource(
          || (),
          |_| async move {
              // Plan A web build advertises only play_video; the shell overrides.
              fetch_rows(&["play_video"]).await
          },
      );

      view! {
          <h1>"Home Player — walking skeleton"</h1>
          {move || match selected.get() {
              Some(src) => view! {
                  <div>
                      <button on:click=move |_| set_selected.set(None)>"Back"</button>
                      <video id="hp-video" controls autoplay></video>
                      {
                          let src = src.clone();
                          // Attach after the <video> is in the DOM.
                          request_animation_frame(move || player::attach_hls("hp-video", &src));
                          view! { <></> }
                      }
                  </div>
              }.into_any(),
              None => view! {
                  <div>
                      {move || match rows.get() {
                          None => view! { <p>"Loading..."</p> }.into_any(),
                          Some(Err(e)) => view! { <p>{format!("Error: {e}")}</p> }.into_any(),
                          Some(Ok(rows)) => view! {
                              <RowList rows=rows set_selected=set_selected/>
                          }.into_any(),
                      }}
                  </div>
              }.into_any(),
          }}
      }
  }

  #[component]
  fn RowList(rows: Vec<RowDto>, set_selected: WriteSignal<Option<String>>) -> impl IntoView {
      view! {
          <For
              each=move || rows.clone()
              key=|row| row.id.clone()
              children=move |row| {
                  view! {
                      <div class="row-title">{row.title.clone()}</div>
                      <ItemList items=row.items set_selected=set_selected/>
                  }
              }
          />
      }
  }

  #[component]
  fn ItemList(items: Vec<ItemDto>, set_selected: WriteSignal<Option<String>>) -> impl IntoView {
      view! {
          <For
              each=move || items.clone()
              key=|item| item.id.clone()
              children=move |item| {
                  let value = item.action.value.clone();
                  let is_video = item.action.type_ == "url";
                  let title = item.title.clone();
                  view! {
                      <div
                          class="item"
                          on:click=move |_| {
                              if is_video {
                                  set_selected.set(Some(resolve_url(&value)));
                              }
                          }
                      >{title}</div>
                  }
              }
          />
      }
  }
  ```
  > `request_animation_frame` is re-exported by `leptos`. If the import is missing in your leptos version, add `use leptos::leptos_dom::helpers::request_animation_frame;`.
  > SPIKE NOTE (R4): for the spike the played source is a real **direct Jellyfin** stream URL (Task 3), not a backend `/stream/...` URL. If the item's `action.value` is the legacy `jellyfin://play/{id}` (unchanged backend — Plan A does not modify the provider), substitute the direct Jellyfin URL from Task 3 in `resolve_url`/click handling for the spike demo, or drive playback from the hard-coded spike URL. The canonical `/stream` path is Plan B.
- [ ] Build:
  ```
  cd spike/web-min && trunk build
  ```
  Expected: `success`. No errors.
- [ ] Manual smoke check against a running backend (informal — the formal HW-decode spike is Task 9). Start the backend, then serve the spike web app:
  ```
  cd backend && uv run home-player-backend &
  cd spike/web-min && trunk serve
  ```
  Open `http://127.0.0.1:8080` in a desktop browser. Expected: row titles + item titles render; clicking a Jellyfin item shows a `<video>` that begins playing from the direct Jellyfin URL (Chromium uses hls.js; this just proves the loop, not HW decode). Stop both when done.
- [ ] Commit:
  ```
  git add spike/web-min/src/main.rs
  git commit -m "chore(spike): render flat title list and play selected item via attach_hls"
  ```

---

## Task 8 — Spike shell: throwaway Tauri 2 Linux kiosk hosting `spike/web-min/dist`, injecting a stub bridge

**Files:**
- Create: `spike/shell-min/src-tauri/Cargo.toml`
- Create: `spike/shell-min/src-tauri/tauri.conf.json`
- Create: `spike/shell-min/src-tauri/build.rs`
- Create: `spike/shell-min/src-tauri/src/main.rs`
- Create: `spike/shell-min/src-tauri/capabilities/default.json`
- Create: `spike/shell-min/.gitignore`
- Create: `spike/shell-min/bridge-stub.js`

**Interfaces:**
- Produces (DISPOSABLE — NOT consumed by any sibling): a throwaway injected `window.__HOMEPLAYER_BRIDGE__` surface and the `window.__HOMEPLAYER_INPUT__` entry point. The stub advertises `["play_video"]`, `launch` rejects, `pickGpuProfile` resolves null. The JSON action field name is `type` (mirrors the canonical R2 `Action { r#type }`). The canonical Rust `Bridge` trait + injected bridge are Plan D's (`shell/src-tauri/src/bridge.rs`); this spike surface is thrown away.
- Marks (for awareness only): an `// IPID seam` comment in `main.rs` where Plan D's `ipid.rs`/`ipid-ipc` transport (R3) lands; the spike connects directly to `127.0.0.1:9600`. Plan A hands nothing to Plan E.

**Steps:**

- [ ] Create `spike/shell-min/.gitignore`:
  ```
  /src-tauri/target
  /src-tauri/gen
  ```
- [ ] Create `spike/shell-min/bridge-stub.js` (throwaway JS surface mirroring the canonical R2 shape; Plan D builds the real one):
  ```js
  // SPIKE (Plan A walking skeleton): DISPOSABLE stub bridge advertising only
  // play_video. Deleted before Plan C/D land. The canonical Rust Bridge trait
  // (shell/src-tauri/src/bridge.rs) and injected bridge are Plan D's (R2).
  (function () {
    if (window.__HOMEPLAYER_BRIDGE__) return;
    window.__HOMEPLAYER_BRIDGE__ = {
      capabilities: function () { return ["play_video"]; },
      // action = { type: string, value: string } — JSON field "type" matches
      // the canonical Action { r#type } in Plan D's bridge.rs (R2).
      launch: function (_action) {
        return Promise.reject(new Error("launch unsupported by stub bridge"));
      },
      pickGpuProfile: function (_gameId) {
        return Promise.resolve(null);
      },
    };
    // window.__HOMEPLAYER_INPUT__(evt) is registered by the canonical web UI.
    // Plan D's shell calls it with gamepad/CEC events; evt.dir vocabulary is
    // up|down|left|right|select|back|info (R7).
  })();
  ```
- [ ] Create `spike/shell-min/src-tauri/Cargo.toml`:
  ```toml
  # SPIKE (Plan A walking skeleton): DISPOSABLE minimal Tauri kiosk.
  # Deleted before Plan C/D land. The canonical shell/ (with the Rust Bridge
  # trait R2 and the ipid-ipc transport R3) is Plan D/E's.
  [package]
  name = "home-player-shell-spike"
  version = "0.1.0"
  edition = "2021"

  [build-dependencies]
  tauri-build = { version = "2", features = [] }

  [dependencies]
  tauri = { version = "2", features = [] }
  serde = { version = "1", features = ["derive"] }
  serde_json = "1"

  [features]
  custom-protocol = ["tauri/custom-protocol"]
  ```
- [ ] Create `spike/shell-min/src-tauri/build.rs`:
  ```rust
  fn main() {
      tauri_build::build();
  }
  ```
- [ ] Create `spike/shell-min/src-tauri/tauri.conf.json` (fullscreen kiosk; `frontendDist` points at the spike Trunk output, injecting the stub bridge before the app loads):
  ```json
  {
    "$schema": "https://schema.tauri.app/config/2",
    "productName": "home-player-shell-spike",
    "version": "0.1.0",
    "identifier": "dev.homeplayer.shell.spike",
    "build": {
      "frontendDist": "../../web-min/dist",
      "beforeBuildCommand": "cd ../../web-min && trunk build"
    },
    "app": {
      "withGlobalTauri": true,
      "windows": [
        {
          "label": "main",
          "title": "Home Player",
          "fullscreen": true,
          "decorations": false
        }
      ],
      "security": {
        "csp": null
      }
    }
  }
  ```
  > NOTE: bundling configuration is intentionally omitted for the spike. Run via `tauri dev`, not packaged installers.
- [ ] Create `spike/shell-min/src-tauri/capabilities/default.json`:
  ```json
  {
    "$schema": "https://schema.tauri.app/config/2",
    "identifier": "default",
    "description": "Spike kiosk window permissions (disposable).",
    "windows": ["main"],
    "permissions": ["core:default"]
  }
  ```
- [ ] Create `spike/shell-min/src-tauri/src/main.rs`. It injects `bridge-stub.js` into every page on load and connects directly to the backend (IPID seam noted for Plan D):
  ```rust
  // SPIKE (Plan A walking skeleton): DISPOSABLE fullscreen kiosk that hosts
  // spike/web-min/dist and injects the stub bridge. Deleted before Plan C/D land.
  // The canonical shell (Rust Bridge trait R2, ipid-ipc transport R3) is Plan D/E.
  #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

  use tauri::Manager;

  const BRIDGE_STUB: &str = include_str!("../../bridge-stub.js");

  fn main() {
      // IPID seam (Plan D owns shell/src-tauri/src/ipid.rs with the IpidTransport
      // trait + ipid-ipc real impl, R3): the spike connects the webview directly
      // to the backend at 127.0.0.1:9600 (see spike/web-min/src/api.rs
      // BACKEND_BASE_URL). Plan E wires the real transport; the spike is thrown away.
      tauri::Builder::default()
          .setup(|app| {
              let window = app.get_webview_window("main").expect("main window");
              // Inject the stub bridge into every page navigation/load.
              window
                  .eval(BRIDGE_STUB)
                  .expect("inject stub bridge");
              Ok(())
          })
          .run(tauri::generate_context!())
          .expect("error while running tauri application");
  }
  ```
  > `window.eval` runs after load; for the spike that is sufficient because the web UI reads `window.__HOMEPLAYER_BRIDGE__` lazily (on user action), not at module init. Plan D moves injection to an initialization script for earlier availability.
- [ ] Verify the Tauri CLI is available; install if missing:
  ```
  cargo tauri --version || cargo install tauri-cli --version "^2"
  ```
  Expected: prints `tauri-cli 2.x` (install step only on first run).
- [ ] Build the spike shell (compiles Rust + runs `beforeBuildCommand` to build the spike web app):
  ```
  cd spike/shell-min/src-tauri && cargo build
  ```
  Expected: `Finished` with no errors. (This proves the Tauri project compiles against WebKitGTK system libs. If `webkit2gtk`/`libsoup` dev packages are missing the linker error names them — install them and re-run; document which were needed in the Task 9 spike notes.)
- [ ] Commit:
  ```
  git add spike/shell-min/.gitignore spike/shell-min/bridge-stub.js spike/shell-min/src-tauri/Cargo.toml spike/shell-min/src-tauri/build.rs spike/shell-min/src-tauri/tauri.conf.json spike/shell-min/src-tauri/capabilities/default.json spike/shell-min/src-tauri/src/main.rs
  git commit -m "chore(spike): Tauri 2 Linux kiosk hosting spike/web-min/dist with stub bridge"
  ```

---

## Task 9 — RISK SPIKE: confirm WebKitGTK hardware-accelerated video decode (PRIMARY risk)

This task produces no code — it is the explicit measurement the spec mandates, plus a documented fallback note. It validates Risk 1 (HW decode), Risk 2 (the backend→web→shell loop end to end), and Risk 3 (the IPID-less local connection).

**Files:**
- Create: `docs/superpowers/spikes/2026-06-24-webkitgtk-hw-decode.md` (the recorded result)

**Interfaces:** none (validation only).

**Steps:**

- [ ] Ensure a real Jellyfin server is reachable and the backend config (`~/.config/home-player/config.yaml`) has a working `jellyfin` provider (url, api_token, user_id). Start the backend:
  ```
  cd backend && uv run home-player-backend
  ```
  Confirm rows are served (the backend ignores the header — Plan A does not gate canonically):
  ```
  curl -s -H "X-Client-Capabilities: play_video" http://127.0.0.1:9600/rows | head -c 400
  ```
  Expected: a JSON array containing at least one row with items. The spike plays a **direct Jellyfin** stream URL (Task 3, R4), not a backend `/stream/...` URL — confirm the direct URL returns `200` per Task 3.
- [ ] Launch the spike kiosk on the **target TV hardware** (or the closest available WebKitGTK box). With the GPU decode environment variable that WebKitGTK honors:
  ```
  cd spike/shell-min/src-tauri && WEBKIT_FORCE_COMPOSITING_MODE=1 cargo tauri dev
  ```
  Expected: a fullscreen window shows the row/item titles (proves backend→web→shell loop + IPID-less local connection, Risks 2 & 3).
- [ ] Start a GPU decode monitor in a second terminal BEFORE selecting an item:
  - Intel: `sudo intel_gpu_top` (watch the `Video`/`VideoEnhance` engine % rows).
  - NVIDIA: `nvidia-smi dmon -s u` (watch the `dec` column).
  - AMD: `radeontop` or `sudo cat /sys/kernel/debug/dri/0/...` VCN counters.
- [ ] In the kiosk, click a Jellyfin item to start playback. Observe the monitor while the video plays for ~60s.
- [ ] Record the result in `docs/superpowers/spikes/2026-06-24-webkitgtk-hw-decode.md` using this template (fill in real numbers):
  ```markdown
  # Spike: WebKitGTK HW video decode (Plan A, Risk 1)

  Date: 2026-06-24
  Hardware: <CPU/GPU model, distro, kernel>
  WebKitGTK version: <webkit2gtk-4.1 package version>
  Stream: <Jellyfin item, container/codec, direct vs transcoded HLS>

  ## Method
  Backend on 127.0.0.1:9600; Tauri kiosk via `cargo tauri dev`
  (WEBKIT_FORCE_COMPOSITING_MODE=1). GPU decode observed with
  <intel_gpu_top | nvidia-smi dmon -s u | radeontop>.

  ## Result
  - Playback started: yes/no
  - GPU video-decode engine active during playback: yes/no (peak % / dec col)
  - CPU usage during playback: <%>  (high CPU + idle GPU decode => SW decode)
  - Dropped frames / stutter: <observation>

  ## Verdict
  PASS  => proceed with WebKitGTK for the TV shell (Plans C/D/E continue as-is).
  FAIL  => see fallback below.

  ## Fallback (documented per spec Risk 1)
  If WebKitGTK cannot HW-decode acceptably on target hardware, fall back to
  QtWebEngine (Chromium) FOR THE TV SHELL ONLY; mobile/browser are unaffected.
  This re-splits the shell, so it is decided here, before broad investment.
  Concretely: Plan D's canonical shell/ would target a QtWebEngine host (e.g. a
  thin Qt/QtWebEngine wrapper or `cef`-based shell) loading the SAME canonical
  web/dist (Plan C) and injecting the SAME canonical window.__HOMEPLAYER_BRIDGE__
  surface (Plan D's bridge.rs, R2) — the web UI and backend (Plans B/C) are
  unchanged. Record which packages (webkit2gtk-4.1-dev, libsoup-3.0-dev,
  gstreamer VA-API plugins, etc.) were needed to even build/run the WebKitGTK shell.
  ```
- [ ] If `gstreamer1.0-vaapi` / `gstreamer1.0-libav` plugins were required to get any decode at all, note the exact packages in the spike doc (WebKitGTK decodes via GStreamer; missing VA-API plugins is the most common cause of a FAIL that is actually fixable).
- [ ] Record the finding into the spec's risk notes (R1 requires A to write its findings back). Edit `docs/superpowers/specs/2026-06-24-cross-platform-reframe-design.md` Risk 1 to append the spike's PASS/FAIL verdict, hardware, WebKitGTK version, and a link to the spike doc. Example appended line under "Risks & validation" item 1:
  ```
     *Spike result (2026-06-24):* PASS/FAIL on <hardware>, WebKitGTK <version>;
     see docs/superpowers/spikes/2026-06-24-webkitgtk-hw-decode.md. The spike/
     artifacts are disposable and are deleted before Plan C/D land.
  ```
- [ ] Commit the recorded result:
  ```
  git add docs/superpowers/spikes/2026-06-24-webkitgtk-hw-decode.md docs/superpowers/specs/2026-06-24-cross-platform-reframe-design.md
  git commit -m "docs: record WebKitGTK HW-decode spike result in spec risk notes"
  ```

---

## Task 10 — (OPTIONAL spike convenience) systemd kiosk autostart unit under `spike/`

**(Spec amendment R1.)** The canonical `systemd/home-player-shell.service` autostart unit is **Plan D's** deployment glue (it launches the canonical kiosk binary). Plan A does NOT create it under `systemd/`. If you want autostart for the spike demo only, drop a disposable unit under `spike/` that runs the spike binary; it is deleted with the rest of `spike/`. This task is OPTIONAL — skip it if launching via `cargo tauri dev` (Task 9) suffices.

**Files:**
- Create (OPTIONAL, disposable): `spike/shell-min/home-player-shell-spike.service`

**Interfaces:** none (throwaway demo convenience).

**Steps:**

- [ ] OPTIONAL: Create `spike/shell-min/home-player-shell-spike.service` (mirrors the existing `home-player-backend.service`; starts after the backend; runs the spike kiosk binary):
  ```ini
  ; SPIKE (Plan A walking skeleton): DISPOSABLE autostart for the spike kiosk.
  ; Deleted before Plan C/D land. The canonical systemd/home-player-shell.service
  ; is Plan D's deployment glue.
  [Unit]
  Description=Home Player TV Kiosk SPIKE (Tauri/WebKitGTK)
  After=home-player-backend.service graphical-session.target
  Wants=home-player-backend.service
  PartOf=graphical-session.target

  [Service]
  Type=simple
  ExecStart=%h/.local/bin/home-player-shell-spike
  Restart=on-failure
  RestartSec=5
  Environment=WEBKIT_FORCE_COMPOSITING_MODE=1

  [Install]
  WantedBy=graphical-session.target
  ```
- [ ] If created, validate the unit parses (no install needed for the spike):
  ```
  systemd-analyze verify spike/shell-min/home-player-shell-spike.service
  ```
  Expected: no output (success). A warning about the missing `%h/.local/bin/home-player-shell-spike` binary is acceptable — packaging is out of scope.
- [ ] If created, commit:
  ```
  git add spike/shell-min/home-player-shell-spike.service
  git commit -m "chore(spike): add disposable systemd unit to autostart the spike kiosk"
  ```

---

## Task 11 — Revert any TEMPORARY backend demo gate; confirm canonical paths untouched

**(Spec amendment R1.)** If Task 2's TEMPORARY inline demo gate was added to `backend/home_player/main.py`, it MUST be removed now so the canonical backend is left exactly as Plan B will find it.

**Files:**
- Modify (revert): `backend/home_player/main.py` (only if Task 2's block was added)

**Steps:**

- [ ] If the Task 2 TEMPORARY block was committed, revert it (and the `Request` import if it was added solely for the block):
  ```
  git revert --no-edit <task-2-commit-sha>
  ```
  Or, if it was left uncommitted in the working tree, discard it:
  ```
  git checkout -- backend/home_player/main.py
  ```
- [ ] Confirm the canonical backend is pristine — no `capabilities.py`, no spike gate in `main.py`, provider untouched:
  ```
  test ! -e backend/home_player/capabilities.py && echo "capabilities.py absent (correct)"
  git diff --quiet HEAD -- backend/home_player/main.py backend/home_player/providers/jellyfin.py && echo "backend canonical files match HEAD (correct)"
  ```
  Expected: both confirmation lines print.
- [ ] Run the full backend suite to prove the revert left the backend green and unchanged from its pre-spike state:
  ```
  cd backend && uv run pytest -q
  ```
  Expected: `66 passed` (the original count — Plan A added no permanent backend tests).
- [ ] Commit only if a revert commit was produced (the `git revert` above already commits). No commit needed if the working tree was discarded.

---

## Final verification

- [ ] Backend suite green AND unchanged from pre-spike (Plan A leaves the canonical backend untouched per R1):
  ```
  cd backend && uv run pytest -q
  ```
  Expected: `66 passed` (the original count — no permanent backend changes, any TEMPORARY demo gate reverted in Task 11).
- [ ] Canonical backend artifacts are absent/pristine:
  ```
  test ! -e backend/home_player/capabilities.py && echo "capabilities.py absent (Plan B owns it)"
  git diff --quiet HEAD -- backend/ && echo "backend matches HEAD (correct)"
  ```
  Expected: both confirmation lines print.
- [ ] Spike web builds clean:
  ```
  cd spike/web-min && trunk build
  ```
  Expected: `success`, `spike/web-min/dist/` populated.
- [ ] Spike shell compiles:
  ```
  cd spike/shell-min/src-tauri && cargo build
  ```
  Expected: `Finished`.
- [ ] The spike doc `docs/superpowers/spikes/2026-06-24-webkitgtk-hw-decode.md` exists with a PASS/FAIL verdict and the fallback note, AND the spec Risk 1 note was updated with the result (Task 9).
- [ ] Confirm the canonical `web/`, `shell/` directories were NOT created by this plan (Plans C/D own them):
  ```
  test ! -e web && test ! -e shell && echo "no canonical web/ or shell/ (correct)"
  ```
  Expected: confirmation line prints (all spike code lives under `spike/`).
- [ ] Confirm `containment/` was never modified:
  ```
  git status --porcelain containment/
  ```
  Expected: empty output.
- [ ] Note for the reader: `spike/` is **disposable** and is **deleted before Plan C/D land**. Plan A blocks nothing and is not a prerequisite for B–E (R8).
