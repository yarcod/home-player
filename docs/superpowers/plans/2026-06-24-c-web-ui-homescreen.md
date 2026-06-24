# Web UI Full Homescreen (Leptos) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Reimplement the v1 Home Player homescreen as the single source-of-truth web UI: rows + horizontal card lists, hero banner, the three card components, detail overlay, live `/ws` refetch-signal updates with polling fallback, image resolution against the backend proxy, HTML5 `<video>` + hls.js playback, and a couch spatial-navigation focus system driven by `window.__HOMEPLAYER_INPUT__` directional events (plus keyboard/touch in a browser). Resolved action dispatch: `url` plays in `<video>`/hls.js; `details` opens the detail overlay; `exec`/`dbus`/`moonlight` are dispatched to the native shell via `window.__HOMEPLAYER_BRIDGE__.launch(action)`.

> **Reconciliation note (2026-06-24):** This plan conforms to spec amendments R5 (action vocabulary gains `details`; dispatch table), R6 (`/ws` is a refetch signal — re-fetch `GET /rows` with `X-Client-Capabilities`, no row payload), and R7 (input vocabulary gains `info`; `info` and the hero "Details" button open the detail overlay). Plan C **canonically owns the `web/` crate**; Plan A's `spike/web-min` is an unrelated, disposable throwaway. See `## Dependencies`.

**Architecture:** A Rust crate at `web/` compiled to `wasm32-unknown-unknown`, built with Trunk, using Leptos (CSR / client-side rendering) for fine-grained reactive rendering. The UI fetches normalized rows from the FastAPI backend (Plan B), renders them with OLED-dark visual language carried over verbatim from the v1 spec, and talks to native shells (Plans D/E) only through the typed JS Bridge seam. JS interop (fetch, WebSocket, hls.js, bridge, input registration) goes through `wasm-bindgen` / `web-sys` / `gloo`.

**Tech Stack:**
- Rust (edition 2021), `wasm32-unknown-unknown` target.
- Leptos `0.6` (CSR feature), `leptos` + `leptos_meta`.
- Trunk `0.20+` as the build/dev-server tool.
- `wasm-bindgen` `0.2`, `web-sys` `0.3`, `js-sys` `0.3`, `gloo-net` `0.6` (HTTP + WebSocket), `gloo-timers` `0.3` (polling), `gloo-utils` `0.2`.
- `serde` `1` + `serde_json` `1` for DTO (de)serialization.
- `wasm-bindgen-test` `0.3` for component/logic tests, run in headless Firefox.
- hls.js `1.5` loaded as a JS asset, wrapped via `wasm-bindgen` `extern "C"` bindings.

## Global Constraints

- **Crate location:** `web/` at repo root. Crate name `home-player-web`. Binary/lib target produces a WASM artifact consumed by Trunk's `index.html`.
- **WASM target only:** `wasm32-unknown-unknown`. All `cargo` invocations in this plan pass `--target wasm32-unknown-unknown`. Native test runners are NOT used; tests run via `wasm-bindgen-test` in a headless browser.
- **Capability vocabulary (EXACT strings, never invent others):** `"play_video"`, `"exec"`, `"dbus"`, `"moonlight"`, `"details"`. Per spec R5, `"details"` is **universally supported** — every client always has it (it just opens the in-UI detail overlay; no native capability required). The web UI advertises `details` in its capability set unconditionally and sends it in the header.
- **Client→backend capability transport:** HTTP header `X-Client-Capabilities` = comma-separated subset of the vocabulary, sent on `GET /rows` and `GET /rows/{id}`. Missing/empty header => backend treats caller as full-capability legacy client.
- **Resolved action shape from backend (what the UI consumes):** each emitted item has a single `"action": {"type": string, "value": string}` where `type ∈ {"url","exec","dbus","moonlight","details"}`. The UI NEVER sees the candidate list. `type == "url"` means "play this video URL" (a real HTTP(S) URL routed through the backend `/stream/...` endpoint per spec R4); `type == "details"` means "open the detail overlay for item id `value`". An item always resolves to at least `details`, so nothing silently vanishes.
- **Bridge global (the ONLY platform-specific seam):** `window.__HOMEPLAYER_BRIDGE__` with:
  - `capabilities(): string[]` — subset of the vocabulary this host supports.
  - `launch(action: {type:string, value:string}): Promise<void>` — execute a NON-video action (`exec`/`dbus`/`moonlight`); rejects if unsupported.
  - `pickGpuProfile(gameId: string): Promise<string|null>` — open native picker; resolves chosen profile id or null.
- **Input global (web UI registers it; shell calls it):** `window.__HOMEPLAYER_INPUT__(evt)` where `evt = { dir: "up"|"down"|"left"|"right"|"select"|"back"|"info", source: "gamepad"|"cec"|"key" }`. Per spec R7 the vocabulary includes `"info"`, which opens the detail overlay for the focused item; shells (D/E) forward an info affordance (gamepad Y / CEC equivalent) as `dir:"info"`.
- **Browser-only stub:** when no Tauri host is present, a stub bridge advertising only `["play_video"]` must be installed by the UI itself at startup if `window.__HOMEPLAYER_BRIDGE__` is absent; `launch()` rejects, `pickGpuProfile()` resolves null.
- **Backend base URL:** read from a build/runtime config (`window.__HOMEPLAYER_BACKEND__` string, default `http://127.0.0.1:9600`). Images resolve as `${backendBaseUrl}{relative_proxy_path}` (relative paths begin with `/proxy/...`).
- **Visual language (verbatim from v1 spec):** OLED true-black `#000000` background; content artwork is the primary light source; minimal chrome; single configurable accent color (default a KDE-blue `#3daee9`) used for progress bars, focus glow, category labels, badges.
- **DO NOT** modify, build, or install anything under `containment/` — it is legacy reference only.
- **Commit discipline:** conventional commits, scope `web` for this plan (e.g. `feat(web): ...`, `test(web): ...`, `fix(web): ...`). Commit after every green test step.

## Dependencies

Per spec amendment **R8 (authoritative dependency graph):** `A` is an independent throwaway spike (blocks nothing); `B` is the backend foundation (no sibling deps); **`C` (this plan) depends on `B`**; `D` depends on `B` and `C`; `E` depends on `B`, `C`, and `D`.

- **Plan C canonically owns the `web/` crate.** This plan creates and owns `web/` at the repo root in full. Plan A's `spike/web-min/` slice (per spec R1) is an unrelated, **disposable** throwaway that lives under `spike/`, touches no canonical files, and is deleted before C/D land — it is NOT a dependency and is not reused here. Do not import, extend, or carry over any A spike artifact.
- **Plan B (Backend client-aware action model)** MUST land first. This plan consumes:
  - `GET /rows` and `GET /rows/{id}` honoring the `X-Client-Capabilities` header and returning v1-shaped rows/items with a single resolved `action: {type, value}` per item (`type ∈ {url,exec,dbus,moonlight,details}`), items whose only action the client cannot perform already dropped, empty rows already hidden. Because every client (including this UI) always has `details`, every item resolves to at least a `details` action — nothing silently vanishes.
  - `play_video` (`type:"url"`) values are real HTTP(S) URLs routed through Plan B's range-aware streaming endpoint `GET /stream/{provider_id}/{path}` (spec R4). The UI feeds these straight into `<video>`/hls.js.
  - WebSocket `/ws` broadcasting the lightweight refetch signal `{type:"rows_updated"}` with **no row payload** (spec R6). On receipt the UI re-fetches `GET /rows` with its own `X-Client-Capabilities` header.
  - Image proxy at `${backendBaseUrl}/proxy/...`.
  - During Plan C development the backend can be run with the legacy full-capability behavior; only the resolved-action *shape* (single `action`, incl. `details`) and the header plumbing are needed, both of which Plan B delivers.
- **Plans D (TV Tauri shell) and E (Mobile Tauri shell)** depend ON this plan: they host `web/`'s build output and provide the real `window.__HOMEPLAYER_BRIDGE__` / call `window.__HOMEPLAYER_INPUT__` (including `dir:"info"`). This plan defines and stubs that contract so it can be developed and tested in a plain browser before the shells exist.

No sibling-plan code is imported as a Rust dependency; the only cross-plan contracts are the HTTP/WS API (Plan B) and the JS Bridge/Input globals (Plans D/E).

---

## Task 1: Scaffold the `web/` Leptos crate and Trunk build

**Files:**
- Create `web/Cargo.toml`
- Create `web/src/lib.rs`
- Create `web/src/main.rs`
- Create `web/index.html`
- Create `web/Trunk.toml`
- Create `web/.gitignore`
- Create `web/rust-toolchain.toml`

**Interfaces:**
- Produces: a compiling WASM crate with a Leptos `App` component mounting to `<body>`, served by `trunk serve`.
- Consumes: nothing.

Steps:

