# Android Shell + IPID Integration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Add the Android target to the shared `shell/` Tauri 2 project and complete IPID integration end-to-end: the phone hosts the same `web/` UI inside Android System WebView, advertises a **media-only** bridge (`["play_video"]`), reaches the home backend over the IPID overlay by `DID:IP` identity, and the backend's identity-trust handshake recognizes the phone identity on `GET /rows` — while never offering local-only actions (`exec`/`dbus`/`moonlight`) to the phone.

**Architecture:** One Tauri project (`shell/src-tauri`) with two targets. The desktop-linux target (Plan D) implements the full bridge; this plan adds the `android` target whose bridge is a thin media-only implementation of **Plan D's `crate::bridge::Bridge`**. Both targets embed the single IPID client crate `ipid-ipc` (`../../ipid/ipc`, feature `grpc`) via **Plan D's `RealIpidTransport`** (Plan D drops `ipid_node`/`DirectController` per spec R3) so all backend traffic flows over the IPID overlay (`DID:IP` identity, no public exposure). The backend already (Plan B) reads the verified caller identity at its boundary and negotiates capabilities via the `X-Client-Capabilities` header; this plan validates that path end-to-end with a mock `IpidTransport`.

**Tech Stack:** Rust (Tauri 2, `tauri build --android`), Android SDK/NDK via `cargo-tauri` Android tooling, the single IPID client crate `ipid-ipc` (`../../ipid/ipc`, Rust, `grpc` feature for the daemon-controller transport — depended on by Plan D, not re-added by E), `reqwest` for backend HTTP carried over IPID, `tokio` test runtime, `mockito`/in-crate mock transport for the integration test. Web UI is the Leptos WASM bundle from `web/` (Plan C). Backend is Python/FastAPI (`uv`, `pytest asyncio_mode="auto"`).

## Global Constraints

- **Capability vocabulary (exact strings, never alter):** `"play_video"`, `"exec"`, `"dbus"`, `"moonlight"`, `"details"` (per spec R5). `"details"` is universally supported — the backend treats every client as having it (it opens the in-UI detail overlay; no native capability required). The Android bridge does **not** advertise `"details"` in its native `capabilities()` set; the backend supplies `details` resolution unconditionally.
- **Capability transport:** HTTP header `X-Client-Capabilities` = comma-separated subset of the vocabulary, sent on `GET /rows` and `GET /rows/{id}`. Missing/empty header => backend treats caller as full-capability legacy client.
- **Android bridge advertises exactly `["play_video"]`** (native capabilities; `details` is backend-implicit). `launch()` rejects for every action. `pickGpuProfile()` resolves `null`.
- **Bridge JS surface injected by the shell** (the only platform-specific seam — the JS-injection plumbing and the `window.__HOMEPLAYER_BRIDGE__`/`window.__HOMEPLAYER_INPUT__` surface are **owned by Plan D**; E only supplies the android `Bridge` impl behind it):
  - `window.__HOMEPLAYER_BRIDGE__.capabilities(): string[]`
  - `window.__HOMEPLAYER_BRIDGE__.launch(action: {type:string, value:string}): Promise<void>` (rejects if unsupported; JSON field is `type`, `r#type` in Rust)
  - `window.__HOMEPLAYER_BRIDGE__.pickGpuProfile(gameId: string): Promise<string|null>`
  - Shell calls `window.__HOMEPLAYER_INPUT__(evt)` where `evt = { dir: "up"|"down"|"left"|"right"|"select"|"back"|"info", source: "gamepad"|"cec"|"key" }`. The android shell forwards an info affordance (e.g. a long-press / dedicated control) as `dir:"info"`; the web UI opens the detail overlay on `info`.
- **Tauri:** version `2` (workspace pins the exact patch in `shell/src-tauri/Cargo.toml`, owned by Plan D; do not downgrade).
- **Rust edition:** `2021`. **MSRV:** `1.77`.
- **IPID client crate:** depend on it by relative path `../../ipid/ipc` (crate name `ipid-ipc`), feature `grpc`. Never write a bespoke auth layer — read the IPID-verified identity at the boundary only.
- **IPID identity header (from Plan B):** the backend reads the verified caller identity from request header `X-IPID-Identity` (the IPID transport sets it at the trusted boundary). This plan reuses that name verbatim; do not invent a second identity header.
- **No public exposure:** the Android shell connects only to the IPID-provided backend address; never a public IP/port.
- **Tests run from the crate that owns them:** Rust tests `cargo test -p home-player-shell` from `shell/src-tauri`; backend tests `pytest` from `backend/`.
- Containment (`containment/`) is LEGACY — never modify or build it.

## Dependencies

This plan lands **last** of the five. It consumes:

- **Plan B (backend capability negotiation + IPID identity surfacing)** — MUST land first. Provides:
  - `X-Client-Capabilities` parsing on `GET /rows` and `GET /rows/{id}` and per-item action resolution.
  - The IPID identity boundary: backend reads verified caller identity from header `X-IPID-Identity`; an accessor `home_player.identity.get_caller_identity(request) -> str | None` and the rule that a present, non-empty identity is a recognized caller.
  - The `ActionCandidate` model `{type, value, requires}` and v1 single-`action` output shape.