- [ ] Create `web/rust-toolchain.toml` pinning the toolchain and target:
```toml
[toolchain]
channel = "stable"
targets = ["wasm32-unknown-unknown"]
```
- [ ] Create `web/.gitignore`:
```gitignore
/dist
/target
```
- [ ] Create `web/Cargo.toml`:
```toml
[package]
name = "home-player-web"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
leptos = { version = "0.6", features = ["csr"] }
leptos_meta = { version = "0.6", features = ["csr"] }
wasm-bindgen = "0.2"
wasm-bindgen-futures = "0.4"
js-sys = "0.3"
web-sys = { version = "0.3", features = [
  "Window", "Document", "Element", "HtmlElement", "HtmlVideoElement",
  "Event", "KeyboardEvent", "EventTarget", "DomRect",
  "WebSocket", "MessageEvent", "CloseEvent",
] }
gloo-net = { version = "0.6", features = ["http", "websocket"] }
gloo-timers = { version = "0.3", features = ["futures"] }
gloo-utils = "0.2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
serde-wasm-bindgen = "0.6"

[dev-dependencies]
wasm-bindgen-test = "0.3"
```
- [ ] Create `web/index.html` (Trunk entry; loads hls.js from CDN-pinned vendored copy placeholder, sets backend + accent defaults):
```html
<!DOCTYPE html>
<html>
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
    <title>Home Player</title>
    <link data-trunk rel="rust" data-bin="home-player-web" />
    <link data-trunk rel="scss" href="styles/app.scss" />
    <script>
      window.__HOMEPLAYER_BACKEND__ = window.__HOMEPLAYER_BACKEND__ || "http://127.0.0.1:9600";
    </script>
    <script src="https://cdn.jsdelivr.net/npm/hls.js@1.5.13/dist/hls.min.js"></script>
    <style>
      html, body { margin: 0; padding: 0; background: #000000; }
    </style>
  </head>
  <body></body>
</html>
```
- [ ] Create `web/Trunk.toml`:
```toml
[build]
target = "index.html"

[serve]
address = "127.0.0.1"
port = 8085
```
- [ ] Create `web/src/lib.rs` with the root `App`:
```rust
use leptos::*;

#[component]
pub fn App() -> impl IntoView {
    view! {
        <main id="home-player-root" data-testid="root">
            <h1 class="boot">"Home Player"</h1>
        </main>
    }
}
```
- [ ] Create `web/src/main.rs`:
```rust
use home_player_web::App;
use leptos::*;

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(App);
}
```
- [ ] Add `console_error_panic_hook = "0.1"` to `web/Cargo.toml` `[dependencies]`.
- [ ] Create `web/styles/app.scss` with the OLED base:
```scss
:root {
  --bg: #000000;
  --accent: #3daee9;
  --text: #ffffff;
  --text-dim: rgba(255, 255, 255, 0.6);
}
* { box-sizing: border-box; }
body { background: var(--bg); color: var(--text); font-family: system-ui, sans-serif; }
.boot { padding: 2rem; }
```
- [ ] Run the build and expect a clean compile:
```bash
cd web && cargo build --target wasm32-unknown-unknown
```
Expected: `Finished` with no errors (downloads crates on first run).
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): scaffold Leptos crate with Trunk build"
```

---

## Task 2: DTO model — rows, items, resolved actions

**Files:**
- Create `web/src/model.rs`
- Create `web/tests/model_test.rs`
- Modify `web/src/lib.rs` (add `pub mod model;`)

**Interfaces:**
- Produces:
  - `Row { id: String, title: String, card_style: CardStyle, priority: i32, items: Vec<Item> }`
  - `Item { id, title, subtitle: Option<String>, item_type: ItemType, image_url: Option<String>, poster_url: Option<String>, logo_url: Option<String>, progress: Option<f64>, metadata: serde_json::Value, action: Action }`
  - `Action { action_type: ActionType, value: String }` where `ActionType ∈ {Url, Exec, Dbus, Moonlight, Details}`
  - `CardStyle ∈ {Poster, Landscape, LandscapeInset}`, `ItemType ∈ {Episode, Movie, Game, App, Upcoming}`
  - `RowsUpdated { msg_type: String }` for the WS refetch-**signal** message (spec R6 — `{type:"rows_updated"}`, NO row payload).
- Consumes: backend JSON shape (Plan B output).

Steps:

- [ ] Write `web/tests/model_test.rs` (failing — module/types don't exist yet):
```rust
use home_player_web::model::{Action, ActionType, CardStyle, ItemType, Row};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn deserializes_a_row_with_resolved_action() {
    let json = r#"{
      "id": "continue-watching",
      "title": "Continue Watching",
      "card_style": "landscape-inset",
      "priority": 10,
      "items": [{
        "id": "jellyfin:movie:abc123",
        "title": "Severance",
        "subtitle": "S2 E7",
        "type": "episode",
        "image_url": "/proxy/jellyfin/Items/abc123/Images/Backdrop",
        "poster_url": "/proxy/jellyfin/Items/abc123/Images/Primary",
        "logo_url": null,
        "progress": 0.45,
        "metadata": {"year": 2025},
        "action": {"type": "url", "value": "https://host/stream.m3u8"}
      }]
    }"#;
    let row: Row = serde_json::from_str(json).unwrap();
    assert_eq!(row.id, "continue-watching");
    assert_eq!(row.card_style, CardStyle::LandscapeInset);
    assert_eq!(row.items.len(), 1);
    let item = &row.items[0];
    assert_eq!(item.item_type, ItemType::Episode);
    assert_eq!(item.progress, Some(0.45));
    assert_eq!(item.action, Action { action_type: ActionType::Url, value: "https://host/stream.m3u8".into() });
}

#[wasm_bindgen_test]
fn deserializes_a_moonlight_action() {
    let a: Action = serde_json::from_str(r#"{"type":"moonlight","value":"app-id-7"}"#).unwrap();
    assert_eq!(a.action_type, ActionType::Moonlight);
}

#[wasm_bindgen_test]
fn deserializes_a_details_action() {
    // Universally-supported action: opens the in-UI detail overlay for the item id.
    let a: Action = serde_json::from_str(r#"{"type":"details","value":"jellyfin:movie:abc123"}"#).unwrap();
    assert_eq!(a.action_type, ActionType::Details);
    assert_eq!(a.value, "jellyfin:movie:abc123");
}
```
- [ ] Run it (expect compile FAIL — `home_player_web::model` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::model`.
- [ ] Create `web/src/model.rs`:
```rust
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionType {
    Url,
    Exec,
    Dbus,
    Moonlight,
    Details,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Action {
    #[serde(rename = "type")]
    pub action_type: ActionType,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemType {
    Episode,
    Movie,
    Game,
    App,
    Upcoming,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub enum CardStyle {
    #[serde(rename = "poster")]
    Poster,
    #[serde(rename = "landscape")]
    Landscape,
    #[serde(rename = "landscape-inset")]
    LandscapeInset,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(rename = "type")]
    pub item_type: ItemType,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub poster_url: Option<String>,
    #[serde(default)]
    pub logo_url: Option<String>,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub metadata: serde_json::Value,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub card_style: CardStyle,
    pub priority: i32,
    #[serde(default)]
    pub items: Vec<Item>,
}

/// The `/ws` message is a lightweight REFETCH SIGNAL only (spec R6): `{type:"rows_updated"}`.
/// It carries NO row payload; receivers re-fetch `GET /rows` with their own capability header.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RowsUpdated {
    #[serde(rename = "type")]
    pub msg_type: String,
}
```
- [ ] Add `pub mod model;` to `web/src/lib.rs` (above the `App` component).
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 3 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): row/item/action DTOs matching backend shape"
```

---

## Task 3: Capability set, header value, and backend base URL config

**Files:**
- Create `web/src/config.rs`
- Create `web/tests/config_test.rs`
- Modify `web/src/lib.rs` (add `pub mod config;`)

**Interfaces:**
- Produces:
  - `Capability` enum with the EXACT strings `play_video`/`exec`/`dbus`/`moonlight`/`details` and `Capability::as_str`.
  - `fn capabilities_header(caps: &[Capability]) -> String` => comma-separated value for the `X-Client-Capabilities` header.
  - `fn backend_base_url() -> String` reading `window.__HOMEPLAYER_BACKEND__`, default `http://127.0.0.1:9600`.
  - `fn resolve_image_url(base: &str, raw: &str) -> String` — prepends base to relative `/proxy/...` paths; leaves absolute URLs untouched.
- Consumes: `window.__HOMEPLAYER_BACKEND__`.

Steps:

- [ ] Write `web/tests/config_test.rs` (failing):
```rust
use home_player_web::config::{capabilities_header, resolve_image_url, Capability};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn header_is_comma_separated_vocabulary() {
    let caps = [Capability::PlayVideo, Capability::Exec, Capability::Dbus, Capability::Moonlight, Capability::Details];
    assert_eq!(capabilities_header(&caps), "play_video,exec,dbus,moonlight,details");
}

#[wasm_bindgen_test]
fn header_for_browser_only_is_play_video_and_details() {
    // `details` is universally supported (spec R5), so a browser client still advertises it.
    assert_eq!(capabilities_header(&[Capability::PlayVideo, Capability::Details]), "play_video,details");
}

#[wasm_bindgen_test]
fn resolves_relative_proxy_path() {
    assert_eq!(
        resolve_image_url("http://127.0.0.1:9600", "/proxy/jellyfin/x/Images/Primary"),
        "http://127.0.0.1:9600/proxy/jellyfin/x/Images/Primary"
    );
}

#[wasm_bindgen_test]
fn leaves_absolute_url_untouched() {
    assert_eq!(
        resolve_image_url("http://127.0.0.1:9600", "https://cdn/x.jpg"),
        "https://cdn/x.jpg"
    );
}
```
- [ ] Run it (expect compile FAIL — `config` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::config`.
- [ ] Create `web/src/config.rs`:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    PlayVideo,
    Exec,
    Dbus,
    Moonlight,
    /// Universally supported (spec R5): opens the in-UI detail overlay. No native capability needed.
    Details,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Capability::PlayVideo => "play_video",
            Capability::Exec => "exec",
            Capability::Dbus => "dbus",
            Capability::Moonlight => "moonlight",
            Capability::Details => "details",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "play_video" => Some(Capability::PlayVideo),
            "exec" => Some(Capability::Exec),
            "dbus" => Some(Capability::Dbus),
            "moonlight" => Some(Capability::Moonlight),
            "details" => Some(Capability::Details),
            _ => None,
        }
    }
}

/// Value for the `X-Client-Capabilities` HTTP header.
pub fn capabilities_header(caps: &[Capability]) -> String {
    caps.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(",")
}

const DEFAULT_BACKEND: &str = "http://127.0.0.1:9600";

/// Reads `window.__HOMEPLAYER_BACKEND__`, falling back to the loopback default.
pub fn backend_base_url() -> String {
    let win = match web_sys::window() {
        Some(w) => w,
        None => return DEFAULT_BACKEND.to_string(),
    };
    let val = js_sys::Reflect::get(&win, &wasm_bindgen::JsValue::from_str("__HOMEPLAYER_BACKEND__"));
    match val {
        Ok(v) => v.as_string().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_BACKEND.to_string()),
        Err(_) => DEFAULT_BACKEND.to_string(),
    }
}

/// Prepend the backend base to relative `/proxy/...` paths; leave absolute URLs intact.
pub fn resolve_image_url(base: &str, raw: &str) -> String {
    if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else {
        format!("{}{}", base.trim_end_matches('/'), raw)
    }
}
```
- [ ] Add `pub mod config;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 4 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): capability vocabulary, header value, image URL resolution"
```

---

## Task 4: Bridge binding + browser-only stub install

**Files:**
- Create `web/src/bridge.rs`
- Create `web/tests/bridge_test.rs`
- Modify `web/src/lib.rs` (add `pub mod bridge;`)

**Interfaces:**
- Produces:
  - `fn host_capabilities() -> Vec<Capability>` — reads `window.__HOMEPLAYER_BRIDGE__.capabilities()`, mapping the vocabulary strings, and ALWAYS appends `Capability::Details` (universally supported per spec R5, even though no bridge advertises it). The returned set is what the UI sends in `X-Client-Capabilities`.
  - `async fn launch(action: &Action) -> Result<(), String>` — calls `window.__HOMEPLAYER_BRIDGE__.launch({type,value})`.
  - `async fn pick_gpu_profile(game_id: &str) -> Option<String>` — calls `window.__HOMEPLAYER_BRIDGE__.pickGpuProfile(gameId)`.
  - `fn install_browser_stub_if_absent()` — if `window.__HOMEPLAYER_BRIDGE__` is undefined, install a stub advertising only `["play_video"]`; `launch` rejects; `pickGpuProfile` resolves null.
- Consumes: the Bridge global (Plans D/E provide the real one).

Steps:

- [ ] Write `web/tests/bridge_test.rs` (failing):
```rust
use home_player_web::bridge::{host_capabilities, install_browser_stub_if_absent, launch, pick_gpu_profile};
use home_player_web::config::Capability;
use home_player_web::model::{Action, ActionType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn stub_advertises_play_video_plus_universal_details() {
    // Ensure no host bridge: remove any existing then install stub.
    // The stub advertises only ["play_video"]; host_capabilities always adds Details (spec R5).
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    assert_eq!(host_capabilities(), vec![Capability::PlayVideo, Capability::Details]);
}

#[wasm_bindgen_test]
async fn stub_launch_rejects() {
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    let action = Action { action_type: ActionType::Exec, value: "firefox".into() };
    assert!(launch(&action).await.is_err());
}

#[wasm_bindgen_test]
async fn stub_pick_gpu_profile_resolves_null() {
    let win = web_sys::window().unwrap();
    let _ = js_sys::Reflect::delete_property(&win, &"__HOMEPLAYER_BRIDGE__".into());
    install_browser_stub_if_absent();
    assert_eq!(pick_gpu_profile("game-1").await, None);
}
```
- [ ] Run it (expect compile FAIL — `bridge` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::bridge`.
- [ ] Create `web/src/bridge.rs`:
```rust
use crate::config::Capability;
use crate::model::Action;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

fn bridge_obj() -> Option<js_sys::Object> {
    let win = web_sys::window()?;
    let v = js_sys::Reflect::get(&win, &JsValue::from_str("__HOMEPLAYER_BRIDGE__")).ok()?;
    if v.is_undefined() || v.is_null() {
        None
    } else {
        v.dyn_into::<js_sys::Object>().ok()
    }
}

fn call_fn(obj: &js_sys::Object, name: &str, args: &js_sys::Array) -> Result<JsValue, JsValue> {
    let f = js_sys::Reflect::get(obj, &JsValue::from_str(name))?;
    let func: js_sys::Function = f.dyn_into()?;
    func.apply(obj, args)
}

/// Capabilities the current host advertises, mapped to the fixed vocabulary.
/// `Details` is ALWAYS included (universally supported per spec R5; no bridge advertises it).
pub fn host_capabilities() -> Vec<Capability> {
    let mut caps = Vec::new();
    let push = |caps: &mut Vec<Capability>, c: Capability| {
        if !caps.contains(&c) {
            caps.push(c);
        }
    };
    if let Some(obj) = bridge_obj() {
        if let Ok(v) = call_fn(&obj, "capabilities", &js_sys::Array::new()) {
            for item in js_sys::Array::from(&v).iter() {
                if let Some(s) = item.as_string() {
                    if let Some(cap) = Capability::from_str(&s) {
                        push(&mut caps, cap);
                    }
                }
            }
        }
    }
    // Every client can always play_video and open details, even with no bridge.
    push(&mut caps, Capability::PlayVideo);
    push(&mut caps, Capability::Details);
    caps
}

fn action_to_js(action: &Action) -> JsValue {
    let obj = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&obj, &"type".into(), &action.action_type.as_value().into());
    let _ = js_sys::Reflect::set(&obj, &"value".into(), &action.value.as_str().into());
    obj.into()
}

/// Dispatch a NON-video action to the native shell.
pub async fn launch(action: &Action) -> Result<(), String> {
    let obj = bridge_obj().ok_or_else(|| "no bridge".to_string())?;
    let args = js_sys::Array::of1(&action_to_js(action));
    let res = call_fn(&obj, "launch", &args).map_err(|e| format!("{:?}", e))?;
    let promise: js_sys::Promise = res.dyn_into().map_err(|_| "launch did not return a Promise".to_string())?;
    JsFuture::from(promise).await.map(|_| ()).map_err(|e| format!("{:?}", e))
}

/// Open the native GPU profile picker; returns the chosen profile id or None.
pub async fn pick_gpu_profile(game_id: &str) -> Option<String> {
    let obj = bridge_obj()?;
    let args = js_sys::Array::of1(&JsValue::from_str(game_id));
    let res = call_fn(&obj, "pickGpuProfile", &args).ok()?;
    let promise: js_sys::Promise = res.dyn_into().ok()?;
    let val = JsFuture::from(promise).await.ok()?;
    val.as_string()
}

/// If no host installed a bridge, install a browser-only stub advertising only play_video.
pub fn install_browser_stub_if_absent() {
    if bridge_obj().is_some() {
        return;
    }
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };
    let stub = js_sys::Object::new();

    let caps_fn = Closure::<dyn Fn() -> js_sys::Array>::new(|| {
        js_sys::Array::of1(&JsValue::from_str("play_video"))
    });
    let _ = js_sys::Reflect::set(&stub, &"capabilities".into(), caps_fn.as_ref());
    caps_fn.forget();

    let launch_fn = Closure::<dyn Fn(JsValue) -> js_sys::Promise>::new(|_action: JsValue| {
        js_sys::Promise::reject(&JsValue::from_str("unsupported in browser"))
    });
    let _ = js_sys::Reflect::set(&stub, &"launch".into(), launch_fn.as_ref());
    launch_fn.forget();

    let pick_fn = Closure::<dyn Fn(JsValue) -> js_sys::Promise>::new(|_game: JsValue| {
        js_sys::Promise::resolve(&JsValue::NULL)
    });
    let _ = js_sys::Reflect::set(&stub, &"pickGpuProfile".into(), pick_fn.as_ref());
    pick_fn.forget();

    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_BRIDGE__".into(), &stub);
}
```
- [ ] Add `as_value` to `ActionType` in `web/src/model.rs` (used to serialize action.type back to JS):
```rust
impl ActionType {
    pub fn as_value(&self) -> &'static str {
        match self {
            ActionType::Url => "url",
            ActionType::Exec => "exec",
            ActionType::Dbus => "dbus",
            ActionType::Moonlight => "moonlight",
            ActionType::Details => "details",
        }
    }
}
```
- [ ] Add `pub mod bridge;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 3 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): bridge bindings and browser-only stub"
```

---

## Task 5: Spatial-navigation focus state (pure logic)

**Files:**
- Create `web/src/nav.rs`
- Create `web/tests/nav_test.rs`
- Modify `web/src/lib.rs` (add `pub mod nav;`)

**Interfaces:**
- Produces:
  - `Direction ∈ {Up, Down, Left, Right, Select, Back, Info}` with `Direction::from_str` matching the input event `dir` strings (spec R7 adds `info`). `Info` (like `Select`/`Back`) does not move spatial focus — the App layer handles it by opening the detail overlay for the focused item.
  - `struct Focus { pub row: usize, pub col: usize, pub on_hero: bool }`
  - `struct Grid { row_lengths: Vec<usize> }` — rows from top to bottom, hero is row index -1 (`on_hero`).
  - `fn move_focus(grid: &Grid, focus: Focus, dir: Direction) -> Focus` — vertical Up/Down moves between hero+rows clamping; horizontal Left/Right scrolls within a row clamping; col is preserved/clamped when changing rows. Hero is the first/topmost focus target.
- Consumes: directional `dir` strings from `window.__HOMEPLAYER_INPUT__`.

Steps:

- [ ] Write `web/tests/nav_test.rs` (failing):
```rust
use home_player_web::nav::{move_focus, Direction, Focus, Grid};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn grid() -> Grid {
    Grid::new(vec![3, 5, 2]) // three rows
}