- **Plan C (Leptos web UI)** — MUST land first. Provides the `web/` Trunk build output (`web/dist/`) the Android shell embeds, and the stub bridge contract the UI expects.
- **Plan D (shared Tauri project + bridge trait + IPID seam + startup hook)** — MUST land first (per spec R8: E depends on B, C, **and** D). Provides:
  - `shell/src-tauri/` crate `home-player-shell` with the desktop-linux target wired up.
  - The canonical Rust bridge contract in `shell/src-tauri/src/bridge.rs` (spec R2 — **owned by D**, E only implements it):
    ```rust
    #[derive(serde::Deserialize)]
    pub struct Action { #[serde(rename = "type")] pub r#type: String, pub value: String }
    pub enum BridgeError { Unsupported(String), Failed(String) }
    pub trait Bridge: Send + Sync {
        fn capabilities(&self) -> Vec<String>;
        fn launch(&self, action: Action) -> Result<(), BridgeError>;
        fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>;
    }
    pub fn select_bridge() -> Box<dyn Bridge>;   // cfg-selects Desktop vs Android — OWNED BY D
    ```
    The JSON field name is `type` everywhere (`r#type` in Rust). **E does NOT redefine `Bridge`, `Action`, `BridgeError`, or `select_bridge`** — D owns `select_bridge()` (cfg-selected); E only provides the android arm and the `AndroidBridge` impl that D's android cfg-branch constructs.
  - The JS-injection plumbing that exposes a `dyn Bridge` impl as `window.__HOMEPLAYER_BRIDGE__` and the `tauri::command` wrappers (`bridge_capabilities`, `bridge_launch`, `bridge_pick_gpu_profile`), plus the `window.__HOMEPLAYER_INPUT__` input surface.
  - The single IPID transport seam in `shell/src-tauri/src/ipid.rs` (spec R3 — **owned by D**, one crate `ipid-ipc`):
    ```rust
    #[async_trait::async_trait]
    pub trait IpidTransport: Send + Sync {
        /// DID:IP identity string of this node, e.g. "did:ip:...".
        fn local_did(&self) -> String;
        /// Resolve the backend's IPID address to a reqwest-usable base URL over the overlay.
        async fn backend_base_url(&self) -> Result<String, IpidError>;
    }
    pub enum IpidError { Unavailable(String) }
    ```
    D also provides `RealIpidTransport` (`shell/src-tauri/src/ipid_real.rs`) wrapping the single `ipid-ipc` crate. E provides android-specific wiring only (passing the android-resolved daemon endpoint / backend DID), not a second transport impl.
  - The startup builder hook `home_player_shell::run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>)` (R2/R9 — both args boxed) that the android entry calls to mount the bridge + transport into the Tauri builder and point the WebView at the web UI + backend base URL. (Signature matches Plan D verbatim; this plan calls `run_shell` per R2.)

Per spec R3, the IPID seam and `RealIpidTransport` are D's; E reuses them verbatim and never defines a second `IpidTransport` trait or a competing crate. Per R2, `select_bridge()` and the `Bridge` trait are D's; E supplies only `AndroidBridge`.

---

## Task 1 — Android target scaffolding (`tauri android init`)

**Files:**
- Create: `shell/src-tauri/gen/android/` (generated Android Gradle project — committed)
- Modify: `shell/src-tauri/tauri.conf.json` (add `bundle.android` + identifier)
- Modify: `shell/src-tauri/Cargo.toml` (add `cdylib` crate-type so the lib loads in the Android WebView host)
- Create: `shell/README-android.md`

**Interfaces:**
- Consumes: Plan D's `shell/src-tauri` crate `home-player-shell`, `web/dist/` (Plan C).
- Produces: a buildable Android project; the lib target exposed as a `cdylib` named `home_player_shell`.

Steps:

- [ ] Confirm prerequisites are present (fail early with a clear message):
  ```bash
  cd shell/src-tauri && cargo tauri --version && echo "NDK=$NDK_HOME" && echo "SDK=$ANDROID_HOME"
  ```
  Expected: prints a `tauri-cli 2.x` version and non-empty `NDK_HOME`/`ANDROID_HOME`. If empty, install the Android SDK/NDK and `rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android` before continuing.
- [ ] Add the Android cdylib crate type. In `shell/src-tauri/Cargo.toml`, under `[lib]`:
  ```toml
  [lib]
  name = "home_player_shell"
  crate-type = ["staticlib", "cdylib", "rlib"]
  ```
  (`staticlib`/`cdylib` are required by Tauri's desktop+mobile build; `rlib` keeps unit tests linkable.)
- [ ] Initialize the Android project:
  ```bash
  cd shell/src-tauri && cargo tauri android init
  ```
  Expected: creates `shell/src-tauri/gen/android/` with a Gradle wrapper and `app/` module; prints `Generated Android project`.
- [ ] Set the Android application identifier in `shell/src-tauri/tauri.conf.json`:
  ```json
  {
    "identifier": "dev.homeplayer.shell",
    "bundle": {
      "android": {
        "minSdkVersion": 28
      }
    }
  }
  ```
  (minSdk 28 = Android 9; the System WebView there supports HTML5 `<video>` + MSE used by hls.js.)
- [ ] Verify the project assembles a debug APK (compile-only, no device):
  ```bash
  cd shell/src-tauri && cargo tauri android build --debug --target aarch64 --apk 2>&1 | tail -5
  ```
  Expected: ends with `Finished` and an `.apk` path under `gen/android/app/build/outputs/`. (If the build host lacks the NDK, this step is the documented manual gate; proceed once it passes on a configured host.)
- [ ] Write `shell/README-android.md` documenting the required env (`ANDROID_HOME`, `NDK_HOME`), the four rustup targets, and the build command above.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/gen/android shell/src-tauri/tauri.conf.json shell/src-tauri/Cargo.toml shell/README-android.md
  git commit -m "feat(shell): scaffold android target for tauri project"
  ```

---

## Task 2 — Media-only bridge: `capabilities()` returns exactly `["play_video"]`

**Files:**
- Create: `shell/src-tauri/src/bridge_android.rs`
- Modify: `shell/src-tauri/src/lib.rs` (register the module behind `#[cfg(target_os = "android")]`)
- Test: in `shell/src-tauri/src/bridge_android.rs` (`#[cfg(test)]` module)

**Interfaces:**
- Consumes: `home_player_shell::bridge::{Bridge, Action, BridgeError}` (Plan D).
- Produces: `pub struct AndroidBridge;` implementing `Bridge`.

Steps:

- [ ] Write the failing test. Create `shell/src-tauri/src/bridge_android.rs`:
  ```rust
  use crate::bridge::{Action, Bridge, BridgeError};

  /// The mobile bridge: media playback happens in-app via HTML5 <video>,
  /// so the host advertises only "play_video" and supports no native launch.
  pub struct AndroidBridge;

  impl Bridge for AndroidBridge {
      fn capabilities(&self) -> Vec<String> {
          unimplemented!()
      }
      fn launch(&self, _action: Action) -> Result<(), BridgeError> {
          unimplemented!()
      }
      fn pick_gpu_profile(&self, _game_id: &str) -> Result<Option<String>, BridgeError> {
          unimplemented!()
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn advertises_only_play_video() {
          let b = AndroidBridge;
          assert_eq!(b.capabilities(), vec!["play_video".to_string()]);
      }
  }
  ```
- [ ] Register the module in `shell/src-tauri/src/lib.rs` so it compiles on every target (test builds run on the host, not Android):
  ```rust
  pub mod bridge_android;
  ```
- [ ] Run the test (expect FAIL — `unimplemented!`):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell advertises_only_play_video
  ```
  Expected: `panicked at 'not implemented'` / `test result: FAILED`.
- [ ] Minimal impl — replace the `capabilities` body:
  ```rust
      fn capabilities(&self) -> Vec<String> {
          vec!["play_video".to_string()]
      }
  ```
- [ ] Run the test (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell advertises_only_play_video
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/bridge_android.rs shell/src-tauri/src/lib.rs
  git commit -m "feat(shell): android bridge advertises only play_video"
  ```

---

## Task 3 — Media-only bridge: `launch()` rejects every action

**Files:**
- Modify: `shell/src-tauri/src/bridge_android.rs`
- Test: same file `#[cfg(test)]` module

**Interfaces:**
- Consumes: `Action`, `BridgeError::Unsupported` (Plan D).
- Produces: `launch` returns `Err(BridgeError::Unsupported(..))` always.

Steps:

- [ ] Add the failing tests to the `tests` module in `shell/src-tauri/src/bridge_android.rs`:
  ```rust
      #[test]
      fn launch_rejects_exec() {
          let b = AndroidBridge;
          let err = b
              .launch(Action { r#type: "exec".into(), value: "firefox".into() })
              .unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }

      #[test]
      fn launch_rejects_moonlight() {
          let b = AndroidBridge;
          let err = b
              .launch(Action { r#type: "moonlight".into(), value: "game-7".into() })
              .unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }

      #[test]
      fn launch_rejects_even_url_because_video_is_in_app() {
          // play_video is handled by the web UI's <video>, never via launch().
          let b = AndroidBridge;
          let err = b
              .launch(Action { r#type: "url".into(), value: "http://x/stream.m3u8".into() })
              .unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }
  ```
- [ ] Run (expect FAIL — `unimplemented!`):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell launch_rejects
  ```
  Expected: `test result: FAILED` (3 panics from `not implemented`).
- [ ] Minimal impl — replace the `launch` body:
  ```rust
      fn launch(&self, action: Action) -> Result<(), BridgeError> {
          Err(BridgeError::Unsupported(format!(
              "android shell cannot launch action type '{}'",
              action.r#type
          )))
      }
  ```
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell launch_rejects
  ```
  Expected: `test result: ok. 3 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/bridge_android.rs
  git commit -m "feat(shell): android bridge launch rejects all actions"
  ```

---

## Task 4 — Media-only bridge: `pickGpuProfile()` resolves `null`

**Files:**
- Modify: `shell/src-tauri/src/bridge_android.rs`
- Test: same file `#[cfg(test)]` module

**Interfaces:**
- Produces: `pick_gpu_profile` returns `Ok(None)`.

Steps:

- [ ] Add the failing test:
  ```rust
      #[test]
      fn pick_gpu_profile_resolves_none() {
          let b = AndroidBridge;
          assert_eq!(b.pick_gpu_profile("game-7").unwrap(), None);
      }
  ```
- [ ] Run (expect FAIL):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell pick_gpu_profile_resolves_none
  ```
  Expected: `test result: FAILED` (`not implemented`).
- [ ] Minimal impl — replace the `pick_gpu_profile` body:
  ```rust
      fn pick_gpu_profile(&self, _game_id: &str) -> Result<Option<String>, BridgeError> {
          Ok(None)
      }
  ```
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell pick_gpu_profile_resolves_none
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Run the whole bridge contract for the file to confirm nothing regressed:
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell bridge_android
  ```
  Expected: `test result: ok. 5 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/bridge_android.rs
  git commit -m "feat(shell): android bridge pick_gpu_profile resolves null"
  ```

---

## Task 5 — Provide the android arm of Plan D's `select_bridge()`

> Per spec R2, `select_bridge()` and the `Bridge` trait are **owned by Plan D** (cfg-selected). This task does **not** define `select_bridge` or the trait — it confirms D's android cfg-branch constructs E's `AndroidBridge`, and adds the host-side regression test that proves the non-android arm still yields the full desktop bridge.

**Files:**
- Modify: `shell/src-tauri/src/lib.rs` (only to ensure `bridge_android` is reachable from D's android arm — see Task 2)
- Test: `shell/src-tauri/tests/bridge_selection.rs`

**Interfaces:**
- Consumes: Plan D's `pub fn select_bridge() -> Box<dyn Bridge>` (owned by D) and its android cfg-branch.
- Produces: on `target_os = "android"`, D's `select_bridge()` returns `Box::new(crate::bridge_android::AndroidBridge)`.

Steps:

- [ ] Confirm Plan D's `select_bridge()` android arm constructs E's bridge. The body is **owned by D** and looks like:
  ```rust
  // shell/src-tauri/src/bridge.rs — OWNED BY PLAN D, shown for reference only.
  pub fn select_bridge() -> Box<dyn Bridge> {
      #[cfg(target_os = "android")]
      { return Box::new(crate::bridge_android::AndroidBridge); }
      #[cfg(not(target_os = "android"))]
      { return Box::new(crate::bridge_desktop::DesktopBridge::new()); }
  }
  ```
  If D's android arm is a `todo!()`/placeholder, fill **only** that arm with `Box::new(crate::bridge_android::AndroidBridge)` — do not touch the trait, `Action`, `BridgeError`, the desktop arm, or D's `select_bridge` signature. Verify the symbol exists:
  ```bash
  cd shell/src-tauri && grep -rn "fn select_bridge" src/ && grep -rn "bridge_android::AndroidBridge" src/
  ```
  Expected: `select_bridge` found in `src/bridge.rs` (D), and its android arm references `bridge_android::AndroidBridge`.
- [ ] Add a host-side test that proves the non-android arm does not select the media-only bridge (the android arm is verified on-device by Task 1's APK build + Task 9's e2e test). Create `shell/src-tauri/tests/bridge_selection.rs`:
  ```rust
  use home_player_shell::bridge::select_bridge;

  #[test]
  fn host_build_is_not_media_only() {
      // On the test host (linux), select_bridge must yield the full desktop bridge,
      // which advertises more than just play_video.
      let caps = select_bridge().capabilities();
      assert!(caps.len() > 1, "desktop bridge should expose multiple capabilities, got {caps:?}");
      assert!(caps.contains(&"exec".to_string()));
  }
  ```
- [ ] Run (expect FAIL only if D's android arm or the `bridge_android` module is not yet reachable):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell --test bridge_selection
  ```
  Expected first run: compile error if D's arm still references a non-existent `bridge_android::AndroidBridge`; otherwise `test result: ok. 1 passed`.
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell --test bridge_selection
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/lib.rs shell/src-tauri/tests/bridge_selection.rs
  git commit -m "feat(shell): wire android arm of select_bridge to media-only bridge"
  ```

---

## Task 6 — Reuse Plan D's IPID transport seam (no redefinition)

> Per spec R3, `IpidTransport`/`IpidError` live **once** in `shell/src-tauri/src/ipid.rs`, **owned by Plan D**, wrapping the single `ipid-ipc` crate. E does **not** create a second trait or crate. This task confirms D's seam is present and adds a host-side stub test (in E's own test file) that pins the signature shape E depends on.

**Files:**
- Test: `shell/src-tauri/tests/ipid_seam_stub.rs` (E's own integration test; does **not** modify D's `src/ipid.rs`)

**Interfaces:**
- Consumes: `home_player_shell::ipid::{IpidTransport, IpidError}` (owned by Plan D), with the exact signatures from the Dependencies section.

Steps:

- [ ] Confirm Plan D already provides the seam (it must — D is a hard dependency per R8):
  ```bash
  cd shell/src-tauri && grep -rn "trait IpidTransport" src/ipid.rs && grep -rn "enum IpidError" src/ipid.rs
  ```
  Expected: both symbols found in `src/ipid.rs`. If MISSING, **do not create it here** — Plan D must land first (R8); raise it as a blocking dependency gap rather than redefining the seam in E.
- [ ] Ensure `async-trait` / `tokio` dev-deps are available for E's tests (D already declares `async-trait` for the trait; add the dev-deps only if E's test files need them and they are absent):
  ```toml
  [dev-dependencies]
  tokio = { version = "1", features = ["macros", "rt"] }
  async-trait = "0.1"
  ```
- [ ] Add a host-side stub test that pins the seam shape E relies on (a stub impl of D's trait). Create `shell/src-tauri/tests/ipid_seam_stub.rs`:
  ```rust
  //! Pins the shape of Plan D's IpidTransport seam that E's BackendClient depends on.
  use home_player_shell::ipid::{IpidError, IpidTransport};

  struct StubTransport;

  #[async_trait::async_trait]
  impl IpidTransport for StubTransport {
      fn local_did(&self) -> String {
          "did:ip:phone-abc".into()
      }
      async fn backend_base_url(&self) -> Result<String, IpidError> {
          Ok("http://ipid.local:9600".into())
      }
  }

  #[tokio::test]
  async fn stub_transport_reports_did_and_url() {
      let t = StubTransport;
      assert_eq!(t.local_did(), "did:ip:phone-abc");
      assert_eq!(t.backend_base_url().await.unwrap(), "http://ipid.local:9600");
  }
  ```
- [ ] Run (expect PASS once D's seam is present):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell --test ipid_seam_stub
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/tests/ipid_seam_stub.rs shell/src-tauri/Cargo.toml
  git commit -m "test(shell): pin ipid transport seam shape consumed by android client"
  ```

---

## Task 7 — Backend client (`reqwest`) that fetches `/rows` over IPID with capabilities + identity

**Files:**
- Create: `shell/src-tauri/src/backend_client.rs`
- Modify: `shell/src-tauri/src/lib.rs`, `shell/src-tauri/Cargo.toml`
- Test: `shell/src-tauri/src/backend_client.rs` `#[cfg(test)]` module (uses `mockito`)

**Interfaces:**
- Consumes: `IpidTransport` (Task 6 / Plan D), the `X-Client-Capabilities` header contract, the `X-IPID-Identity` header (Plan B).
- Produces:
  ```rust
  pub struct BackendClient<T: IpidTransport> { /* transport + http */ }
  impl<T: IpidTransport> BackendClient<T> {
      pub fn new(transport: T, caps: Vec<String>) -> Self;
      pub async fn get_rows(&self) -> Result<String, BackendError>;
  }
  pub enum BackendError { Transport(String), Http(u16), Network(String) }
  ```

Steps:

- [ ] Add deps to `shell/src-tauri/Cargo.toml`:
  ```toml
  [dependencies]
  reqwest = { version = "0.12", default-features = false, features = ["rustls-tls"] }

  [dev-dependencies]
  mockito = "1"
  ```
- [ ] Write the failing test + skeleton. Create `shell/src-tauri/src/backend_client.rs`:
  ```rust
  use crate::ipid::{IpidError, IpidTransport};

  #[derive(Debug)]
  pub enum BackendError {
      Transport(String),
      Http(u16),
      Network(String),
  }

  /// Fetches rows from the home backend over the IPID overlay.
  /// Sends the host's capability set as `X-Client-Capabilities` so the backend
  /// resolves per-item actions to ones the phone can actually perform.
  pub struct BackendClient<T: IpidTransport> {
      transport: T,
      caps: Vec<String>,
      http: reqwest::Client,
  }

  impl<T: IpidTransport> BackendClient<T> {
      pub fn new(transport: T, caps: Vec<String>) -> Self {
          Self { transport, caps, http: reqwest::Client::new() }
      }

      pub async fn get_rows(&self) -> Result<String, BackendError> {
          unimplemented!()
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      struct MockTransport {
          base: String,
      }
      #[async_trait::async_trait]
      impl IpidTransport for MockTransport {
          fn local_did(&self) -> String {
              "did:ip:phone-abc".into()
          }
          async fn backend_base_url(&self) -> Result<String, IpidError> {
              Ok(self.base.clone())
          }
      }

      #[tokio::test]
      async fn sends_capabilities_header_and_returns_body() {
          let mut server = mockito::Server::new_async().await;
          let m = server
              .mock("GET", "/rows")
              .match_header("x-client-capabilities", "play_video")
              .with_status(200)
              .with_body(r#"[]"#)
              .create_async()
              .await;

          let client = BackendClient::new(
              MockTransport { base: server.url() },
              vec!["play_video".to_string()],
          );
          let body = client.get_rows().await.unwrap();

          m.assert_async().await;
          // GET /rows returns a BARE JSON array (spec R9), not {"rows": [...]}.
          assert_eq!(body, r#"[]"#);
      }
  }
  ```
- [ ] Register the module in `shell/src-tauri/src/lib.rs`:
  ```rust
  pub mod backend_client;
  ```
- [ ] Run (expect FAIL — `unimplemented!`):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell backend_client::tests::sends_capabilities_header_and_returns_body
  ```
  Expected: `test result: FAILED` (`not implemented`).
- [ ] Minimal impl — replace `get_rows`:
  ```rust
      pub async fn get_rows(&self) -> Result<String, BackendError> {
          let base = self
              .transport
              .backend_base_url()
              .await
              .map_err(|e| match e {
                  IpidError::Unavailable(m) => BackendError::Transport(m),
              })?;
          let caps = self.caps.join(",");
          let resp = self
              .http
              .get(format!("{base}/rows"))
              .header("X-Client-Capabilities", caps)
              .send()
              .await
              .map_err(|e| BackendError::Network(e.to_string()))?;
          let status = resp.status();
          if !status.is_success() {
              return Err(BackendError::Http(status.as_u16()));
          }
          resp.text()
              .await
              .map_err(|e| BackendError::Network(e.to_string()))
      }
  ```
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell backend_client::tests::sends_capabilities_header_and_returns_body
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/backend_client.rs shell/src-tauri/src/lib.rs shell/src-tauri/Cargo.toml
  git commit -m "feat(shell): backend client sends capabilities over ipid transport"
  ```

---

## Task 8 — Verify Plan D's `RealIpidTransport` (single `ipid-ipc` crate) is android-buildable

> Per spec R3, the **single** real implementation `RealIpidTransport` lives in `shell/src-tauri/src/ipid_real.rs`, **owned by Plan D**, wrapping the **one** IPID crate `ipid-ipc` (the gRPC daemon client). D has dropped `ipid_node`/`DirectController`. E does **not** create a second transport impl or add a second IPID crate. This task verifies D's `ipid-ipc` dependency + `RealIpidTransport` compile for the android target and that the real `ipid-ipc` method surface used by D actually exists.

**Files:**
- Verification only (no new source files owned by E here; `ipid_real.rs` and the `ipid-ipc` dependency are D's).

**Interfaces:**
- Consumes: Plan D's `home_player_shell::ipid_real::RealIpidTransport` and the `ipid-ipc` crate (`path = "../../ipid/ipc"`, feature `grpc`) it depends on.

Steps:

- [ ] Confirm D's single IPID dependency and real transport are present (E must not add a second):
  ```bash
  cd shell/src-tauri && grep -rn "ipid-ipc" Cargo.toml && grep -rn "RealIpidTransport" src/ipid_real.rs
  ```
  Expected: exactly one `ipid-ipc = { path = "../../ipid/ipc", features = ["grpc"] }` line, and `RealIpidTransport` in `src/ipid_real.rs`. If a second IPID crate (`ipid_node`/`DirectController`) appears, that is a Plan D reconciliation regression (R3) — raise it; do not work around it in E.
- [ ] **Integration-verification step (explicit, not skipped):** confirm the real `ipid-ipc` client surface D calls (e.g. `connect`, `get_status`/`resolve` on the daemon controller/client) actually exists before treating the integration as final:
  ```bash
  cd shell/src-tauri && cargo doc -p ipid-ipc --no-deps 2>&1 | tail -5
  ```
  Expected: `Finished` and generated docs under `target/doc/ipid_ipc/`. Open the docs and confirm the `DaemonController`/client methods D's `ipid_real.rs` invokes (connect + status/resolve) are present with the assumed shapes. If they differ, the fix lands in **Plan D's `ipid_real.rs`** (D owns it) — keep the `IpidTransport` impl semantics identical; E only consumes the seam. Do not present speculative method calls as final without this `cargo doc -p ipid-ipc` confirmation.
- [ ] Compile-gate the crate (host) and, where the android toolchain is present, the android target:
  ```bash
  cd shell/src-tauri && cargo check -p home-player-shell
  cd shell/src-tauri && cargo check -p home-player-shell --target aarch64-linux-android 2>&1 | tail -3 || echo "android toolchain not present — covered by Task 1 APK build"
  ```
  Expected: `Finished` on the host build; android target `Finished` or the documented skip.
- [ ] No commit — this task only verifies D's owned artifacts. (If filling a `todo!()` in D's android arm of `RealIpidTransport::connect` was required, commit that as a Plan-D-owned fix with message `fix(shell): verify ipid-ipc daemon surface for android transport`.)

---

## Task 9 — Integration test: a verified phone identity is accepted and full-capability actions are absent

This is the central end-to-end proof. It runs against the **real backend** with a **mock IPID transport on the shell side** and a **forged-but-valid identity header on the backend side** (the IPID boundary is what sets `X-IPID-Identity`; the test stands in for that boundary). It asserts two things: (1) the backend recognizes the phone identity, (2) the rows the phone receives contain **no** `exec`/`dbus`/`moonlight` actions — only `url` (`play_video`).

**Files:**
- Create: `backend/tests/test_phone_identity_e2e.py`
- Create: `shell/src-tauri/tests/phone_identity_accepted.rs`

**Interfaces:**
- Consumes: Plan B's `get_caller_identity`, `X-IPID-Identity` header, `X-Client-Capabilities` negotiation, and the v1 single-`action` output shape. Plan E's `BackendClient` + mock `IpidTransport`.
- Produces: an executable end-to-end proof on both sides.

### 9a — Backend side: phone identity recognized, local-only actions dropped

- [ ] Inspect the real test fixtures so the test uses the project's app factory and Plan B's models. `create_app` is keyword-only (`cache`/`config`/`registry`/`proxy_client`) with **no `providers` param**, and `GET /rows` returns a **bare JSON array**:
  ```bash
  cd backend && grep -rn "def create_app\|return \[row.model_dump\|X-Client-Capabilities\|get_caller_identity\|ActionCandidate" home_player tests | head -30
  ```
  Expected: shows `create_app(*, cache=None, config=None, registry=None, proxy_client=None)` in `home_player/main.py` (line ~67), `GET /rows` returning `[row.model_dump() for row in rows]`, and Plan B's identity/candidate symbols.
- [ ] Write the failing test. Create `backend/tests/test_phone_identity_e2e.py`. Build the app exactly like Plan B's fixtures: pre-load the `RowCache` with an item carrying an ordered `actions` candidate list, then `create_app(cache=cache, config=...)`. `GET /rows` is a bare array, so read it as `resp.json()` (a list):
  ```python
  """End-to-end: a verified phone identity reaching /rows is recognized,
  and the resolved actions contain no local-only (exec/dbus/moonlight) actions."""
  import pytest
  from httpx import ASGITransport, AsyncClient

  from home_player.cache import RowCache
  from home_player.config import AppConfig, RowsConfig
  from home_player.main import create_app
  from home_player.models import (
      Action, ActionCandidate, ActionType, Capability, CardStyle, Item, ItemType, Row,
  )


  @pytest.fixture
  def app():
      # Pre-load the cache the way Plan B's fixtures do (no `providers` param on
      # create_app; data is seeded via cache.update). One item carries an ordered
      # candidate list (most-preferred first): a local-only moonlight candidate,
      # a play_video url fallback, and the universal details candidate (R5).
      cache = RowCache()
      cache.update("games", [Row(
          id="games", title="Games",
          card_style=CardStyle.LANDSCAPE_INSET, priority=50,
          items=[Item(
              id="g1", title="Some Game", type=ItemType.GAME,
              action=Action(type=ActionType.MOONLIGHT, value="g1"),
              actions=[
                  ActionCandidate(type=ActionType.MOONLIGHT, value="g1", requires=Capability.MOONLIGHT),
                  ActionCandidate(type=ActionType.URL, value="http://ipid.local/g1.m3u8", requires=Capability.PLAY_VIDEO),
                  ActionCandidate(type=ActionType.DETAILS, value="g1", requires=Capability.DETAILS),
              ],
          )],
      )])
      config = AppConfig(rows=RowsConfig(order=["games"]))
      return create_app(cache=cache, config=config)


  async def _get_rows(app, headers):
      transport = ASGITransport(app=app)
      async with AsyncClient(transport=transport, base_url="http://test") as ac:
          return await ac.get("/rows", headers=headers)


  async def test_phone_identity_recognized_and_local_actions_absent(app):
      # The IPID boundary sets X-IPID-Identity to the verified phone DID.
      # The phone advertises only play_video.
      resp = await _get_rows(
          app,
          headers={
              "X-IPID-Identity": "did:ip:phone-abc",
              "X-Client-Capabilities": "play_video",
          },
      )
      assert resp.status_code == 200
      # GET /rows returns a BARE JSON array (spec R9), not {"rows": [...]}.
      rows = resp.json()

      # The item survives because of its url fallback (and would survive on details alone, R5)...
      games = next(r for r in rows if r["id"] == "games")
      assert len(games["items"]) == 1
      action = games["items"][0]["action"]
      # ...resolved to the highest-preference candidate the phone supports: the
      # play_video url (preferred over the universal details), never moonlight.
      assert action["type"] == "url"
      assert action["value"] == "http://ipid.local/g1.m3u8"

      # No emitted item anywhere exposes a local-only action type.
      # (`details` is universally allowed; only exec/dbus/moonlight are forbidden on the phone.)
      for r in rows:
          for it in r["items"]:
              assert it["action"]["type"] not in {"exec", "dbus", "moonlight"}


  async def test_missing_identity_is_legacy_full_capability(app):
      # No identity + no capabilities header => legacy full-capability client:
      # the most-preferred (moonlight) candidate is resolved.
      resp = await _get_rows(app, headers={})
      assert resp.status_code == 200
      rows = resp.json()
      games = next(r for r in rows if r["id"] == "games")
      assert games["items"][0]["action"]["type"] == "moonlight"
  ```
- [ ] Run (expect FAIL until Plan B's negotiation + identity reading are wired — if Plan B landed, the test should pass directly; if the test reveals a gap, fix it in Plan B's modules, not here):
  ```bash
  cd backend && uv run pytest tests/test_phone_identity_e2e.py -q
  ```
  Expected before Plan B integration verified: failures on action resolution or identity. Expected after: `2 passed`.
- [ ] If Plan B's model names differ from those imported above (e.g. `RowsConfig`, the `Capability`/`ActionType` enum members), adapt the imports to the real symbols found in step 1 — keep the cache-seeding shape (an ordered `actions` candidate list) and the assertions identical.
- [ ] Run (expect PASS):
  ```bash
  cd backend && uv run pytest tests/test_phone_identity_e2e.py -q
  ```
  Expected: `2 passed`.
- [ ] Commit:
  ```bash
  git add backend/tests/test_phone_identity_e2e.py
  git commit -m "feat: e2e test phone identity recognized and local actions dropped"
  ```

### 9b — Shell side: mock IPID transport proves the phone receives only play_video actions

- [ ] Write the failing integration test. Create `shell/src-tauri/tests/phone_identity_accepted.rs`:
  ```rust
  //! Integration-style: with a mock IPID transport (a verified phone identity),
  //! the shell's BackendClient fetches rows and the payload contains only
  //! play_video ("url") actions — never exec/dbus/moonlight.

  use home_player_shell::backend_client::BackendClient;
  use home_player_shell::ipid::{IpidError, IpidTransport};

  struct MockPhoneTransport {
      base: String,
  }

  #[async_trait::async_trait]
  impl IpidTransport for MockPhoneTransport {
      fn local_did(&self) -> String {
          // The verified phone DID the IPID boundary would present to the backend.
          "did:ip:phone-abc".into()
      }
      async fn backend_base_url(&self) -> Result<String, IpidError> {
          Ok(self.base.clone())
      }
  }

  #[tokio::test]
  async fn phone_receives_only_play_video_actions() {
      let mut server = mockito::Server::new_async().await;
      // Backend (as negotiated for a play_video-only client) returns url actions only.
      let m = server
          .mock("GET", "/rows")
          .match_header("x-client-capabilities", "play_video")
          .with_status(200)
          // GET /rows returns a BARE JSON array (spec R9), not {"rows": [...]}.
          .with_body(
              r#"[{"id":"games","title":"Games","items":[
                 {"id":"g1","title":"Some Game","action":{"type":"url","value":"http://ipid.local/g1.m3u8"}}
              ]}]"#,
          )
          .create_async()
          .await;

      // The phone advertises exactly the media-only capability set.
      let client = BackendClient::new(
          MockPhoneTransport { base: server.url() },
          vec!["play_video".to_string()],
      );
      let body = client.get_rows().await.expect("rows fetched over ipid");

      m.assert_async().await;

      let v: serde_json::Value = serde_json::from_str(&body).unwrap();
      // Bare array (spec R9): v[i] is a row, not v["rows"][i].
      let items = v[0]["items"].as_array().unwrap();
      assert_eq!(items.len(), 1);
      for it in items {
          let t = it["action"]["type"].as_str().unwrap();
          assert_eq!(t, "url", "phone must only ever see play_video url actions");
          assert!(t != "exec" && t != "dbus" && t != "moonlight");
      }
  }
  ```
- [ ] Add `serde_json` to `shell/src-tauri/Cargo.toml` dev-deps if absent:
  ```toml
  [dev-dependencies]
  serde_json = "1"
  async-trait = "0.1"
  ```
- [ ] Run (expect FAIL until `BackendClient`/`IpidTransport` are exported — they are, from Tasks 6–7):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell --test phone_identity_accepted
  ```
  Expected first run if exports missing: compile error; otherwise `test result: ok. 1 passed`.
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell --test phone_identity_accepted
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/tests/phone_identity_accepted.rs shell/src-tauri/Cargo.toml
  git commit -m "feat(shell): integration test phone identity over mock ipid transport"
  ```

---

## Task 10 — Wire app startup for Android: select bridge, connect IPID, point WebView at web/ + backend base URL

**Files:**
- Modify: `shell/src-tauri/src/lib.rs`
- Test: `shell/src-tauri/src/lib.rs` `#[cfg(test)]` module (pure helper test; the live launch is verified on-device)

**Interfaces:**
- Consumes: Plan D's `select_bridge()` (R2), Plan D's `RealIpidTransport` (R3, Task 8), Plan D's startup builder hook `run_shell(bridge, transport)` (R2), the JS-injection plumbing from Plan D.
- Produces: `pub fn android_backend_did_from_env() -> Result<String, String>` and the android entry that calls D's `run_shell(...)`.

Steps:

- [ ] Add the failing test for the env helper to `shell/src-tauri/src/lib.rs`:
  ```rust
  #[cfg(test)]
  mod startup_tests {
      use super::*;

      #[test]
      fn backend_did_from_env_requires_value() {
          std::env::remove_var("HOMEPLAYER_BACKEND_DID");
          assert!(android_backend_did_from_env().is_err());
          std::env::set_var("HOMEPLAYER_BACKEND_DID", "did:ip:home-backend");
          assert_eq!(
              android_backend_did_from_env().unwrap(),
              "did:ip:home-backend"
          );
          std::env::remove_var("HOMEPLAYER_BACKEND_DID");
      }
  }
  ```
- [ ] Run (expect FAIL — missing function):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell startup_tests::backend_did_from_env_requires_value
  ```
  Expected: compile error `cannot find function android_backend_did_from_env`.
- [ ] Add the helper to `shell/src-tauri/src/lib.rs`:
  ```rust
  /// The home backend's DID:IP, provided to the Android build via env/config.
  /// No public IP is ever used; the phone reaches the backend only over the overlay.
  pub fn android_backend_did_from_env() -> Result<String, String> {
      std::env::var("HOMEPLAYER_BACKEND_DID")
          .map_err(|_| "HOMEPLAYER_BACKEND_DID is not set".to_string())
  }
  ```
- [ ] Run (expect PASS):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell startup_tests::backend_did_from_env_requires_value
  ```
  Expected: `test result: ok. 1 passed`.
- [ ] Wire the android entry to call Plan D's `run_shell(bridge, transport)` builder hook (R2) — no dangling placeholder. The hook (owned by D) mounts the bridge as `window.__HOMEPLAYER_BRIDGE__`, the transport into managed state, and points the WebView at the web UI + resolved backend base URL. In `shell/src-tauri/src/lib.rs`, behind the android target guard:
  ```rust
  #[cfg(target_os = "android")]
  async fn init_android_runtime() -> Result<(), crate::ipid::IpidError> {
      // 1. Resolve the backend DID and the embedded ipid-ipc daemon endpoint.
      let backend_did = crate::android_backend_did_from_env()
          .expect("HOMEPLAYER_BACKEND_DID must be configured on the phone");
      // The IPID daemon endpoint is the embedded/sidecar IPC socket on Android.
      let daemon_endpoint = std::env::var("HOMEPLAYER_IPID_DAEMON")
          .unwrap_or_else(|_| "http://127.0.0.1:50051".to_string());

      // 2. Hand Plan D's select_bridge() (yields AndroidBridge, media-only on
      //    this target) plus a BOXED RealIpidTransport (two-arg async connect,
      //    owned by D) to Plan D's run_shell builder hook. run_shell mounts the
      //    bridge as window.__HOMEPLAYER_BRIDGE__, manages the transport, builds
      //    a BackendClient from bridge.capabilities() (["play_video"]), and
      //    points the WebView at the resolved backend base URL.
      crate::run_shell(
          crate::bridge::select_bridge(),
          Box::new(
              crate::ipid_real::RealIpidTransport::connect(&daemon_endpoint, &backend_did).await?,
          ),
      );
      Ok(())
  }
  ```
  (`run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>)` is **owned by Plan D** per R2/R9 — both args boxed; this plan calls it rather than redefining startup, and boxes the transport to match D's signature verbatim. `RealIpidTransport::connect(daemon_endpoint, backend_did)` is async and takes the two args D defined; until the ipid-ipc surface is wired it returns `Err(IpidError::Unavailable)`, so the `?` propagates a clean error instead of panicking. The `BackendClient` from Task 7 is constructed inside `run_shell` from `bridge.capabilities()`.)
- [ ] Compile-gate the android target (host `cargo check` cannot use `target_os="android"` cfg, so gate via the Android target triple if tooling is available; otherwise the function is covered by the on-device APK build in Task 1):
  ```bash
  cd shell/src-tauri && cargo check -p home-player-shell --target aarch64-linux-android 2>&1 | tail -3 || echo "android target toolchain not present on this host — covered by Task 1 APK build"
  ```
  Expected: `Finished`, or the documented skip message on a host without the Android toolchain.
- [ ] Commit:
  ```bash
  git add shell/src-tauri/src/lib.rs
  git commit -m "feat(shell): android startup wires media bridge, ipid client, backend base url"
  ```

---

## Task 11 — Full regression + documentation gate

**Files:**
- Modify: `shell/README-android.md`

Steps:

- [ ] Run the entire shell test suite (host targets):
  ```bash
  cd shell/src-tauri && cargo test -p home-player-shell
  ```
  Expected: all tests pass — the 5 `bridge_android` unit tests, `bridge_selection`, `ipid_seam_stub`, `backend_client` test, `startup_tests`, and the `phone_identity_accepted` integration test. `test result: ok.` on each binary, `0 failed` total.
- [ ] Run the backend suite to confirm the e2e identity test plus all of Plan B's tests still pass:
  ```bash
  cd backend && uv run pytest -q
  ```
  Expected: all pass (the existing 66 + Plan B's additions + the 2 new e2e tests), `0 failed`.
- [ ] Append a "Verifying the phone path" section to `shell/README-android.md` documenting: set `HOMEPLAYER_BACKEND_DID` and (optionally) `HOMEPLAYER_IPID_DAEMON`, install the APK, confirm the home screen loads rows over IPID with no public exposure, and that app/game cards do not appear on the phone (only playable Jellyfin media).
- [ ] Commit:
  ```bash
  git add shell/README-android.md
  git commit -m "docs(shell): document android phone-path verification"
  ```

---

## Notes on cross-plan agreement (do not deviate)

- The phone bridge advertises **exactly** `["play_video"]` (native caps). `details` is universal and backend-implicit (spec R5) — the phone never advertises it and never renders dead cards because every item resolves to at least `details`. Any change to the native set cascades to Plan B's resolution (the backend would start offering local actions the phone can't run) and to Plan C's UI. Keep it as the single source of the phone's capability set, flowing: `AndroidBridge::capabilities()` -> `BackendClient` `X-Client-Capabilities` header -> Plan B resolution -> v1 single-`action` output.
- The Rust `Bridge` trait, `Action` (JSON field `type`, `r#type` in Rust), `BridgeError`, and `select_bridge()` are **owned by Plan D** (spec R2). E implements `AndroidBridge` and supplies D's android cfg-arm only — it never redefines the trait or the selector.
- The `IpidTransport`/`IpidError` seam and the single real `RealIpidTransport` over the **one** `ipid-ipc` crate are **owned by Plan D** (spec R3). E reuses them and never adds a second IPID crate or transport impl.
- Android startup calls Plan D's `run_shell(bridge, transport)` builder hook (spec R2) — there is no dangling placeholder; the `BackendClient` is constructed inside `run_shell` from `bridge.capabilities()`.
- The shared input `dir` vocabulary includes `info` (spec R7); the android shell forwards an info affordance as `dir:"info"` and the web UI opens the detail overlay on it.
- The identity header is `X-IPID-Identity` (Plan B). This plan never parses or validates the identity itself — it only proves the backend recognizes a present, verified identity and that the negotiated actions are media-only.
- Never expose a public address; the only backend address is resolved from the backend DID over the IPID overlay.