#[wasm_bindgen_test]
fn down_from_hero_enters_first_row() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!((n.on_hero, n.row, n.col), (false, 0, 0));
}

#[wasm_bindgen_test]
fn up_from_first_row_returns_to_hero() {
    let f = Focus { row: 0, col: 2, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Up);
    assert!(n.on_hero);
}

#[wasm_bindgen_test]
fn right_clamps_at_row_end() {
    let f = Focus { row: 0, col: 2, on_hero: false }; // row 0 len 3 -> max col 2
    let n = move_focus(&grid(), f, Direction::Right);
    assert_eq!(n.col, 2);
}

#[wasm_bindgen_test]
fn left_clamps_at_zero() {
    let f = Focus { row: 1, col: 0, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Left);
    assert_eq!(n.col, 0);
}

#[wasm_bindgen_test]
fn changing_rows_clamps_col_to_new_row_length() {
    // from row 1 (len 5) col 4 down to row 2 (len 2) -> col clamps to 1
    let f = Focus { row: 1, col: 4, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!((n.row, n.col), (2, 1));
}

#[wasm_bindgen_test]
fn down_clamps_at_last_row() {
    let f = Focus { row: 2, col: 0, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Down);
    assert_eq!(n.row, 2);
}

#[wasm_bindgen_test]
fn parses_directions() {
    assert_eq!(Direction::from_str("up"), Some(Direction::Up));
    assert_eq!(Direction::from_str("select"), Some(Direction::Select));
    assert_eq!(Direction::from_str("back"), Some(Direction::Back));
    assert_eq!(Direction::from_str("info"), Some(Direction::Info));
    assert_eq!(Direction::from_str("bogus"), None);
}

#[wasm_bindgen_test]
fn info_does_not_move_focus() {
    let f = Focus { row: 1, col: 2, on_hero: false };
    let n = move_focus(&grid(), f, Direction::Info);
    assert_eq!((n.row, n.col, n.on_hero), (1, 2, false));
}
```
- [ ] Run it (expect compile FAIL — `nav` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::nav`.
- [ ] Create `web/src/nav.rs`:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    /// Opens the detail overlay for the focused item (spec R7). Does not move focus.
    Info,
}

impl Direction {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            "left" => Some(Direction::Left),
            "right" => Some(Direction::Right),
            "select" => Some(Direction::Select),
            "back" => Some(Direction::Back),
            "info" => Some(Direction::Info),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub row: usize,
    pub col: usize,
    pub on_hero: bool,
}

#[derive(Debug, Clone)]
pub struct Grid {
    row_lengths: Vec<usize>,
}

impl Grid {
    pub fn new(row_lengths: Vec<usize>) -> Self {
        Self { row_lengths }
    }

    fn last_col(&self, row: usize) -> usize {
        self.row_lengths.get(row).copied().unwrap_or(0).saturating_sub(1)
    }

    fn row_count(&self) -> usize {
        self.row_lengths.len()
    }
}

/// Pure focus transition. Hero is the topmost target (on_hero=true).
/// Select/Back/Info do not move focus (the App layer acts on them).
pub fn move_focus(grid: &Grid, focus: Focus, dir: Direction) -> Focus {
    match dir {
        Direction::Select | Direction::Back | Direction::Info => focus,
        Direction::Left => {
            if focus.on_hero {
                focus
            } else {
                Focus { col: focus.col.saturating_sub(1), ..focus }
            }
        }
        Direction::Right => {
            if focus.on_hero {
                focus
            } else {
                let max = grid.last_col(focus.row);
                Focus { col: (focus.col + 1).min(max), ..focus }
            }
        }
        Direction::Up => {
            if focus.on_hero {
                focus
            } else if focus.row == 0 {
                Focus { on_hero: true, ..focus }
            } else {
                let new_row = focus.row - 1;
                Focus { row: new_row, col: focus.col.min(grid.last_col(new_row)), on_hero: false }
            }
        }
        Direction::Down => {
            if grid.row_count() == 0 {
                return focus;
            }
            if focus.on_hero {
                Focus { row: 0, col: 0, on_hero: false }
            } else {
                let new_row = (focus.row + 1).min(grid.row_count() - 1);
                Focus { row: new_row, col: focus.col.min(grid.last_col(new_row)), on_hero: false }
            }
        }
    }
}
```
- [ ] Add `pub mod nav;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 8 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): spatial-navigation focus state machine"
```

---

## Task 6: Hero selection (binge-velocity priority table)

**Files:**
- Create `web/src/hero.rs`
- Create `web/tests/hero_test.rs`
- Modify `web/src/lib.rs` (add `pub mod hero;`)

**Interfaces:**
- Produces: `fn select_hero(rows: &[Row]) -> Option<Item>` implementing the v1 binge-velocity priority table CLIENT-SIDE over the rows the backend already returns. The backend computes binge-velocity from Jellyfin; the client expresses the table as row-precedence. Priority order (verbatim from v1 spec):
  - 1st — Active binge / next-episode: first item of row id `up-next` whose item has metadata flag `"binge": true` (backend may set it); else falls through.
  - 2nd — In-progress: first item across `continue-watching` with `progress` in `(0,1)`.
  - 3rd — NextUp exists, no velocity: first item of `up-next`.
  - 4th — Nothing to resume: a deterministic pick (index 0) from `recently-added` (or first `recently-added*` row).
  - 5th — Empty library: first item of `favorites`.
  - If none: `None`.
- Consumes: `Row`/`Item` model.

Steps:

- [ ] Write `web/tests/hero_test.rs` (failing). Include a small JSON fixture builder:
```rust
use home_player_web::hero::select_hero;
use home_player_web::model::Row;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows_from(json: &str) -> Vec<Row> {
    serde_json::from_str(json).unwrap()
}

const ITEM: &str = r#"{"id":"X","title":"T","type":"episode","action":{"type":"url","value":"u"}}"#;

#[wasm_bindgen_test]
fn priority1_binge_wins() {
    let json = format!(r#"[
      {{"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
        "items":[{{"id":"cw","title":"CW","type":"movie","progress":0.5,"action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{{"id":"binge","title":"B","type":"episode","metadata":{{"binge":true}},"action":{{"type":"url","value":"u"}}}}]}}
    ]"#);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "binge");
}

#[wasm_bindgen_test]
fn priority2_in_progress_when_no_binge() {
    let json = format!(r#"[
      {{"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
        "items":[{{"id":"cw","title":"CW","type":"movie","progress":0.5,"action":{{"type":"url","value":"u"}}}}]}},
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,
        "items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "cw");
}

#[wasm_bindgen_test]
fn priority3_up_next_when_nothing_in_progress() {
    let json = format!(r#"[
      {{"id":"up-next","title":"U","card_style":"landscape-inset","priority":20,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn priority4_recently_added_fallback() {
    let json = format!(r#"[
      {{"id":"recently-added-movies","title":"R","card_style":"poster","priority":30,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn priority5_favorites_when_empty_library() {
    let json = format!(r#"[
      {{"id":"favorites","title":"F","card_style":"landscape-inset","priority":1,"items":[{}]}}
    ]"#, ITEM);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn none_when_no_candidates() {
    let rows: Vec<Row> = vec![];
    assert!(select_hero(&rows).is_none());
}
```
- [ ] Run it (expect compile FAIL — `hero` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::hero`.
- [ ] Create `web/src/hero.rs`:
```rust
use crate::model::{Item, Row};

fn row<'a>(rows: &'a [Row], id: &str) -> Option<&'a Row> {
    rows.iter().find(|r| r.id == id)
}

fn first_item(rows: &[Row], id: &str) -> Option<Item> {
    row(rows, id).and_then(|r| r.items.first().cloned())
}

/// Implements the v1 binge-velocity priority table over backend-provided rows.
pub fn select_hero(rows: &[Row]) -> Option<Item> {
    // 1st: active binge — up-next item flagged binge by backend.
    if let Some(r) = row(rows, "up-next") {
        if let Some(it) = r.items.iter().find(|i| {
            i.metadata.get("binge").and_then(|v| v.as_bool()).unwrap_or(false)
        }) {
            return Some(it.clone());
        }
    }
    // 2nd: in-progress item from continue-watching.
    if let Some(r) = row(rows, "continue-watching") {
        if let Some(it) = r.items.iter().find(|i| {
            matches!(i.progress, Some(p) if p > 0.0 && p < 1.0)
        }) {
            return Some(it.clone());
        }
    }
    // 3rd: up-next first item.
    if let Some(it) = first_item(rows, "up-next") {
        return Some(it);
    }
    // 4th: recently-added (any row whose id starts with "recently-added").
    if let Some(r) = rows.iter().find(|r| r.id.starts_with("recently-added")) {
        if let Some(it) = r.items.first() {
            return Some(it.clone());
        }
    }
    // 5th: favorites.
    first_item(rows, "favorites")
}
```
- [ ] Add `pub mod hero;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 6 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): hero binge-velocity selection from rows"
```

---

## Task 7: Backend client — fetch rows with capability header

**Files:**
- Create `web/src/api.rs`
- Create `web/tests/api_test.rs`
- Modify `web/src/lib.rs` (add `pub mod api;`)

**Interfaces:**
- Produces:
  - `async fn fetch_rows(base: &str, caps: &[Capability]) -> Result<Vec<Row>, String>` — `GET {base}/rows` with header `X-Client-Capabilities`.
  - `async fn fetch_row(base: &str, id: &str, caps: &[Capability]) -> Result<Row, String>` — `GET {base}/rows/{id}`.
- Consumes: Plan B's `GET /rows` and `GET /rows/{id}`.

Steps:

- [ ] Write `web/tests/api_test.rs` — a pure helper test for the header builder plus a guarded integration test against a live backend (skipped if unset). Test the header-building helper deterministically:
```rust
use home_player_web::api::build_request_headers;
use home_player_web::config::Capability;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn header_name_and_value_are_correct() {
    let (name, value) = build_request_headers(&[Capability::PlayVideo, Capability::Exec]);
    assert_eq!(name, "X-Client-Capabilities");
    assert_eq!(value, "play_video,exec");
}
```
- [ ] Run it (expect compile FAIL — `api` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::api`.
- [ ] Create `web/src/api.rs`:
```rust
use crate::config::{capabilities_header, Capability};
use crate::model::Row;
use gloo_net::http::Request;

pub const CAP_HEADER: &str = "X-Client-Capabilities";

/// Returns (header_name, header_value) for the capability set.
pub fn build_request_headers(caps: &[Capability]) -> (&'static str, String) {
    (CAP_HEADER, capabilities_header(caps))
}

pub async fn fetch_rows(base: &str, caps: &[Capability]) -> Result<Vec<Row>, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows", base.trim_end_matches('/'));
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows returned {}", resp.status()));
    }
    resp.json::<Vec<Row>>().await.map_err(|e| format!("decode /rows: {e}"))
}

pub async fn fetch_row(base: &str, id: &str, caps: &[Capability]) -> Result<Row, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows/{}", base.trim_end_matches('/'), id);
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows/{id} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows/{id} returned {}", resp.status()));
    }
    resp.json::<Row>().await.map_err(|e| format!("decode /rows/{id}: {e}"))
}
```
- [ ] Add `pub mod api;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 1 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): backend rows client with X-Client-Capabilities header"
```

---

## Task 8: Live updates — WebSocket /ws with polling fallback

**Files:**
- Create `web/src/live.rs`
- Create `web/tests/live_test.rs`
- Modify `web/src/lib.rs` (add `pub mod live;`)

**Interfaces:**
- Produces:
  - `fn ws_url(base: &str) -> String` — derives the `/ws` URL from the HTTP base (`http→ws`, `https→wss`).
  - `fn is_refetch_signal(text: &str) -> bool` — parses the lightweight `/ws` message and returns `true` only when `type == "rows_updated"` (spec R6: NO row payload to read).
  - `fn spawn_live_updates(base: String, caps: Vec<Capability>, on_rows: impl Fn(Vec<Row>) + 'static)` — opens the WS; on each `rows_updated` signal it **re-fetches `GET /rows` with its own `X-Client-Capabilities` header** (via `fetch_rows`) and hands the fresh rows to `on_rows`; on any error/close, falls back to polling `fetch_rows` every 15s. The WS itself never carries rows. (Behavioral; covered by unit tests for `ws_url`/`is_refetch_signal` and a manual integration check.)
- Consumes: Plan B's `/ws` (refetch signal) and `GET /rows`.

Steps:

- [ ] Write `web/tests/live_test.rs` (failing):
```rust
use home_player_web::live::{is_refetch_signal, ws_url};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn http_base_becomes_ws() {
    assert_eq!(ws_url("http://127.0.0.1:9600"), "ws://127.0.0.1:9600/ws");
}

#[wasm_bindgen_test]
fn https_base_becomes_wss() {
    assert_eq!(ws_url("https://home.example/"), "wss://home.example/ws");
}

#[wasm_bindgen_test]
fn recognizes_rows_updated_signal() {
    // Spec R6: the message is a bare signal with no row payload.
    assert!(is_refetch_signal(r#"{"type":"rows_updated"}"#));
}

#[wasm_bindgen_test]
fn ignores_other_message_types() {
    assert!(!is_refetch_signal(r#"{"type":"ping"}"#));
}
```
- [ ] Run it (expect compile FAIL — `live` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::live`.
- [ ] Create `web/src/live.rs`:
```rust
use crate::api::fetch_rows;
use crate::config::Capability;
use crate::model::{Row, RowsUpdated};
use futures::StreamExt;
use gloo_net::websocket::{futures::WebSocket, Message};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen_futures::spawn_local;

pub fn ws_url(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    let scheme_swapped = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        trimmed.to_string()
    };
    format!("{scheme_swapped}/ws")
}

/// Spec R6: the `/ws` message is a bare refetch SIGNAL — `{type:"rows_updated"}`, no rows.
/// Returns true when the signal indicates the client should re-fetch `GET /rows`.
pub fn is_refetch_signal(text: &str) -> bool {
    matches!(
        serde_json::from_str::<RowsUpdated>(text),
        Ok(RowsUpdated { msg_type }) if msg_type == "rows_updated"
    )
}

/// Open the WS; on each `rows_updated` signal, RE-FETCH `GET /rows` with this client's
/// capability header (spec R6) and hand the fresh rows to `on_rows`. On failure or close,
/// fall back to polling every 15s.
pub fn spawn_live_updates<F>(base: String, caps: Vec<Capability>, on_rows: F)
where
    F: Fn(Vec<Row>) + Clone + 'static,
{
    spawn_local(async move {
        match WebSocket::open(&ws_url(&base)) {
            Ok(mut ws) => {
                while let Some(Ok(msg)) = ws.next().await {
                    if let Message::Text(text) = msg {
                        if is_refetch_signal(&text) {
                            // The WS carries no rows; re-fetch with our own capabilities.
                            if let Ok(rows) = fetch_rows(&base, &caps).await {
                                on_rows(rows);
                            }
                        }
                    }
                }
                // WS closed: fall through to polling.
                poll_loop(base, caps, on_rows).await;
            }
            Err(_) => poll_loop(base, caps, on_rows).await,
        }
    });
}

async fn poll_loop<F>(base: String, caps: Vec<Capability>, on_rows: F)
where
    F: Fn(Vec<Row>) + 'static,
{
    loop {
        TimeoutFuture::new(15_000).await;
        if let Ok(rows) = fetch_rows(&base, &caps).await {
            on_rows(rows);
        }
    }
}
```
- [ ] Add `futures = "0.3"` to `web/Cargo.toml` `[dependencies]`.
- [ ] Add `pub mod live;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 4 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): WebSocket live updates with 15s polling fallback"
```

---

## Task 9: hls.js interop + player decision (HLS vs direct)

**Files:**
- Create `web/src/player.rs`
- Create `web/tests/player_test.rs`
- Modify `web/src/lib.rs` (add `pub mod player;`)

**Interfaces:**
- Produces:
  - `fn is_hls(url: &str) -> bool` — true for `.m3u8` URLs (case-insensitive, ignoring query string).
  - `extern "C"` bindings to global `Hls` (from the `index.html` script): `Hls::isSupported()`, `new Hls()`, `hls.loadSource(url)`, `hls.attachMedia(video)`.
  - `fn attach_source(video: &HtmlVideoElement, url: &str)` — for HLS when `Hls.isSupported()`, use hls.js; otherwise set `video.src` directly (native HLS on Safari/WebKit, or a direct stream).
- Consumes: the global `Hls` from hls.js loaded in `index.html`.

Steps:

- [ ] Write `web/tests/player_test.rs` (failing — only the pure `is_hls` is unit-tested; DOM attach is exercised by integration):
```rust
use home_player_web::player::is_hls;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn detects_m3u8() {
    assert!(is_hls("https://host/master.m3u8"));
    assert!(is_hls("https://host/master.M3U8?token=abc"));
}

#[wasm_bindgen_test]
fn direct_stream_is_not_hls() {
    assert!(!is_hls("https://host/video.mp4"));
    assert!(!is_hls("https://host/stream.mkv?x=1"));
}
```
- [ ] Run it (expect compile FAIL — `player` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::player`.
- [ ] Create `web/src/player.rs`:
```rust
use wasm_bindgen::prelude::*;
use web_sys::HtmlVideoElement;

/// True if the URL points at an HLS playlist.
pub fn is_hls(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path.to_ascii_lowercase().ends_with(".m3u8")
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Hls)]
    type Hls;

    #[wasm_bindgen(static_method_of = Hls, js_name = isSupported)]
    fn is_supported() -> bool;

    #[wasm_bindgen(constructor, js_class = "Hls")]
    fn new() -> Hls;

    #[wasm_bindgen(method, js_name = loadSource)]
    fn load_source(this: &Hls, url: &str);

    #[wasm_bindgen(method, js_name = attachMedia)]
    fn attach_media(this: &Hls, video: &HtmlVideoElement);
}

/// Attach a media source to a <video>. HLS via hls.js where needed; direct otherwise.
pub fn attach_source(video: &HtmlVideoElement, url: &str) {
    if is_hls(url) {
        // Native HLS (WebKit/Safari) plays .m3u8 directly.
        if video.can_play_type("application/vnd.apple.mpegurl") != "" {
            video.set_src(url);
            return;
        }
        if Hls::is_supported() {
            let hls = Hls::new();
            hls.load_source(url);
            hls.attach_media(video);
            return;
        }
    }
    video.set_src(url);
}
```
- [ ] Add `pub mod player;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 2 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): hls.js interop and HLS-vs-direct player attach"
```

---

## Task 10: Action dispatch — play vs bridge.launch

**Files:**
- Create `web/src/dispatch.rs`
- Create `web/tests/dispatch_test.rs`
- Modify `web/src/lib.rs` (add `pub mod dispatch;`)

**Interfaces:**
- Produces (dispatch table per spec R5):
  - `enum Intent { PlayVideo(String), OpenDetails(String), Native }` — classifies a resolved action without touching the DOM.
  - `fn classify(action: &Action) -> Intent` — `ActionType::Url => PlayVideo(value)`; `ActionType::Details => OpenDetails(value)`; `Exec`/`Dbus`/`Moonlight` => `Native`.
  - `async fn dispatch(action: &Action) -> Result<DispatchOutcome, String>` where `DispatchOutcome ∈ {Play(String), Details(String), Launched}` — `Url` returns `Play(url)` (caller mounts the player), `Details` returns `Details(item_id)` (caller opens the detail overlay), `Exec`/`Dbus`/`Moonlight` call `bridge::launch` and return `Launched`.
- Consumes: `model::Action`, `bridge::launch`.

Steps:

- [ ] Write `web/tests/dispatch_test.rs` (failing):
```rust
use home_player_web::dispatch::{classify, Intent};
use home_player_web::model::{Action, ActionType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn url_action_classifies_as_play() {
    let a = Action { action_type: ActionType::Url, value: "https://x/s.m3u8".into() };
    assert_eq!(classify(&a), Intent::PlayVideo("https://x/s.m3u8".into()));
}

#[wasm_bindgen_test]
fn details_action_classifies_as_open_details() {
    let a = Action { action_type: ActionType::Details, value: "jellyfin:movie:abc".into() };
    assert_eq!(classify(&a), Intent::OpenDetails("jellyfin:movie:abc".into()));
}

#[wasm_bindgen_test]
fn exec_action_classifies_as_native() {
    let a = Action { action_type: ActionType::Exec, value: "firefox".into() };
    assert_eq!(classify(&a), Intent::Native);
}

#[wasm_bindgen_test]
fn moonlight_action_classifies_as_native() {
    let a = Action { action_type: ActionType::Moonlight, value: "app-7".into() };
    assert_eq!(classify(&a), Intent::Native);
}
```
- [ ] Run it (expect compile FAIL — `dispatch` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::dispatch`.
- [ ] Create `web/src/dispatch.rs`:
```rust
use crate::bridge;
use crate::model::{Action, ActionType};

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    PlayVideo(String),
    OpenDetails(String),
    Native,
}

/// Dispatch table per spec R5:
/// `url` -> play in <video>/hls.js; `details` -> open the detail overlay;
/// `exec`/`dbus`/`moonlight` -> hand to the native bridge.
pub fn classify(action: &Action) -> Intent {
    match action.action_type {
        ActionType::Url => Intent::PlayVideo(action.value.clone()),
        ActionType::Details => Intent::OpenDetails(action.value.clone()),
        ActionType::Exec | ActionType::Dbus | ActionType::Moonlight => Intent::Native,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DispatchOutcome {
    Play(String),
    Details(String),
    Launched,
}

/// Resolve a selection: play video in-app, open the detail overlay,
/// or hand a native action to the shell bridge.
pub async fn dispatch(action: &Action) -> Result<DispatchOutcome, String> {
    match classify(action) {
        Intent::PlayVideo(url) => Ok(DispatchOutcome::Play(url)),
        Intent::OpenDetails(id) => Ok(DispatchOutcome::Details(id)),
        Intent::Native => {
            bridge::launch(action).await?;
            Ok(DispatchOutcome::Launched)
        }
    }
}
```
- [ ] Add `pub mod dispatch;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 4 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): action dispatch — play / details overlay / bridge.launch"
```

---

## Task 11: Input registration — window.__HOMEPLAYER_INPUT__ + keyboard fallback

**Files:**
- Create `web/src/input.rs`
- Create `web/tests/input_test.rs`
- Modify `web/src/lib.rs` (add `pub mod input;`)

**Interfaces:**
- Produces:
  - `fn parse_input_event(evt: &JsValue) -> Option<Direction>` — reads `{dir, source}` from the JS object and maps `dir` to `Direction`.
  - `fn key_to_direction(key: &str) -> Option<Direction>` — Arrow keys + Enter(select) + Escape/Backspace(back) + `i`/`I`(info, per spec R7). `parse_input_event` already maps the `dir:"info"` string that shells forward.
  - `fn register_input(on_dir: impl Fn(Direction) + 'static)` — installs `window.__HOMEPLAYER_INPUT__` (called by shells) AND a `keydown` listener (browser fallback), both feeding `on_dir`.
- Consumes: `window.__HOMEPLAYER_INPUT__` contract (shells call it).

Steps:

- [ ] Write `web/tests/input_test.rs` (failing):
```rust
use home_player_web::input::{key_to_direction, parse_input_event};
use home_player_web::nav::Direction;
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn evt(dir: &str, source: &str) -> JsValue {
    let o = js_sys::Object::new();
    js_sys::Reflect::set(&o, &"dir".into(), &dir.into()).unwrap();
    js_sys::Reflect::set(&o, &"source".into(), &source.into()).unwrap();
    o.into()
}

#[wasm_bindgen_test]
fn parses_gamepad_event() {
    assert_eq!(parse_input_event(&evt("up", "gamepad")), Some(Direction::Up));
    assert_eq!(parse_input_event(&evt("select", "cec")), Some(Direction::Select));
    // Spec R7: shells forward gamepad Y / CEC info as dir:"info".
    assert_eq!(parse_input_event(&evt("info", "gamepad")), Some(Direction::Info));
}

#[wasm_bindgen_test]
fn ignores_unknown_dir() {
    assert_eq!(parse_input_event(&evt("twist", "key")), None);
}

#[wasm_bindgen_test]
fn maps_keyboard_keys() {
    assert_eq!(key_to_direction("ArrowDown"), Some(Direction::Down));
    assert_eq!(key_to_direction("Enter"), Some(Direction::Select));
    assert_eq!(key_to_direction("Escape"), Some(Direction::Back));
    assert_eq!(key_to_direction("Backspace"), Some(Direction::Back));
    assert_eq!(key_to_direction("i"), Some(Direction::Info));
    assert_eq!(key_to_direction("I"), Some(Direction::Info));
    assert_eq!(key_to_direction("a"), None);
}
```
- [ ] Run it (expect compile FAIL — `input` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::input`.
- [ ] Create `web/src/input.rs`:
```rust
use crate::nav::Direction;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::KeyboardEvent;

/// Parse a `{dir, source}` event object from window.__HOMEPLAYER_INPUT__.
pub fn parse_input_event(evt: &JsValue) -> Option<Direction> {
    let dir = js_sys::Reflect::get(evt, &JsValue::from_str("dir")).ok()?;
    Direction::from_str(&dir.as_string()?)
}

/// Map a browser keyboard key to a direction.
pub fn key_to_direction(key: &str) -> Option<Direction> {
    match key {
        "ArrowUp" => Some(Direction::Up),
        "ArrowDown" => Some(Direction::Down),
        "ArrowLeft" => Some(Direction::Left),
        "ArrowRight" => Some(Direction::Right),
        "Enter" => Some(Direction::Select),
        "Escape" | "Backspace" => Some(Direction::Back),
        "i" | "I" => Some(Direction::Info),
        _ => None,
    }
}

/// Install the input surface: the global the shell calls, plus a keyboard fallback.
pub fn register_input<F>(on_dir: F)
where
    F: Fn(Direction) + Clone + 'static,
{
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };

    // window.__HOMEPLAYER_INPUT__(evt)
    let cb = on_dir.clone();
    let input_fn = Closure::<dyn Fn(JsValue)>::new(move |evt: JsValue| {
        if let Some(dir) = parse_input_event(&evt) {
            cb(dir);
        }
    });
    let _ = js_sys::Reflect::set(&win, &"__HOMEPLAYER_INPUT__".into(), input_fn.as_ref());
    input_fn.forget();

    // keydown fallback
    let cb2 = on_dir;
    let key_fn = Closure::<dyn Fn(KeyboardEvent)>::new(move |e: KeyboardEvent| {
        if let Some(dir) = key_to_direction(&e.key()) {
            e.prevent_default();
            cb2(dir);
        }
    });
    let _ = win.add_event_listener_with_callback("keydown", key_fn.as_ref().unchecked_ref());
    key_fn.forget();
}
```
- [ ] Add `pub mod input;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 3 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): input registration — __HOMEPLAYER_INPUT__ and keyboard"
```

---

## Task 12: Card components — landscape, landscape-inset, poster

**Files:**
- Create `web/src/components/cards.rs`
- Create `web/src/components/mod.rs`
- Create `web/tests/cards_test.rs`
- Modify `web/src/lib.rs` (add `pub mod components;`)
- Modify `web/styles/app.scss` (card styles, per the v1 card table)

**Interfaces:**
- Produces three Leptos components, dispatched by `CardStyle`:
  - `#[component] fn LandscapeCard(item: Item, base: String, focused: bool)` — backdrop (`image_url`) fills; title+subtitle overlaid; for `Upcoming` shows air date/status badge from metadata.
  - `#[component] fn LandscapeInsetCard(item: Item, base: String, focused: bool)` — backdrop + a progress bar (accent) when `progress` is set; metadata caption.
  - `#[component] fn PosterCard(item: Item, base: String, focused: bool)` — uses `poster_url`; portrait aspect.
  - `#[component] fn Card(item, base, style: CardStyle, focused)` — dispatches to the right one.
  - Helper `fn card_image_src(item: &Item, style: &CardStyle, base: &str) -> Option<String>` — poster styles prefer `poster_url`; landscape styles prefer `image_url`; resolved via `resolve_image_url`. This helper is unit-tested.
- Consumes: `model::{Item, CardStyle}`, `config::resolve_image_url`.

Steps:

- [ ] Write `web/tests/cards_test.rs` (failing — tests the image-source selection logic, which is the load-bearing non-DOM part):
```rust
use home_player_web::components::cards::card_image_src;
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item() -> Item {
    Item {
        id: "i".into(),
        title: "T".into(),
        subtitle: None,
        item_type: ItemType::Episode,
        image_url: Some("/proxy/j/Backdrop".into()),
        poster_url: Some("/proxy/j/Primary".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

#[wasm_bindgen_test]
fn poster_style_uses_poster_url() {
    let src = card_image_src(&item(), &CardStyle::Poster, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Primary");
}

#[wasm_bindgen_test]
fn landscape_style_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::Landscape, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

#[wasm_bindgen_test]
fn landscape_inset_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::LandscapeInset, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}
```
- [ ] Run it (expect compile FAIL — `components` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::components`.
- [ ] Create `web/src/components/mod.rs`:
```rust
pub mod cards;
```
- [ ] Create `web/src/components/cards.rs`:
```rust
use crate::config::resolve_image_url;
use crate::model::{CardStyle, Item, ItemType};
use leptos::*;

/// Choose the image URL for a card based on its row's card style.
pub fn card_image_src(item: &Item, style: &CardStyle, base: &str) -> Option<String> {
    let raw = match style {
        CardStyle::Poster => item.poster_url.as_ref().or(item.image_url.as_ref()),
        CardStyle::Landscape | CardStyle::LandscapeInset => {
            item.image_url.as_ref().or(item.poster_url.as_ref())
        }
    }?;
    Some(resolve_image_url(base, raw))
}

fn badge_text(item: &Item) -> Option<String> {
    if item.item_type == ItemType::Upcoming {
        let status = item.metadata.get("status").and_then(|v| v.as_str());
        let air = item.metadata.get("air_date").and_then(|v| v.as_str());
        match (status, air) {
            (Some(s), _) => Some(s.to_string()),
            (None, Some(a)) => Some(a.to_string()),
            _ => None,
        }
    } else {
        None
    }
}

#[component]
pub fn LandscapeCard(item: Item, base: String, focused: bool) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Landscape, &base);
    let badge = badge_text(&item);
    let cls = if focused { "card landscape focused" } else { "card landscape" };
    view! {
        <div class=cls data-testid="card-landscape">
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            {badge.map(|b| view! { <span class="badge">{b}</span> })}
            <div class="card-caption">
                <span class="card-title">{item.title.clone()}</span>
                {item.subtitle.clone().map(|s| view! { <span class="card-subtitle">{s}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn LandscapeInsetCard(item: Item, base: String, focused: bool) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::LandscapeInset, &base);
    let progress = item.progress;
    let cls = if focused { "card landscape-inset focused" } else { "card landscape-inset" };
    view! {
        <div class=cls data-testid="card-landscape-inset">
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            {progress.map(|p| {
                let pct = format!("{}%", (p * 100.0).round());
                view! { <div class="progress"><div class="progress-fill" style=format!("width:{pct}") /></div> }
            })}
            <div class="card-caption">
                <span class="card-title">{item.title.clone()}</span>
                {item.subtitle.clone().map(|s| view! { <span class="card-subtitle">{s}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn PosterCard(item: Item, base: String, focused: bool) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Poster, &base);
    let cls = if focused { "card poster focused" } else { "card poster" };
    view! {
        <div class=cls data-testid="card-poster">
            {src.map(|s| view! { <img class="card-art" src=s /> })}
            <span class="card-title poster-title">{item.title.clone()}</span>
        </div>
    }
}

#[component]
pub fn Card(item: Item, base: String, style: CardStyle, focused: bool) -> impl IntoView {
    match style {
        CardStyle::Landscape => view! { <LandscapeCard item base focused /> }.into_view(),
        CardStyle::LandscapeInset => view! { <LandscapeInsetCard item base focused /> }.into_view(),
        CardStyle::Poster => view! { <PosterCard item base focused /> }.into_view(),
    }
}
```
- [ ] Add to `web/styles/app.scss` (card visual language, OLED + accent + focus glow):
```scss
.card { position: relative; border-radius: 8px; overflow: hidden; flex: 0 0 auto;
        transition: transform 180ms cubic-bezier(.2,.8,.2,1); background: #0a0a0a; }
.card.focused { transform: scale(1.1); box-shadow: 0 0 0 3px var(--accent), 0 0 24px var(--accent); z-index: 2; }
.card .card-art { width: 100%; height: 100%; object-fit: cover; display: block; }
.card.landscape, .card.landscape-inset { width: 320px; aspect-ratio: 16/9; }
.card.poster { width: 180px; aspect-ratio: 2/3; }
.card-caption { position: absolute; left: 0; right: 0; bottom: 0; padding: .5rem .6rem;
                background: linear-gradient(transparent, rgba(0,0,0,.85)); display: flex; flex-direction: column; }
.card-title { font-weight: 600; font-size: .95rem; }
.card-subtitle { color: var(--text-dim); font-size: .8rem; }
.poster-title { position: absolute; bottom: .4rem; left: .5rem; right: .5rem; }
.badge { position: absolute; top: .4rem; right: .4rem; background: var(--accent); color: #000;
         font-size: .7rem; padding: .1rem .4rem; border-radius: 4px; }
.progress { position: absolute; left: 0; right: 0; bottom: 0; height: 4px; background: rgba(255,255,255,.2); }
.progress-fill { height: 100%; background: var(--accent); }
```
- [ ] Add `pub mod components;` to `web/src/lib.rs`.
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 3 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): three card components and v1 card visual language"
```

---

## Task 13: ContentRow + HeroBanner components

**Files:**
- Create `web/src/components/row.rs`
- Create `web/src/components/hero.rs`
- Modify `web/src/components/mod.rs`
- Modify `web/styles/app.scss` (row + hero styles)

**Interfaces:**
- Produces:
  - `#[component] fn ContentRow(row: Row, base: String, active: bool, focused_col: usize)` — row title + horizontal card list; passes `focused = active && idx == focused_col` to each `Card`; title highlights when `active`.
  - `#[component] fn HeroBanner(item: Item, base: String, focused: bool, on_details: Callback<()>)` — full-width backdrop (`image_url`), left gradient fade, logo (`logo_url`) or title fallback, subtitle, progress bar, Play/Resume + Details buttons. The "Details" button's `on:click` calls `on_details` to open the detail overlay (spec R7).
- Consumes: `components::cards::Card`, `model::{Row, Item}`, `config::resolve_image_url`.

Steps:

- [ ] These are DOM-coupled; keep them thin (per the test story). Add `pub mod row;` and `pub mod hero;` to `web/src/components/mod.rs`:
```rust
pub mod cards;
pub mod row;
pub mod hero;
```
- [ ] Create `web/src/components/row.rs`:
```rust
use crate::components::cards::Card;
use crate::model::Row;
use leptos::*;

#[component]
pub fn ContentRow(row: Row, base: String, active: bool, focused_col: usize) -> impl IntoView {
    let title_cls = if active { "row-title active" } else { "row-title" };
    let style = row.card_style.clone();
    let items = row.items.clone();
    view! {
        <section class="content-row" data-testid="content-row">
            <h2 class=title_cls>{row.title.clone()}</h2>
            <div class="row-track">
                {items.into_iter().enumerate().map(|(idx, item)| {
                    let focused = active && idx == focused_col;
                    view! { <Card item base=base.clone() style=style.clone() focused /> }
                }).collect_view()}
            </div>
        </section>
    }
}
```
- [ ] Create `web/src/components/hero.rs`:
```rust
use crate::config::resolve_image_url;
use crate::model::Item;
use leptos::*;

#[component]
pub fn HeroBanner(item: Item, base: String, focused: bool, on_details: Callback<()>) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let progress = item.progress;
    let resume_label = if matches!(progress, Some(p) if p > 0.0) { "Resume" } else { "Play" };
    let cls = if focused { "hero focused" } else { "hero" };
    view! {
        <header class=cls data-testid="hero">
            {backdrop.map(|s| view! { <img class="hero-art" src=s /> })}
            <div class="hero-fade"></div>
            <div class="hero-content">
                {match logo {
                    Some(l) => view! { <img class="hero-logo" src=l /> }.into_view(),
                    None => view! { <h1 class="hero-title">{item.title.clone()}</h1> }.into_view(),
                }}
                {item.subtitle.clone().map(|s| view! { <p class="hero-subtitle">{s}</p> })}
                {progress.map(|p| {
                    let pct = format!("{}%", (p * 100.0).round());
                    view! { <div class="hero-progress"><div class="hero-progress-fill" style=format!("width:{pct}") /></div> }
                })}
                <div class="hero-actions">
                    <button class="hero-btn primary" data-testid="hero-play">{resume_label}</button>
                    <button class="hero-btn" data-testid="hero-details"
                        on:click=move |_| on_details.call(())>"Details"</button>
                </div>
            </div>
        </header>
    }
}
```
- [ ] Add to `web/styles/app.scss`:
```scss
.content-row { padding: 1rem 0 1.5rem; }
.row-title { margin: 0 0 .6rem 2rem; font-size: 1.1rem; color: var(--text-dim); }
.row-title.active { color: var(--text); }
.row-track { display: flex; gap: 1rem; padding: 0 2rem; overflow-x: auto; scroll-behavior: smooth; }
.hero { position: relative; width: 100%; height: 40vh; overflow: hidden; }
.hero-art { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
.hero-fade { position: absolute; inset: 0;
             background: linear-gradient(90deg, rgba(0,0,0,.9) 0%, rgba(0,0,0,.4) 40%, transparent 70%); }
.hero-content { position: absolute; left: 2rem; bottom: 2rem; max-width: 40%; }
.hero-logo { max-width: 320px; max-height: 120px; }
.hero-title { font-size: 2.4rem; margin: 0; }
.hero-subtitle { color: var(--text-dim); }
.hero-progress { width: 220px; height: 4px; background: rgba(255,255,255,.25); border-radius: 2px; }
.hero-progress-fill { height: 100%; background: var(--accent); border-radius: 2px; }
.hero-actions { margin-top: 1rem; display: flex; gap: .8rem; }
.hero-btn { padding: .6rem 1.4rem; border: none; border-radius: 6px; font-weight: 600;
            background: rgba(255,255,255,.15); color: var(--text); cursor: pointer; }
.hero-btn.primary { background: var(--accent); color: #000; }
.hero.focused .hero-btn.primary { box-shadow: 0 0 0 3px #fff; }
```
- [ ] Build (DOM components compile-checked; no new unit test):
```bash
cd web && cargo build --target wasm32-unknown-unknown
```
Expected: `Finished` with no errors.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): ContentRow and HeroBanner components"
```

---

## Task 14: Detail overlay component

**Files:**
- Create `web/src/components/overlay.rs`
- Create `web/tests/overlay_test.rs`
- Modify `web/src/components/mod.rs`
- Modify `web/styles/app.scss` (overlay styles)

**Interfaces:**
- Produces:
  - `fn metadata_lines(item: &Item) -> Vec<String>` — formats year / runtime / status / air_date from `metadata` for display (pure, unit-tested).
  - `#[component] fn DetailOverlay(item: Item, base: String, on_close: Callback<()>, on_play: Callback<()>)` — frosted-glass panel (backdrop blur), backdrop art, full metadata, Play + Close actions; per v1 "Back closes overlay".
- Consumes: `model::Item`, `config::resolve_image_url`.

Steps:

- [ ] Write `web/tests/overlay_test.rs` (failing — pure metadata formatting):
```rust
use home_player_web::components::overlay::metadata_lines;
use home_player_web::model::{Action, ActionType, Item, ItemType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item_with(meta: serde_json::Value) -> Item {
    Item {
        id: "i".into(), title: "T".into(), subtitle: None, item_type: ItemType::Movie,
        image_url: None, poster_url: None, logo_url: None, progress: None,
        metadata: meta,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

#[wasm_bindgen_test]
fn formats_year_and_runtime() {
    let it = item_with(serde_json::json!({"year": 2025, "runtime_minutes": 52}));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"2025".to_string()));
    assert!(lines.contains(&"52 min".to_string()));
}

#[wasm_bindgen_test]
fn formats_status_and_air_date() {
    let it = item_with(serde_json::json!({"status": "downloaded", "air_date": "2025-03-15"}));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"downloaded".to_string()));
    assert!(lines.contains(&"2025-03-15".to_string()));
}

#[wasm_bindgen_test]
fn empty_metadata_yields_no_lines() {
    let it = item_with(serde_json::Value::Null);
    assert!(metadata_lines(&it).is_empty());
}
```
- [ ] Run it (expect compile FAIL — `overlay` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0432]: unresolved import home_player_web::components::overlay`.
- [ ] Add `pub mod overlay;` to `web/src/components/mod.rs`.
- [ ] Create `web/src/components/overlay.rs`:
```rust
use crate::config::resolve_image_url;
use crate::model::Item;
use leptos::*;

/// Human-readable metadata lines for the detail overlay.
pub fn metadata_lines(item: &Item) -> Vec<String> {
    let mut lines = Vec::new();
    let m = &item.metadata;
    if let Some(y) = m.get("year").and_then(|v| v.as_i64()) {
        lines.push(y.to_string());
    }
    if let Some(r) = m.get("runtime_minutes").and_then(|v| v.as_i64()) {
        lines.push(format!("{r} min"));
    }
    if let Some(s) = m.get("status").and_then(|v| v.as_str()) {
        lines.push(s.to_string());
    }
    if let Some(a) = m.get("air_date").and_then(|v| v.as_str()) {
        lines.push(a.to_string());
    }
    lines
}

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let lines = metadata_lines(&item);
    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {backdrop.map(|s| view! { <img class="overlay-art" src=s /> })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {item.subtitle.clone().map(|s| view! { <p class="overlay-subtitle">{s}</p> })}
                    <ul class="overlay-meta">
                        {lines.into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    <div class="overlay-actions">
                        <button class="hero-btn primary" data-testid="overlay-play"
                            on:click=move |_| on_play.call(())>"Play"</button>
                        <button class="hero-btn" data-testid="overlay-close"
                            on:click=move |_| on_close.call(())>"Close"</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
```
- [ ] Add to `web/styles/app.scss`:
```scss
.overlay-scrim { position: fixed; inset: 0; background: rgba(0,0,0,.6);
                 backdrop-filter: blur(18px); display: flex; align-items: center; justify-content: center; z-index: 10; }
.overlay-panel { position: relative; width: 70vw; max-width: 1000px; border-radius: 14px;
                 overflow: hidden; background: rgba(20,20,20,.7); }
.overlay-art { width: 100%; height: 40vh; object-fit: cover; }
.overlay-body { padding: 1.5rem 2rem 2rem; }
.overlay-title { margin: 0; }
.overlay-subtitle { color: var(--text-dim); }
.overlay-meta { list-style: none; padding: 0; display: flex; gap: 1rem; color: var(--text-dim); }
.overlay-actions { margin-top: 1.2rem; display: flex; gap: .8rem; }
```
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 3 passed`.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): frosted-glass detail overlay"
```

---

## Task 15: Player overlay component (<video> + hls.js)

**Files:**
- Create `web/src/components/player_view.rs`
- Modify `web/src/components/mod.rs`
- Modify `web/styles/app.scss` (player styles)

**Interfaces:**
- Produces: `#[component] fn PlayerView(url: String, on_close: Callback<()>)` — full-screen `<video controls autoplay>`; on mount, calls `player::attach_source` with the resolved url via a `NodeRef`; Close button + back handling delegated to the parent.
- Consumes: `player::attach_source`.

Steps:

- [ ] Add `pub mod player_view;` to `web/src/components/mod.rs`.
- [ ] Create `web/src/components/player_view.rs`:
```rust
use crate::player::attach_source;
use leptos::*;
use leptos::html::Video;
use web_sys::HtmlVideoElement;

#[component]
pub fn PlayerView(url: String, on_close: Callback<()>) -> impl IntoView {
    let video_ref: NodeRef<Video> = create_node_ref();
    let url_for_effect = url.clone();
    create_effect(move |_| {
        if let Some(el) = video_ref.get() {
            let video: HtmlVideoElement = el.unchecked_into();
            attach_source(&video, &url_for_effect);
        }
    });
    view! {
        <div class="player-scrim" data-testid="player">
            <video node_ref=video_ref class="player-video" controls autoplay=true playsinline=true />
            <button class="player-close" data-testid="player-close"
                on:click=move |_| on_close.call(())>"Close"</button>
        </div>
    }
}
```
- [ ] Add to `web/styles/app.scss`:
```scss
.player-scrim { position: fixed; inset: 0; background: #000; z-index: 20; }
.player-video { width: 100%; height: 100%; object-fit: contain; background: #000; }
.player-close { position: absolute; top: 1rem; right: 1rem; }
```
- [ ] Build (compile check):
```bash
cd web && cargo build --target wasm32-unknown-unknown
```
Expected: `Finished` with no errors.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): full-screen video player view with hls.js attach"
```

---

## Task 16: App shell — wire state, rows, hero, focus, dispatch, overlays

**Files:**
- Modify `web/src/lib.rs` (replace the placeholder `App` with the real one)
- Create `web/tests/app_state_test.rs`

**Interfaces:**
- Produces:
  - `fn focus_grid(rows: &[Row]) -> Grid` — builds `nav::Grid` from the visible rows (one length per row). Pure, unit-tested.
  - `fn selected_action(rows: &[Row], focus: Focus) -> Option<Action>` — resolves the action of the currently focused item (or the hero item when `on_hero`). Pure, unit-tested.
  - `fn focused_item(rows: &[Row], focus: Focus) -> Option<Item>` — the currently focused item (hero item when `on_hero`). Used by `Info` to know what to open. Pure, unit-tested.
  - The real `App` component: on mount installs the bridge stub, registers input, fetches rows with `host_capabilities()` (which always includes `details`), selects the hero, subscribes to live updates (`/ws` refetch signal → re-fetch `GET /rows`, spec R6); renders Hero + rows; moves focus on directional input; on `Select` dispatches per the R5 table (`Play(url)` opens `PlayerView`, `Details(id)` opens `DetailOverlay`, `Launched` is a bridge call); on `Info` opens `DetailOverlay` for the focused item (spec R7); the hero "Details" button's `on:click` also opens `DetailOverlay`; on `Back` closes the topmost overlay.
- Consumes: every module above.

Steps:

- [ ] Write `web/tests/app_state_test.rs` (failing — pure selectors only):
```rust
use home_player_web::model::{ActionType, Row};
use home_player_web::nav::Focus;
use home_player_web::{focus_grid, focused_item, selected_action};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn rows() -> Vec<Row> {
    serde_json::from_str(r#"[
      {"id":"continue-watching","title":"C","card_style":"landscape-inset","priority":10,
       "items":[
         {"id":"a","title":"A","type":"movie","progress":0.3,"action":{"type":"url","value":"u1"}},
         {"id":"b","title":"B","type":"movie","action":{"type":"exec","value":"firefox"}}
       ]},
      {"id":"apps","title":"Apps","card_style":"poster","priority":80,
       "items":[{"id":"c","title":"C","type":"app","action":{"type":"exec","value":"kate"}}]}
    ]"#).unwrap()
}

#[wasm_bindgen_test]
fn grid_reflects_row_lengths() {
    let g = focus_grid(&rows());
    // row 0 has 2 items, row 1 has 1 item
    let f = Focus { row: 0, col: 1, on_hero: false };
    // moving right clamps at col 1 (len 2 -> max 1)
    assert_eq!(home_player_web::nav::move_focus(&g, f, home_player_web::nav::Direction::Right).col, 1);
}

#[wasm_bindgen_test]
fn selected_action_for_focused_card() {
    let f = Focus { row: 0, col: 1, on_hero: false };
    let a = selected_action(&rows(), f).unwrap();
    assert_eq!(a.action_type, ActionType::Exec);
    assert_eq!(a.value, "firefox");
}

#[wasm_bindgen_test]
fn selected_action_on_hero_uses_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    // hero selection -> continue-watching in-progress item "a"
    let a = selected_action(&rows(), f).unwrap();
    assert_eq!(a.value, "u1");
}

#[wasm_bindgen_test]
fn focused_item_returns_card_under_focus() {
    // Used by Info (spec R7) to know which item's overlay to open.
    let f = Focus { row: 0, col: 1, on_hero: false };
    assert_eq!(focused_item(&rows(), f).unwrap().id, "b");
}

#[wasm_bindgen_test]
fn focused_item_on_hero_returns_hero_item() {
    let f = Focus { row: 0, col: 0, on_hero: true };
    assert_eq!(focused_item(&rows(), f).unwrap().id, "a");
}
```
- [ ] Run it (expect compile FAIL — `focus_grid`/`selected_action` missing):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `error[E0425]: cannot find function focus_grid`.
- [ ] Replace the body of `web/src/lib.rs` (keep all `pub mod` declarations; add the selectors and the real `App`):
```rust
pub mod api;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod hero;
pub mod input;
pub mod live;
pub mod model;
pub mod nav;
pub mod player;

use crate::components::hero::HeroBanner;
use crate::components::overlay::DetailOverlay;
use crate::components::player_view::PlayerView;
use crate::components::row::ContentRow;
use crate::config::backend_base_url;
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::select_hero;
use crate::model::{Action, Item, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use leptos::*;
use wasm_bindgen_futures::spawn_local;

/// Build the spatial-nav grid from visible rows (one entry per row, its item count).
pub fn focus_grid(rows: &[Row]) -> Grid {
    Grid::new(rows.iter().map(|r| r.items.len()).collect())
}

/// The currently focused item (hero item when on_hero). Used by Info (spec R7).
pub fn focused_item(rows: &[Row], focus: Focus) -> Option<Item> {
    if focus.on_hero {
        return select_hero(rows);
    }
    rows.get(focus.row)?.items.get(focus.col).cloned()
}

/// Resolve the action of the currently focused item (hero item when on_hero).
pub fn selected_action(rows: &[Row], focus: Focus) -> Option<Action> {
    focused_item(rows, focus).map(|i| i.action)
}

#[component]
pub fn App() -> impl IntoView {
    bridge::install_browser_stub_if_absent();
    let base = backend_base_url();
    let caps = bridge::host_capabilities();

    let rows = create_rw_signal(Vec::<Row>::new());
    let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: true });
    let playing = create_rw_signal(None::<String>);
    let overlay = create_rw_signal(None::<crate::model::Item>);

    // Initial fetch.
    {
        let base = base.clone();
        let caps = caps.clone();
        spawn_local(async move {
            if let Ok(r) = api::fetch_rows(&base, &caps).await {
                rows.set(r);
            }
        });
    }

    // Live updates.
    {
        let base = base.clone();
        let caps = caps.clone();
        live::spawn_live_updates(base, caps, move |r| rows.set(r));
    }

    // Input handling.
    {
        input::register_input(move |dir| {
            match dir {
                Direction::Back => {
                    if playing.get_untracked().is_some() {
                        playing.set(None);
                    } else if overlay.get_untracked().is_some() {
                        overlay.set(None);
                    }
                }
                Direction::Info => {
                    // Spec R7: open the detail overlay for the focused item.
                    let current = rows.get_untracked();
                    if let Some(item) = focused_item(&current, focus.get_untracked()) {
                        overlay.set(Some(item));
                    }
                }
                Direction::Select => {
                    let current = rows.get_untracked();
                    let f = focus.get_untracked();
                    // Hold onto the focused item so a `details` outcome opens its overlay.
                    let item = focused_item(&current, f);
                    if let Some(action) = item.as_ref().map(|i| i.action.clone()) {
                        spawn_local(async move {
                            match dispatch(&action).await {
                                Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
                                // Spec R5: `details` opens the detail overlay (resolved to the focused item).
                                Ok(DispatchOutcome::Details(_id)) => {
                                    if let Some(it) = item {
                                        overlay.set(Some(it));
                                    }
                                }
                                Ok(DispatchOutcome::Launched) => {}
                                Err(e) => leptos::logging::error!("dispatch failed: {e}"),
                            }
                        });
                    }
                }
                d => {
                    let grid = focus_grid(&rows.get_untracked());
                    focus.set(move_focus(&grid, focus.get_untracked(), d));
                }
            }
        });
    }

    let base_for_view = base.clone();
    view! {
        <main id="home-player-root" data-testid="root">
            {move || {
                let rs = rows.get();
                let f = focus.get();
                let base = base_for_view.clone();
                let hero_item = select_hero(&rs);
                view! {
                    {hero_item.map(|hi| {
                        // Spec R7: hero "Details" button opens the detail overlay.
                        let hi_for_details = hi.clone();
                        view! {
                            <HeroBanner item=hi base=base.clone() focused=f.on_hero
                                on_details=Callback::new(move |_| overlay.set(Some(hi_for_details.clone()))) />
                        }
                    })}
                    {rs.into_iter().enumerate().map(|(idx, row)| {
                        let active = !f.on_hero && f.row == idx;
                        let col = if active { f.col } else { 0 };
                        view! { <ContentRow row base=base.clone() active focused_col=col /> }
                    }).collect_view()}
                }
            }}
            {move || overlay.get().map(|item| {
                let base = base.clone();
                view! {
                    <DetailOverlay
                        item
                        base
                        on_close=Callback::new(move |_| overlay.set(None))
                        on_play=Callback::new(move |_| {
                            if let Some(it) = overlay.get_untracked() {
                                if let crate::model::ActionType::Url = it.action.action_type {
                                    playing.set(Some(it.action.value.clone()));
                                    overlay.set(None);
                                }
                            }
                        })
                    />
                }
            })}
            {move || playing.get().map(|url| view! {
                <PlayerView url on_close=Callback::new(move |_| playing.set(None)) />
            })}
        </main>
    }
}
```
- [ ] Run the test (expect PASS):
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: `test result: ok. 5 passed`.
- [ ] Run the full build (all modules compile together):
```bash
cd web && cargo build --target wasm32-unknown-unknown
```
Expected: `Finished` with no errors.
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): wire App — rows, hero, focus, dispatch, overlays, player"
```

---

## Task 17: Full test suite + Trunk release build verification

**Files:**
- Create `web/README.md`
- Modify `web/index.html` (only if a missing asset surfaced during build)

**Interfaces:**
- Produces: documented build/test commands; a verified `trunk build --release` artifact in `web/dist/`.
- Consumes: all prior tasks.

Steps:

- [ ] Run the entire wasm test suite headless and confirm all green:
```bash
cd web && cargo test --target wasm32-unknown-unknown
```
Expected: every test file reports `test result: ok.` with 0 failed (model 3, config 4, bridge 3, nav 8, hero 6, api 1, live 4, player 2, dispatch 4, cards 3, overlay 3, app_state 5).
- [ ] Verify a production build (requires `trunk` and `wasm-bindgen-cli` installed; document the install in the README):
```bash
cd web && trunk build --release
```
Expected: `dist/` produced with `index.html`, a `*.wasm`, and `*.js`; no errors.
- [ ] Create `web/README.md`:
```markdown
# home-player-web

The single source-of-truth Home Player UI: a Leptos (Rust → WASM) app rendering the
Netflix-style homescreen. Hosted by the Tauri shells (`../shell`) or run standalone in a browser.

## Prerequisites

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk
cargo install wasm-bindgen-cli
# headless test runner (one of):
#   geckodriver (Firefox)  or  chromedriver (Chrome)
```

## Develop

```bash
trunk serve        # http://127.0.0.1:8085
```

Point at a backend by setting the global before load (Trunk: edit index.html or inject):
`window.__HOMEPLAYER_BACKEND__ = "http://127.0.0.1:9600"` (default).

## Test

```bash
cargo test --target wasm32-unknown-unknown    # runs wasm-bindgen-test in a headless browser
```

## Build for shells

```bash
trunk build --release   # outputs dist/, consumed by ../shell (Tauri)
```

## Contracts (do not diverge)

- Backend: `GET /rows`, `GET /rows/{id}` with header `X-Client-Capabilities`
  (comma-separated subset of `play_video,exec,dbus,moonlight,details`; `details` is
  universally supported and always sent); resolved `action.type ∈ {url,exec,dbus,moonlight,details}`;
  `url` values are real HTTP(S) URLs through `${backend}/stream/...`. `WebSocket /ws`
  broadcasts a bare refetch signal `{type:"rows_updated"}` (NO rows) — on receipt re-fetch
  `GET /rows` with the capability header. Images at `${backend}/proxy/...`.
- Dispatch: `url`→`<video>`/hls.js; `details`→detail overlay; `exec|dbus|moonlight`→`bridge.launch(action)`.
- Bridge (`window.__HOMEPLAYER_BRIDGE__`): `capabilities()`, `launch(action)`,
  `pickGpuProfile(gameId)`. Input: shells call `window.__HOMEPLAYER_INPUT__({dir, source})`
  with `dir ∈ {up,down,left,right,select,back,info}` (`info` opens the detail overlay).
- Browser with no shell: stub bridge advertising only `["play_video"]`; the UI always
  adds `details` to its capability set regardless.
```
- [ ] Commit:
```bash
git add web && git commit -m "feat(web): README and verified release build"
```

---

## Notes for the implementer

- Every `cargo test`/`cargo build` runs with `--target wasm32-unknown-unknown`. `wasm-bindgen-test` needs a headless browser driver (`geckodriver` or `chromedriver`) on `PATH`; set `WASM_BINDGEN_TEST_TIMEOUT` if the first compile is slow.
- DOM-coupled components (Hero, Row, Cards visual structure, Overlay panel, PlayerView) are intentionally thin: their pure decision logic (`card_image_src`, `metadata_lines`, `select_hero`, `move_focus`, `classify`, `focus_grid`, `selected_action`, `focused_item`, `is_refetch_signal`, `is_hls`, capability/header/url helpers) is unit-tested; the JSX-like `view!` glue is exercised by the release build compile + manual `trunk serve` against a real backend.
- The WebKitGTK HW-decode spike and the gamepad/CEC latency validation from the reframe spec's Risks belong to the shell plans (D/E) running this UI; this plan delivers the UI and the input/bridge seams those spikes exercise.
- Keep the capability strings (`play_video,exec,dbus,moonlight,details`), header name, action shape (`type ∈ {url,exec,dbus,moonlight,details}`), `/ws` refetch-signal shape (`{type:"rows_updated"}`, no rows), input `dir` vocab (`up,down,left,right,select,back,info`), and bridge/input globals EXACTLY as written — Plans B/D/E are coded against these literals (spec amendments R5/R6/R7).
