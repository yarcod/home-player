# TV Tauri Shell + Native Bridge Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Build the TV-side Tauri 2 kiosk shell in `shell/` (desktop-linux / WebKitGTK, fullscreen) that hosts the Leptos `web/` build, plus the full native Bridge in Rust: it injects `window.__HOMEPLAYER_BRIDGE__` (capabilities / launch / pickGpuProfile), dispatches `exec` / `dbus` / `moonlight` (Sunshine app-id) actions, persists a per-game GPU profile, reads gamepad (evdev) + CEC (libcec) input and forwards directional events (incl. `info` from gamepad Y / CEC) to `window.__HOMEPLAYER_INPUT__`, embeds the single IPID client crate `ipid-ipc` from `../../ipid/ipc` behind one `IpidTransport` seam, and autostarts at login via a systemd user service. It owns the canonical Rust `Bridge` trait (impl'd by D's `DesktopBridge` and E's `AndroidBridge`) and exposes the shared `run_shell(bridge, transport)` builder hook.

**Architecture:** A Tauri 2 application whose Rust process is the native bridge. The webview loads the `web/` Trunk build. A small JS preload script (injected via Tauri's `init_script`) creates `window.__HOMEPLAYER_BRIDGE__` whose methods proxy to Rust through Tauri commands (`invoke`). Input devices run in background Rust threads that map raw events to the shared `{dir, source}` shape and push them into the webview by evaluating `window.__HOMEPLAYER_INPUT__(evt)`. All OS interaction (process spawn, D-Bus, Moonlight, evdev, CEC, profile storage) sits behind Rust traits so the dispatch/mapping logic is unit-testable with mocks.

**Tech Stack:** Rust (stable, edition 2021), Tauri 2.x, `serde`/`serde_json`, `evdev` crate for gamepad, `libcec`/FFI for CEC, `zbus` for D-Bus, `tokio` for async, the single IPID client crate `ipid-ipc` (the gRPC daemon client) from `../../ipid/ipc`. Built with `cargo`/`tauri-cli`; tests via `cargo test`.

## Global Constraints (verbatim values)

- **Rust edition:** `2021`. Toolchain: stable (match `../ipid/rust-toolchain.toml` if it pins a version; otherwise stable).
- **Tauri:** version floor `2.0` (`tauri = "2"`, `tauri-build = "2"`, `@tauri-apps/api` `^2`).
- **Crate location:** `shell/src-tauri/` (Cargo crate), Tauri config at `shell/src-tauri/tauri.conf.json`, frontend dist pointed at the `web/` Trunk output.
- **Capability vocabulary (EXACT strings, never invent others; per spec R5):** `"play_video"`, `"exec"`, `"dbus"`, `"moonlight"`, `"details"`. `"details"` is universally supported (the backend treats every client as having it) and is handled in the web UI's detail overlay — it is NEVER dispatched through the bridge.
- **TV host capabilities (this shell advertises EXACTLY):** `["play_video", "exec", "dbus", "moonlight", "details"]`.
- **GPU profile ids (EXACT, ordered):** `"Q-8C"`, `"Q-12C"`, `"Q-24C"`. Ported verbatim from `containment/.../GpuProfilePicker.qml`.
- **Bridge global name (EXACT):** `window.__HOMEPLAYER_BRIDGE__`.
- **Input global name (EXACT):** `window.__HOMEPLAYER_INPUT__`.
- **Bridge JS surface (EXACT):**
  - `capabilities(): string[]`
  - `launch(action: {type:string, value:string}): Promise<void>` — execute a NON-video action (`exec`/`dbus`/`moonlight`); rejects if unsupported. The JSON field name is `type` (mapped to `r#type` on the Rust `Action`). `play_video` and `details` are NOT bridge actions (handled in-app), so a `launch` for either rejects.
  - `pickGpuProfile(gameId: string): Promise<string|null>` — open native picker; resolves chosen profile id or `null`.
- **Canonical Rust bridge contract (EXACT; this plan OWNS it, per spec R2):** `shell/src-tauri/src/bridge.rs` defines `struct Action { #[serde(rename="type")] r#type: String, value: String }`, `enum BridgeError { Unsupported(String), Failed(String) }`, `trait Bridge: Send + Sync { fn capabilities(&self) -> Vec<String>; fn launch(&self, action: Action) -> Result<(), BridgeError>; fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>; }`, and `pub fn select_bridge() -> Box<dyn Bridge>` (cfg-selects Desktop vs Android). D's `DesktopBridge` and E's `AndroidBridge` both `impl Bridge`. The JSON field name is `type` everywhere (`r#type` in Rust).
- **Input event shape (EXACT; per spec R7):** `{ dir: "up"|"down"|"left"|"right"|"select"|"back"|"info", source: "gamepad"|"cec"|"key" }`. `"info"` opens the detail overlay for the focused item; shells forward an info affordance (gamepad Y / CEC equivalent) as `dir:"info"`.
- **Moonlight launch semantics (ported from v1 `gamesync.py`):** an action of type `moonlight` with `value = "<vm_host>\t<sunshine_app_name>"` (tab-separated) spawns `moonlight stream <vm_host> "<sunshine_app_name>"`. The `--gpu-profile <profile>` flag is appended when a persisted profile exists for the game.
- **Profile persistence:** JSON file at `$XDG_CONFIG_HOME/home-player/gpu-profiles.json` (fallback `~/.config/home-player/gpu-profiles.json`), a flat `{ "<gameId>": "<profileId>" }` map.
- **Conventional-commit topic:** `shell` (e.g. `feat(shell): ...`). Bridge-contract / web-facing pieces also use `feat(shell)`.
- **DRY / YAGNI:** only the five capabilities (`play_video`/`exec`/`dbus`/`moonlight`/`details`), only the three profiles, only the seven directions (incl. `info`). No speculative extra methods.

## Dependencies

Per the authoritative dependency graph (spec R8): `D` depends on `B` and `C`; `E` depends on `B`, `C`, and `D`. This plan depends on, and must land after:

- **Plan B (Backend action model + capabilities):** defines the capability vocabulary and the resolved-action shape `{type, value}` that the web UI hands to `launch()`. We consume the EXACT strings (`play_video`/`exec`/`dbus`/`moonlight`/`details`) and the `{type, value}` action object. No code dependency, contract only. (The earlier "depends on Plan A for the action model" was wrong — Plan A is an independent throwaway spike; the action model is Plan B.)
- **Plan C (Web UI / Leptos):** owns and registers `window.__HOMEPLAYER_INPUT__(evt)` (the input-handler global) and *calls* `window.__HOMEPLAYER_BRIDGE__`. We consume Plan C's input-handler global (we evaluate `window.__HOMEPLAYER_INPUT__(...)` against the webview) and we *produce* the bridge global Plan C consumes. We also host Plan C's Trunk dist output (`web/dist`); until that exists, the shell loads a placeholder `index.html` so it can build and run standalone.

Plan E (the Android shell) depends on THIS plan: E's `AndroidBridge` implements the canonical `Bridge` trait and its entry point calls D's `run_shell(bridge, transport)` builder hook. The Bridge JS contract, the canonical Rust `Bridge` trait + `Action`/`BridgeError`, the `IpidTransport` seam, and the `{dir, source}` input shape (incl. `"info"`) are the shared seams; both ends must use the names verbatim.

What this plan produces for siblings:
- The canonical Rust `Bridge` trait + `Action`/`BridgeError`/`select_bridge` (`shell/src-tauri/src/bridge/mod.rs`) that Plan E's `AndroidBridge` implements.
- The single `IpidTransport` trait + `IpidError` seam (`shell/src-tauri/src/ipid.rs`) that Plan E reuses (handing in its own `Box<dyn IpidTransport>`).
- The shared `run_shell(bridge, transport)` builder hook that Plan E's Android entry point calls.
- The `window.__HOMEPLAYER_BRIDGE__` implementation Plan C calls (delegating to `dyn Bridge`).
- The systemd TV-kiosk unit in `systemd/`.
- A reference implementation of the `{dir, source}` event source (gamepad/CEC, incl. `info`) that Plan E's Android shell mirrors with platform inputs.

---

## Task 1: Scaffold the Tauri 2 crate (builds, runs, fullscreen kiosk)

**Files:**
- Create: `shell/src-tauri/Cargo.toml`
- Create: `shell/src-tauri/tauri.conf.json`
- Create: `shell/src-tauri/build.rs`
- Create: `shell/src-tauri/src/main.rs`
- Create: `shell/dist/index.html` (placeholder until Plan C's `web/dist` exists)
- Create: `shell/.gitignore`

**Interfaces:**
- Produces: a runnable Tauri binary `home-player-shell` that opens a fullscreen kiosk window loading `shell/dist/index.html`.
- Consumes: nothing yet.

Steps:

- [ ] Create `shell/.gitignore`:
  ```gitignore
  /src-tauri/target
  /src-tauri/gen
  ```

- [ ] Create the placeholder frontend `shell/dist/index.html` (replaced by `web/dist` at integration time):
  ```html
  <!DOCTYPE html>
  <html>
    <head><meta charset="utf-8"><title>Home Player</title></head>
    <body style="margin:0;background:#000;color:#fff;font-family:sans-serif">
      <h1 style="padding:2rem">Home Player shell placeholder</h1>
    </body>
  </html>
  ```

- [ ] Create `shell/src-tauri/Cargo.toml`:
  ```toml
  [package]
  name = "home-player-shell"
  version = "0.1.0"
  edition = "2021"
  description = "Home Player TV kiosk shell (Tauri)"
  default-run = "home-player-shell"

  [build-dependencies]
  tauri-build = { version = "2", features = [] }

  [dependencies]
  tauri = { version = "2", features = [] }
  serde = { version = "1", features = ["derive"] }
  serde_json = "1"
  thiserror = "1"

  [lib]
  name = "home_player_shell"
  path = "src/lib.rs"
  crate-type = ["lib"]

  [[bin]]
  name = "home-player-shell"
  path = "src/main.rs"

  [dev-dependencies]
  tempfile = "3"
  ```

- [ ] Create `shell/src-tauri/build.rs`:
  ```rust
  fn main() {
      tauri_build::build();
  }
  ```

- [ ] Create `shell/src-tauri/tauri.conf.json` (fullscreen kiosk, frontend dist pointed at `../dist`):
  ```json
  {
    "$schema": "https://schema.tauri.app/config/2",
    "productName": "home-player-shell",
    "version": "0.1.0",
    "identifier": "dev.homeplayer.shell",
    "build": {
      "frontendDist": "../dist"
    },
    "app": {
      "windows": [
        {
          "title": "Home Player",
          "fullscreen": true,
          "decorations": false,
          "resizable": false,
          "focus": true
        }
      ],
      "security": {
        "csp": null
      }
    },
    "bundle": {
      "active": true,
      "targets": ["deb", "appimage"]
    }
  }
  ```

- [ ] Create a minimal `shell/src-tauri/src/lib.rs` (the run entry point; logic lands in later tasks):
  ```rust
  pub fn run() {
      tauri::Builder::default()
          .run(tauri::generate_context!())
          .expect("error while running home-player-shell");
  }
  ```

- [ ] Create `shell/src-tauri/src/main.rs`:
  ```rust
  #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

  fn main() {
      home_player_shell::run();
  }
  ```

- [ ] Verify it compiles. Run:
  ```bash
  cargo build --manifest-path shell/src-tauri/Cargo.toml
  ```
  Expected: `Finished \`dev\` profile [unoptimized + debuginfo]` (downloads Tauri deps on first run; no errors).

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): scaffold Tauri 2 kiosk crate"
  ```

---

## Task 2: Canonical bridge contract (`Action`, `BridgeError`, `Bridge` trait) + the `OsLauncher` seam

> **This plan OWNS the canonical Rust bridge contract (spec R2).** `crate::bridge` (the module rooted at `shell/src-tauri/src/bridge/mod.rs` — equivalently `shell/src-tauri/src/bridge.rs` in module-path terms) defines the single `Action`/`BridgeError`/`Bridge` trait + `select_bridge()` that Plan E's `AndroidBridge` also implements. The `OsLauncher`/`ProfileStore`/`GpuPicker` traits introduced in later tasks are D-internal OS seams that `DesktopBridge` (Task 8a) wraps; they are NOT part of the cross-plan contract.

**Files:**
- Create: `shell/src-tauri/src/bridge/mod.rs`
- Create: `shell/src-tauri/src/bridge/action.rs`
- Modify: `shell/src-tauri/src/lib.rs`

**Interfaces:**
- Produces (the canonical cross-plan contract, EXACT shapes from spec R2):
  - `pub struct Action { #[serde(rename = "type")] pub r#type: String, pub value: String }` (deserialized from JS `{type, value}`; the JSON field is `type`, the Rust field is `r#type`).
  - `pub enum BridgeError { Unsupported(String), Failed(String) }`
  - `pub trait Bridge: Send + Sync { fn capabilities(&self) -> Vec<String>; fn launch(&self, action: Action) -> Result<(), BridgeError>; fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>; }`
  - `pub fn select_bridge() -> Box<dyn Bridge>` (cfg-selects Desktop vs Android; defined in Task 8a once `DesktopBridge` exists).
  - `pub const CAPABILITIES: [&str; 5] = ["play_video", "exec", "dbus", "moonlight", "details"];`
- Produces (D-internal OS seam):
  - `pub trait OsLauncher { fn exec(&self, value: &str) -> Result<(), BridgeError>; fn dbus(&self, value: &str) -> Result<(), BridgeError>; fn moonlight(&self, vm_host: &str, sunshine_app: &str, gpu_profile: Option<&str>) -> Result<(), BridgeError>; }`
- Consumes: the action `{type, value}` contract and capability vocabulary from Plan B.

Steps:

- [ ] Write the failing test `shell/src-tauri/src/bridge/action.rs` (test module at top, types below). First create the file with ONLY the test and the type stubs that won't compile:
  ```rust
  use serde::Deserialize;

  pub const CAPABILITIES: [&str; 5] = ["play_video", "exec", "dbus", "moonlight", "details"];

  #[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
  pub struct Action {
      #[serde(rename = "type")]
      pub r#type: String,
      pub value: String,
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn deserializes_js_action_shape() {
          let json = r#"{"type":"exec","value":"steam"}"#;
          let a: Action = serde_json::from_str(json).unwrap();
          assert_eq!(a.r#type, "exec");
          assert_eq!(a.value, "steam");
      }

      #[test]
      fn capabilities_are_exact_vocabulary() {
          assert_eq!(CAPABILITIES, ["play_video", "exec", "dbus", "moonlight", "details"]);
      }
  }
  ```

- [ ] Create `shell/src-tauri/src/bridge/mod.rs` — the canonical contract plus the D-internal OS launch seam:
  ```rust
  pub mod action;

  pub use action::{Action, CAPABILITIES};

  #[derive(Debug, thiserror::Error)]
  pub enum BridgeError {
      #[error("capability not supported: {0}")]
      Unsupported(String),
      #[error("launch failed: {0}")]
      Failed(String),
  }

  /// The single cross-plan bridge contract (spec R2). E's AndroidBridge and
  /// D's DesktopBridge both implement this. The Tauri command layer and the
  /// injected window.__HOMEPLAYER_BRIDGE__ call through `dyn Bridge`.
  pub trait Bridge: Send + Sync {
      fn capabilities(&self) -> Vec<String>;
      fn launch(&self, action: Action) -> Result<(), BridgeError>;
      fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError>;
  }

  /// All OS-touching launch operations, behind a trait so dispatch is testable.
  /// D-internal seam (NOT the cross-plan contract); DesktopBridge wraps it.
  pub trait OsLauncher: Send + Sync {
      fn exec(&self, value: &str) -> Result<(), BridgeError>;
      fn dbus(&self, value: &str) -> Result<(), BridgeError>;
      fn moonlight(
          &self,
          vm_host: &str,
          sunshine_app: &str,
          gpu_profile: Option<&str>,
      ) -> Result<(), BridgeError>;
  }
  ```

  > `BridgeError` has exactly the two variants the canonical contract mandates (`Unsupported`, `Failed`). Internal "bad action" / "launch failed" conditions all map to `BridgeError::Failed(...)` (or `Unsupported(...)` for an action a host cannot perform). Where later-task code below references `BridgeError::Launch(...)` or `BridgeError::BadAction(...)`, read those as `BridgeError::Failed(...)`.

- [ ] Wire the module into `shell/src-tauri/src/lib.rs` by adding at the top:
  ```rust
  pub mod bridge;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::action
  ```
  Expected: `test result: ok. 2 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): canonical Bridge contract, Action, and OsLauncher seam"
  ```

---

## Task 3: `launch()` dispatch logic (exec / dbus / moonlight routing)

**Files:**
- Create: `shell/src-tauri/src/bridge/dispatch.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`

**Interfaces:**
- Produces:
  - `pub fn dispatch(launcher: &dyn OsLauncher, profiles: &dyn ProfileStore, action: &Action) -> Result<(), BridgeError>` — routes a NON-video action. Rejects `play_video` (web UI handles video itself, never via the bridge). Splits `moonlight` value on `\t` into `vm_host` + `sunshine_app`, looks up persisted GPU profile, and calls `launcher.moonlight(...)`.
- Consumes: `OsLauncher`, `ProfileStore` (defined in Task 5; here we forward-declare the trait method `get`).

> Note: `ProfileStore` is fully defined in Task 5. To keep tasks ordered, define the minimal `ProfileStore` trait here and flesh out its file-backed impl in Task 5.

Steps:

- [ ] Add the `ProfileStore` trait to `shell/src-tauri/src/bridge/mod.rs` (right after `OsLauncher`):
  ```rust
  /// Per-game GPU profile persistence, behind a trait so dispatch is testable.
  pub trait ProfileStore: Send + Sync {
      fn get(&self, game_id: &str) -> Option<String>;
      fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError>;
  }
  ```
  And declare the new module:
  ```rust
  pub mod dispatch;
  ```

- [ ] Write the failing test in `shell/src-tauri/src/bridge/dispatch.rs` (test-first; implementation stubs included so it compiles but FAILS on behavior). Create the file:
  ```rust
  use crate::bridge::{Action, BridgeError, OsLauncher, ProfileStore};

  /// Route a non-video action to the right OS launcher call.
  pub fn dispatch(
      launcher: &dyn OsLauncher,
      profiles: &dyn ProfileStore,
      action: &Action,
  ) -> Result<(), BridgeError> {
      match action.r#type.as_str() {
          // play_video and details are handled in the web UI, never via the bridge.
          "play_video" | "details" => Err(BridgeError::Unsupported(format!(
              "{} is handled in-app, not via the bridge",
              action.r#type
          ))),
          "exec" => launcher.exec(&action.value),
          "dbus" => launcher.dbus(&action.value),
          "moonlight" => {
              let (vm_host, sunshine_app) = action
                  .value
                  .split_once('\t')
                  .ok_or_else(|| {
                      BridgeError::Failed(
                          "moonlight value must be '<vm_host>\\t<sunshine_app>'".into(),
                      )
                  })?;
              let profile = game_id_for_moonlight(vm_host, sunshine_app);
              let chosen = profiles.get(&profile);
              launcher.moonlight(vm_host, sunshine_app, chosen.as_deref())
          }
          other => Err(BridgeError::Failed(format!("unknown action type: {other}"))),
      }
  }

  /// The stable per-game key used for GPU-profile persistence.
  /// Mirrors v1 gamesync item id semantics: keyed by host+app.
  pub fn game_id_for_moonlight(vm_host: &str, sunshine_app: &str) -> String {
      format!("moonlight:{vm_host}/{sunshine_app}")
  }

  #[cfg(test)]
  mod tests {
      use super::*;
      use std::cell::RefCell;

      #[derive(Default)]
      struct FakeLauncher {
          calls: RefCell<Vec<String>>,
      }
      impl OsLauncher for FakeLauncher {
          fn exec(&self, value: &str) -> Result<(), BridgeError> {
              self.calls.borrow_mut().push(format!("exec:{value}"));
              Ok(())
          }
          fn dbus(&self, value: &str) -> Result<(), BridgeError> {
              self.calls.borrow_mut().push(format!("dbus:{value}"));
              Ok(())
          }
          fn moonlight(
              &self,
              vm_host: &str,
              sunshine_app: &str,
              gpu_profile: Option<&str>,
          ) -> Result<(), BridgeError> {
              self.calls.borrow_mut().push(format!(
                  "moonlight:{vm_host}/{sunshine_app}/{}",
                  gpu_profile.unwrap_or("none")
              ));
              Ok(())
          }
      }
      // FakeLauncher uses RefCell (not Sync); only used single-threaded in tests.
      unsafe impl Sync for FakeLauncher {}

      struct FakeProfiles {
          profile: Option<String>,
      }
      impl ProfileStore for FakeProfiles {
          fn get(&self, _game_id: &str) -> Option<String> {
              self.profile.clone()
          }
          fn set(&self, _game_id: &str, _profile: &str) -> Result<(), BridgeError> {
              Ok(())
          }
      }

      fn act(t: &str, v: &str) -> Action {
          Action { r#type: t.into(), value: v.into() }
      }

      #[test]
      fn exec_routes_to_launcher_exec() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          dispatch(&l, &p, &act("exec", "steam")).unwrap();
          assert_eq!(l.calls.borrow().as_slice(), ["exec:steam"]);
      }

      #[test]
      fn dbus_routes_to_launcher_dbus() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          dispatch(&l, &p, &act("dbus", "org.foo /Bar baz")).unwrap();
          assert_eq!(l.calls.borrow().as_slice(), ["dbus:org.foo /Bar baz"]);
      }

      #[test]
      fn moonlight_splits_value_and_passes_persisted_profile() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: Some("Q-12C".into()) };
          dispatch(&l, &p, &act("moonlight", "gaming\tCyberpunk 2077")).unwrap();
          assert_eq!(
              l.calls.borrow().as_slice(),
              ["moonlight:gaming/Cyberpunk 2077/Q-12C"]
          );
      }

      #[test]
      fn moonlight_without_profile_passes_none() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          dispatch(&l, &p, &act("moonlight", "gaming\tHalf-Life")).unwrap();
          assert_eq!(l.calls.borrow().as_slice(), ["moonlight:gaming/Half-Life/none"]);
      }

      #[test]
      fn moonlight_bad_value_is_rejected() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          let err = dispatch(&l, &p, &act("moonlight", "no-tab-here")).unwrap_err();
          assert!(matches!(err, BridgeError::Failed(_)));
      }

      #[test]
      fn play_video_is_rejected() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          let err = dispatch(&l, &p, &act("play_video", "http://x/stream")).unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }

      #[test]
      fn details_is_rejected() {
          // details opens the in-UI overlay; it is never a bridge launch.
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          let err = dispatch(&l, &p, &act("details", "item-123")).unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }

      #[test]
      fn unknown_type_is_rejected() {
          let l = FakeLauncher::default();
          let p = FakeProfiles { profile: None };
          let err = dispatch(&l, &p, &act("teleport", "x")).unwrap_err();
          assert!(matches!(err, BridgeError::Failed(_)));
      }
  }
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::dispatch
  ```
  Expected: `test result: ok. 8 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): launch dispatch routing for exec/dbus/moonlight"
  ```

---

## Task 4: Real `OsLauncher` impl (process spawn, D-Bus, Moonlight command build)

**Files:**
- Create: `shell/src-tauri/src/bridge/os_launcher.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`
- Modify: `shell/src-tauri/Cargo.toml`

**Interfaces:**
- Produces:
  - `pub struct SystemLauncher;` implementing `OsLauncher`.
  - `pub fn build_moonlight_args(vm_host: &str, sunshine_app: &str, gpu_profile: Option<&str>) -> Vec<String>` — pure function (testable) producing the `moonlight` argv. Ported from v1: `["stream", vm_host, sunshine_app]`, plus `["--gpu-profile", profile]` when present.
  - `pub fn parse_dbus_value(value: &str) -> Result<DbusCall, BridgeError>` — pure parser for the v1 dbus action string `"<service> <object_path> <method> [args...]"`.
- Consumes: `OsLauncher` trait.

Steps:

- [ ] Add `zbus` to `shell/src-tauri/Cargo.toml` dependencies:
  ```toml
  zbus = { version = "4", default-features = false, features = ["tokio"] }
  ```

- [ ] Write the failing test + the PURE functions in `shell/src-tauri/src/bridge/os_launcher.rs` (the impure `Command`/`zbus` calls are thin wrappers, tested only via the pure builders):
  ```rust
  use std::process::Command;

  use crate::bridge::{BridgeError, OsLauncher};

  /// Build the argv passed to the `moonlight` binary.
  /// v1 semantics: `moonlight stream <vm_host> "<sunshine_app>"`,
  /// with `--gpu-profile <profile>` appended when a profile is chosen.
  pub fn build_moonlight_args(
      vm_host: &str,
      sunshine_app: &str,
      gpu_profile: Option<&str>,
  ) -> Vec<String> {
      let mut args = vec![
          "stream".to_string(),
          vm_host.to_string(),
          sunshine_app.to_string(),
      ];
      if let Some(profile) = gpu_profile {
          args.push("--gpu-profile".to_string());
          args.push(profile.to_string());
      }
      args
  }

  #[derive(Debug, PartialEq, Eq)]
  pub struct DbusCall {
      pub service: String,
      pub object_path: String,
      pub method: String,
      pub args: Vec<String>,
  }

  /// Parse the v1 dbus action value: "<service> <object_path> <method> [args...]".
  pub fn parse_dbus_value(value: &str) -> Result<DbusCall, BridgeError> {
      let mut parts = value.split_whitespace();
      let service = parts
          .next()
          .ok_or_else(|| BridgeError::Failed("dbus: missing service".into()))?
          .to_string();
      let object_path = parts
          .next()
          .ok_or_else(|| BridgeError::Failed("dbus: missing object path".into()))?
          .to_string();
      let method = parts
          .next()
          .ok_or_else(|| BridgeError::Failed("dbus: missing method".into()))?
          .to_string();
      let args = parts.map(str::to_string).collect();
      Ok(DbusCall { service, object_path, method, args })
  }

  /// Parse an exec value into (program, args). Whitespace-split (v1 semantics).
  pub fn parse_exec_value(value: &str) -> Result<(String, Vec<String>), BridgeError> {
      let mut parts = value.split_whitespace();
      let prog = parts
          .next()
          .ok_or_else(|| BridgeError::Failed("exec: empty command".into()))?
          .to_string();
      let args = parts.map(str::to_string).collect();
      Ok((prog, args))
  }

  pub struct SystemLauncher;

  impl OsLauncher for SystemLauncher {
      fn exec(&self, value: &str) -> Result<(), BridgeError> {
          let (prog, args) = parse_exec_value(value)?;
          Command::new(&prog)
              .args(&args)
              .spawn()
              .map(|_| ())
              .map_err(|e| BridgeError::Failed(format!("exec {prog}: {e}")))
      }

      fn dbus(&self, value: &str) -> Result<(), BridgeError> {
          let call = parse_dbus_value(value)?;
          // Delegate to gdbus for fire-and-forget method calls (no return value needed).
          let mut args = vec![
              "call".to_string(),
              "--session".to_string(),
              "--dest".to_string(),
              call.service,
              "--object-path".to_string(),
              call.object_path,
              "--method".to_string(),
              call.method,
          ];
          args.extend(call.args);
          Command::new("gdbus")
              .args(&args)
              .spawn()
              .map(|_| ())
              .map_err(|e| BridgeError::Failed(format!("dbus: {e}")))
      }

      fn moonlight(
          &self,
          vm_host: &str,
          sunshine_app: &str,
          gpu_profile: Option<&str>,
      ) -> Result<(), BridgeError> {
          let args = build_moonlight_args(vm_host, sunshine_app, gpu_profile);
          Command::new("moonlight")
              .args(&args)
              .spawn()
              .map(|_| ())
              .map_err(|e| BridgeError::Failed(format!("moonlight: {e}")))
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn moonlight_args_without_profile() {
          assert_eq!(
              build_moonlight_args("gaming", "Cyberpunk 2077", None),
              vec!["stream", "gaming", "Cyberpunk 2077"]
          );
      }

      #[test]
      fn moonlight_args_with_profile() {
          assert_eq!(
              build_moonlight_args("gaming", "Doom", Some("Q-24C")),
              vec!["stream", "gaming", "Doom", "--gpu-profile", "Q-24C"]
          );
      }

      #[test]
      fn parses_dbus_value_with_args() {
          let c = parse_dbus_value("org.kde.Foo /Bar org.kde.Foo.Run myapp").unwrap();
          assert_eq!(
              c,
              DbusCall {
                  service: "org.kde.Foo".into(),
                  object_path: "/Bar".into(),
                  method: "org.kde.Foo.Run".into(),
                  args: vec!["myapp".into()],
              }
          );
      }

      #[test]
      fn parses_dbus_value_no_args() {
          let c = parse_dbus_value("org.kde.Foo /Bar Quit").unwrap();
          assert!(c.args.is_empty());
      }

      #[test]
      fn dbus_value_missing_method_errors() {
          assert!(matches!(
              parse_dbus_value("org.kde.Foo /Bar").unwrap_err(),
              BridgeError::Failed(_)
          ));
      }

      #[test]
      fn parses_exec_value() {
          let (prog, args) = parse_exec_value("steam -bigpicture").unwrap();
          assert_eq!(prog, "steam");
          assert_eq!(args, vec!["-bigpicture"]);
      }

      #[test]
      fn exec_empty_errors() {
          assert!(matches!(
              parse_exec_value("   ").unwrap_err(),
              BridgeError::Failed(_)
          ));
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/bridge/mod.rs`:
  ```rust
  pub mod os_launcher;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::os_launcher
  ```
  Expected: `test result: ok. 7 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): system launcher with moonlight/dbus/exec command builders"
  ```

---

## Task 5: File-backed `ProfileStore` (per-game GPU profile persistence)

**Files:**
- Create: `shell/src-tauri/src/bridge/profiles.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`

**Interfaces:**
- Produces:
  - `pub const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];`
  - `pub fn is_valid_profile(p: &str) -> bool`
  - `pub struct FileProfileStore { path: PathBuf }` implementing `ProfileStore`, persisting a flat `{gameId: profileId}` JSON map. Rejects invalid profile ids in `set`.
  - `pub fn default_profiles_path() -> PathBuf` — `$XDG_CONFIG_HOME/home-player/gpu-profiles.json`.
- Consumes: `ProfileStore` trait (Task 3).

Steps:

- [ ] Write `shell/src-tauri/src/bridge/profiles.rs` test-first (tests use a `tempfile` path, so file I/O is exercised without touching the real config):
  ```rust
  use std::collections::HashMap;
  use std::path::{Path, PathBuf};

  use crate::bridge::{BridgeError, ProfileStore};

  pub const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];

  pub fn is_valid_profile(p: &str) -> bool {
      GPU_PROFILES.contains(&p)
  }

  /// Default persistence path: $XDG_CONFIG_HOME/home-player/gpu-profiles.json
  /// (falls back to ~/.config/home-player/gpu-profiles.json).
  pub fn default_profiles_path() -> PathBuf {
      let base = std::env::var_os("XDG_CONFIG_HOME")
          .map(PathBuf::from)
          .filter(|p| !p.as_os_str().is_empty())
          .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
          .unwrap_or_else(|| PathBuf::from(".config"));
      base.join("home-player").join("gpu-profiles.json")
  }

  pub struct FileProfileStore {
      path: PathBuf,
  }

  impl FileProfileStore {
      pub fn new(path: impl Into<PathBuf>) -> Self {
          Self { path: path.into() }
      }

      fn read_map(&self) -> HashMap<String, String> {
          match std::fs::read(&self.path) {
              Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
              Err(_) => HashMap::new(),
          }
      }

      fn write_map(&self, map: &HashMap<String, String>) -> Result<(), BridgeError> {
          if let Some(parent) = self.path.parent() {
              std::fs::create_dir_all(parent)
                  .map_err(|e| BridgeError::Failed(format!("profiles dir: {e}")))?;
          }
          let bytes = serde_json::to_vec_pretty(map)
              .map_err(|e| BridgeError::Failed(format!("profiles encode: {e}")))?;
          std::fs::write(&self.path, bytes)
              .map_err(|e| BridgeError::Failed(format!("profiles write: {e}")))
      }

      #[doc(hidden)]
      pub fn path(&self) -> &Path {
          &self.path
      }
  }

  impl ProfileStore for FileProfileStore {
      fn get(&self, game_id: &str) -> Option<String> {
          self.read_map().get(game_id).cloned()
      }

      fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError> {
          if !is_valid_profile(profile) {
              return Err(BridgeError::Failed(format!("invalid gpu profile: {profile}")));
          }
          let mut map = self.read_map();
          map.insert(game_id.to_string(), profile.to_string());
          self.write_map(&map)
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      fn store() -> (tempfile::TempDir, FileProfileStore) {
          let dir = tempfile::tempdir().unwrap();
          let path = dir.path().join("gpu-profiles.json");
          (dir, FileProfileStore::new(path))
      }

      #[test]
      fn valid_profiles_are_the_three_ids() {
          assert_eq!(GPU_PROFILES, ["Q-8C", "Q-12C", "Q-24C"]);
          assert!(is_valid_profile("Q-12C"));
          assert!(!is_valid_profile("Q-99C"));
      }

      #[test]
      fn get_missing_returns_none() {
          let (_d, s) = store();
          assert_eq!(s.get("moonlight:gaming/Doom"), None);
      }

      #[test]
      fn set_then_get_roundtrips() {
          let (_d, s) = store();
          s.set("moonlight:gaming/Doom", "Q-24C").unwrap();
          assert_eq!(s.get("moonlight:gaming/Doom"), Some("Q-24C".to_string()));
      }

      #[test]
      fn set_persists_across_instances() {
          let (_d, s) = store();
          s.set("g1", "Q-8C").unwrap();
          let reopened = FileProfileStore::new(s.path().to_path_buf());
          assert_eq!(reopened.get("g1"), Some("Q-8C".to_string()));
      }

      #[test]
      fn set_rejects_invalid_profile() {
          let (_d, s) = store();
          assert!(matches!(
              s.set("g1", "garbage").unwrap_err(),
              BridgeError::Failed(_)
          ));
      }

      #[test]
      fn set_overwrites_existing() {
          let (_d, s) = store();
          s.set("g1", "Q-8C").unwrap();
          s.set("g1", "Q-12C").unwrap();
          assert_eq!(s.get("g1"), Some("Q-12C".to_string()));
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/bridge/mod.rs`:
  ```rust
  pub mod profiles;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::profiles
  ```
  Expected: `test result: ok. 6 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): file-backed per-game GPU profile store"
  ```

---

## Task 6: Input-event mapping (gamepad/CEC/key raw codes -> {dir, source})

**Files:**
- Create: `shell/src-tauri/src/input/mod.rs`
- Create: `shell/src-tauri/src/input/mapping.rs`
- Modify: `shell/src-tauri/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub enum Dir { Up, Down, Left, Right, Select, Back, Info }` with `pub fn as_str(&self) -> &'static str` returning EXACT `"up"|"down"|"left"|"right"|"select"|"back"|"info"` (`info` per spec R7 — opens the detail overlay; forwarded from gamepad Y / CEC info).
  - `pub enum Source { Gamepad, Cec, Key }` with `pub fn as_str(&self) -> &'static str` returning EXACT `"gamepad"|"cec"|"key"`.
  - `pub struct InputEvent { pub dir: Dir, pub source: Source }` with `pub fn to_json(&self) -> String` producing `{"dir":"...","source":"..."}` (matching the EXACT shared shape).
  - `pub fn map_gamepad(code: u16, dpad_x: i32, dpad_y: i32) -> Option<Dir>` — maps evdev D-pad axes + face-button key codes to `Dir`.
  - `pub fn map_cec(keycode: u8) -> Option<Dir>` — maps libcec user-control codes to `Dir`.
- Consumes: nothing (pure mapping).

Steps:

- [ ] Write `shell/src-tauri/src/input/mapping.rs` test-first. Use the standard Linux input event codes and libcec CEC user-control codes:
  ```rust
  /// Directional event vocabulary. as_str() values are the EXACT strings the
  /// web UI's window.__HOMEPLAYER_INPUT__ contract expects.
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Dir {
      Up,
      Down,
      Left,
      Right,
      Select,
      Back,
      Info,
  }

  impl Dir {
      pub fn as_str(&self) -> &'static str {
          match self {
              Dir::Up => "up",
              Dir::Down => "down",
              Dir::Left => "left",
              Dir::Right => "right",
              Dir::Select => "select",
              Dir::Back => "back",
              Dir::Info => "info",
          }
      }
  }

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub enum Source {
      Gamepad,
      Cec,
      Key,
  }

  impl Source {
      pub fn as_str(&self) -> &'static str {
          match self {
              Source::Gamepad => "gamepad",
              Source::Cec => "cec",
              Source::Key => "key",
          }
      }
  }

  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  pub struct InputEvent {
      pub dir: Dir,
      pub source: Source,
  }

  impl InputEvent {
      pub fn to_json(&self) -> String {
          // Hand-built to guarantee the exact {dir, source} key order/shape.
          format!(
              r#"{{"dir":"{}","source":"{}"}}"#,
              self.dir.as_str(),
              self.source.as_str()
          )
      }
  }

  // --- evdev codes (linux/input-event-codes.h) ---
  pub const BTN_SOUTH: u16 = 0x130; // A / cross -> select
  pub const BTN_EAST: u16 = 0x131; // B / circle -> back
  pub const BTN_NORTH: u16 = 0x133; // Y / triangle -> info (open detail overlay)
  pub const KEY_UP: u16 = 103;
  pub const KEY_DOWN: u16 = 108;
  pub const KEY_LEFT: u16 = 105;
  pub const KEY_RIGHT: u16 = 106;
  pub const KEY_ENTER: u16 = 28;
  pub const KEY_ESC: u16 = 1;

  /// Map a gamepad key code plus current D-pad hat axis values to a Dir.
  /// `dpad_x`/`dpad_y` are ABS_HAT0X / ABS_HAT0Y (-1, 0, +1); when nonzero
  /// they take precedence (hat motion). Otherwise `code` is a key press.
  pub fn map_gamepad(code: u16, dpad_x: i32, dpad_y: i32) -> Option<Dir> {
      if dpad_y < 0 {
          return Some(Dir::Up);
      }
      if dpad_y > 0 {
          return Some(Dir::Down);
      }
      if dpad_x < 0 {
          return Some(Dir::Left);
      }
      if dpad_x > 0 {
          return Some(Dir::Right);
      }
      match code {
          BTN_SOUTH | KEY_ENTER => Some(Dir::Select),
          BTN_EAST | KEY_ESC => Some(Dir::Back),
          BTN_NORTH => Some(Dir::Info),
          KEY_UP => Some(Dir::Up),
          KEY_DOWN => Some(Dir::Down),
          KEY_LEFT => Some(Dir::Left),
          KEY_RIGHT => Some(Dir::Right),
          _ => None,
      }
  }

  // --- libcec user-control codes (cec_user_control_code) ---
  pub const CEC_UP: u8 = 0x01;
  pub const CEC_DOWN: u8 = 0x02;
  pub const CEC_LEFT: u8 = 0x03;
  pub const CEC_RIGHT: u8 = 0x04;
  pub const CEC_SELECT: u8 = 0x00;
  pub const CEC_EXIT: u8 = 0x0D;
  pub const CEC_DISPLAY_INFORMATION: u8 = 0x35; // -> info (open detail overlay)

  /// Map a libcec user-control keycode to a Dir.
  pub fn map_cec(keycode: u8) -> Option<Dir> {
      match keycode {
          CEC_UP => Some(Dir::Up),
          CEC_DOWN => Some(Dir::Down),
          CEC_LEFT => Some(Dir::Left),
          CEC_RIGHT => Some(Dir::Right),
          CEC_SELECT => Some(Dir::Select),
          CEC_EXIT => Some(Dir::Back),
          CEC_DISPLAY_INFORMATION => Some(Dir::Info),
          _ => None,
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn dir_strings_are_exact_contract() {
          assert_eq!(Dir::Up.as_str(), "up");
          assert_eq!(Dir::Down.as_str(), "down");
          assert_eq!(Dir::Left.as_str(), "left");
          assert_eq!(Dir::Right.as_str(), "right");
          assert_eq!(Dir::Select.as_str(), "select");
          assert_eq!(Dir::Back.as_str(), "back");
          assert_eq!(Dir::Info.as_str(), "info");
      }

      #[test]
      fn source_strings_are_exact_contract() {
          assert_eq!(Source::Gamepad.as_str(), "gamepad");
          assert_eq!(Source::Cec.as_str(), "cec");
          assert_eq!(Source::Key.as_str(), "key");
      }

      #[test]
      fn event_json_matches_shared_shape() {
          let e = InputEvent { dir: Dir::Left, source: Source::Cec };
          assert_eq!(e.to_json(), r#"{"dir":"left","source":"cec"}"#);
      }

      #[test]
      fn gamepad_dpad_hat_takes_precedence() {
          assert_eq!(map_gamepad(0, 0, -1), Some(Dir::Up));
          assert_eq!(map_gamepad(0, 0, 1), Some(Dir::Down));
          assert_eq!(map_gamepad(0, -1, 0), Some(Dir::Left));
          assert_eq!(map_gamepad(0, 1, 0), Some(Dir::Right));
      }

      #[test]
      fn gamepad_face_buttons() {
          assert_eq!(map_gamepad(BTN_SOUTH, 0, 0), Some(Dir::Select));
          assert_eq!(map_gamepad(BTN_EAST, 0, 0), Some(Dir::Back));
          assert_eq!(map_gamepad(BTN_NORTH, 0, 0), Some(Dir::Info));
      }

      #[test]
      fn gamepad_arrow_keys() {
          assert_eq!(map_gamepad(KEY_UP, 0, 0), Some(Dir::Up));
          assert_eq!(map_gamepad(KEY_ENTER, 0, 0), Some(Dir::Select));
          assert_eq!(map_gamepad(KEY_ESC, 0, 0), Some(Dir::Back));
      }

      #[test]
      fn gamepad_unknown_code_is_none() {
          assert_eq!(map_gamepad(9999, 0, 0), None);
      }

      #[test]
      fn cec_codes_map_to_dirs() {
          assert_eq!(map_cec(CEC_UP), Some(Dir::Up));
          assert_eq!(map_cec(CEC_DOWN), Some(Dir::Down));
          assert_eq!(map_cec(CEC_LEFT), Some(Dir::Left));
          assert_eq!(map_cec(CEC_RIGHT), Some(Dir::Right));
          assert_eq!(map_cec(CEC_SELECT), Some(Dir::Select));
          assert_eq!(map_cec(CEC_EXIT), Some(Dir::Back));
          assert_eq!(map_cec(CEC_DISPLAY_INFORMATION), Some(Dir::Info));
      }

      #[test]
      fn cec_unknown_code_is_none() {
          assert_eq!(map_cec(0xFF), None);
      }
  }
  ```

- [ ] Create `shell/src-tauri/src/input/mod.rs`:
  ```rust
  pub mod mapping;

  pub use mapping::{map_cec, map_gamepad, Dir, InputEvent, Source};
  ```

- [ ] Declare the module in `shell/src-tauri/src/lib.rs`:
  ```rust
  pub mod input;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml input::mapping
  ```
  Expected: `test result: ok. 9 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): input-event mapping for gamepad/cec/key to {dir,source}"
  ```

---

## Task 7: Input forwarding sink (trait) + JS-eval forwarder

**Files:**
- Create: `shell/src-tauri/src/input/forward.rs`
- Modify: `shell/src-tauri/src/input/mod.rs`

**Interfaces:**
- Produces:
  - `pub trait InputSink: Send + Sync { fn emit(&self, event: &InputEvent); }` — the seam between raw input threads and the webview.
  - `pub fn js_call(event: &InputEvent) -> String` — pure function producing the JS string `window.__HOMEPLAYER_INPUT__({...})` evaluated against the webview. Uses the EXACT global name.
- Consumes: `InputEvent` (Task 6); Plan C's `window.__HOMEPLAYER_INPUT__` global (consumed at runtime by the JS we build here).

Steps:

- [ ] Write `shell/src-tauri/src/input/forward.rs` test-first:
  ```rust
  use crate::input::InputEvent;

  /// The seam between raw input device threads and the webview.
  pub trait InputSink: Send + Sync {
      fn emit(&self, event: &InputEvent);
  }

  /// Build the JS that delivers an input event to the web UI.
  /// Calls the EXACT global the web UI (Plan C) registers.
  pub fn js_call(event: &InputEvent) -> String {
      format!("window.__HOMEPLAYER_INPUT__ && window.__HOMEPLAYER_INPUT__({});", event.to_json())
  }

  #[cfg(test)]
  mod tests {
      use super::*;
      use crate::input::{Dir, Source};

      #[test]
      fn js_call_uses_exact_global_and_shape() {
          let e = InputEvent { dir: Dir::Select, source: Source::Gamepad };
          assert_eq!(
              js_call(&e),
              r#"window.__HOMEPLAYER_INPUT__ && window.__HOMEPLAYER_INPUT__({"dir":"select","source":"gamepad"});"#
          );
      }

      #[test]
      fn sink_receives_emitted_events() {
          use std::sync::Mutex;
          struct Collect(Mutex<Vec<String>>);
          impl InputSink for Collect {
              fn emit(&self, event: &InputEvent) {
                  self.0.lock().unwrap().push(event.to_json());
              }
          }
          let sink = Collect(Mutex::new(Vec::new()));
          sink.emit(&InputEvent { dir: Dir::Up, source: Source::Cec });
          sink.emit(&InputEvent { dir: Dir::Back, source: Source::Cec });
          assert_eq!(
              *sink.0.lock().unwrap(),
              vec![
                  r#"{"dir":"up","source":"cec"}"#.to_string(),
                  r#"{"dir":"back","source":"cec"}"#.to_string(),
              ]
          );
      }
  }
  ```

- [ ] Add to `shell/src-tauri/src/input/mod.rs`:
  ```rust
  pub mod forward;

  pub use forward::{js_call, InputSink};
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml input::forward
  ```
  Expected: `test result: ok. 2 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): input sink trait and __HOMEPLAYER_INPUT__ js forwarder"
  ```

---

## Task 8: Tauri command handlers (`bridge_capabilities`, `bridge_launch`, `bridge_pick_gpu_profile`)

**Files:**
- Create: `shell/src-tauri/src/commands.rs`
- Modify: `shell/src-tauri/src/lib.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`

> The Tauri command layer and the injected `window.__HOMEPLAYER_BRIDGE__` call through `dyn Bridge` (spec R2). `AppState` holds a single `Arc<dyn Bridge>`; each command delegates to the corresponding `Bridge` method. The concrete `DesktopBridge` (which wraps `OsLauncher`/`ProfileStore`/`GpuPicker` and the `dispatch`/`pick_and_persist` helpers) is built in Task 8a; here we keep the testable `pick_and_persist` helper that `DesktopBridge` reuses, and the `GpuPicker` trait.

**Interfaces:**
- Produces (Rust side, callable from JS via Tauri `invoke`, each delegating to `state.bridge`):
  - `bridge_capabilities(state) -> Vec<String>` => `state.bridge.capabilities()`.
  - `bridge_launch(state, action: Action) -> Result<(), String>` => `state.bridge.launch(action)`; maps `BridgeError` to a `String` so JS sees a rejected promise.
  - `bridge_pick_gpu_profile(state, game_id: String) -> Result<Option<String>, String>` => `state.bridge.pick_gpu_profile(&game_id)`.
  - `pub struct AppState { bridge: Arc<dyn Bridge> }`.
  - `pub fn pick_and_persist(picker, profiles, game_id) -> Result<Option<String>, String>` — testable core reused by `DesktopBridge::pick_gpu_profile`.
- Consumes: the canonical `Bridge` trait, `Action`, `BridgeError`; the D-internal `GpuPicker`/`ProfileStore` seams.

Steps:

- [ ] Add the `GpuPicker` trait to `shell/src-tauri/src/bridge/mod.rs` (after `ProfileStore`):
  ```rust
  /// Opens a native picker and returns the chosen GPU profile id, or None if cancelled.
  /// Behind a trait so command logic is testable without a real dialog.
  pub trait GpuPicker: Send + Sync {
      fn pick(&self, game_id: &str, current: Option<&str>) -> Option<String>;
  }
  ```

- [ ] Write `shell/src-tauri/src/commands.rs`. The Tauri `#[tauri::command]` functions are thin and delegate to `dyn Bridge`; the testable core reused by `DesktopBridge` is `pick_and_persist`:
  ```rust
  use std::sync::Arc;

  use crate::bridge::{Bridge, Action, GpuPicker, ProfileStore};

  pub struct AppState {
      pub bridge: Arc<dyn Bridge>,
  }

  /// Core of pick_gpu_profile, free of Tauri so it is unit-testable.
  /// Reused by DesktopBridge::pick_gpu_profile (Task 8a).
  pub fn pick_and_persist(
      picker: &dyn GpuPicker,
      profiles: &dyn ProfileStore,
      game_id: &str,
  ) -> Result<Option<String>, String> {
      let current = profiles.get(game_id);
      match picker.pick(game_id, current.as_deref()) {
          Some(chosen) => {
              profiles
                  .set(game_id, &chosen)
                  .map_err(|e| e.to_string())?;
              Ok(Some(chosen))
          }
          None => Ok(None),
      }
  }

  #[tauri::command]
  pub fn bridge_capabilities(state: tauri::State<'_, AppState>) -> Vec<String> {
      state.bridge.capabilities()
  }

  #[tauri::command]
  pub fn bridge_launch(
      state: tauri::State<'_, AppState>,
      action: Action,
  ) -> Result<(), String> {
      state.bridge.launch(action).map_err(|e| e.to_string())
  }

  #[tauri::command]
  pub fn bridge_pick_gpu_profile(
      state: tauri::State<'_, AppState>,
      game_id: String,
  ) -> Result<Option<String>, String> {
      state.bridge.pick_gpu_profile(&game_id).map_err(|e| e.to_string())
  }

  #[cfg(test)]
  mod tests {
      use super::*;
      use crate::bridge::BridgeError;
      use std::sync::Mutex;

      struct FixedPicker(Option<String>);
      impl GpuPicker for FixedPicker {
          fn pick(&self, _game_id: &str, _current: Option<&str>) -> Option<String> {
              self.0.clone()
          }
      }

      struct MemProfiles(Mutex<std::collections::HashMap<String, String>>);
      impl ProfileStore for MemProfiles {
          fn get(&self, game_id: &str) -> Option<String> {
              self.0.lock().unwrap().get(game_id).cloned()
          }
          fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError> {
              if !crate::bridge::profiles::is_valid_profile(profile) {
                  return Err(BridgeError::Failed("invalid".into()));
              }
              self.0.lock().unwrap().insert(game_id.into(), profile.into());
              Ok(())
          }
      }
      fn mem() -> MemProfiles {
          MemProfiles(Mutex::new(std::collections::HashMap::new()))
      }

      // (capabilities() is exercised in Task 8a via DesktopBridge::capabilities,
      // which returns the full TV set incl. "details".)

      #[test]
      fn pick_persists_chosen_profile() {
          let picker = FixedPicker(Some("Q-24C".into()));
          let profiles = mem();
          let out = pick_and_persist(&picker, &profiles, "g1").unwrap();
          assert_eq!(out, Some("Q-24C".to_string()));
          assert_eq!(profiles.get("g1"), Some("Q-24C".to_string()));
      }

      #[test]
      fn cancelled_pick_returns_none_and_persists_nothing() {
          let picker = FixedPicker(None);
          let profiles = mem();
          let out = pick_and_persist(&picker, &profiles, "g1").unwrap();
          assert_eq!(out, None);
          assert_eq!(profiles.get("g1"), None);
      }

      #[test]
      fn invalid_chosen_profile_errors() {
          let picker = FixedPicker(Some("garbage".into()));
          let profiles = mem();
          assert!(pick_and_persist(&picker, &profiles, "g1").is_err());
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/lib.rs`:
  ```rust
  pub mod commands;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml commands
  ```
  Expected: `test result: ok. 3 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): tauri command handlers delegating to dyn Bridge"
  ```

---

## Task 8a: `DesktopBridge` (impl `Bridge`) + `select_bridge()`

> **Spec R2.** `DesktopBridge` is the desktop/Linux implementation of the canonical `Bridge` trait. It wraps the D-internal `OsLauncher` + `ProfileStore` + `GpuPicker` seams and reuses the `dispatch` (Task 3) and `pick_and_persist` (Task 8) helpers. Plan E's `AndroidBridge` is the sibling `impl Bridge`. `select_bridge()` cfg-selects between them so the Tauri command layer and the injected `window.__HOMEPLAYER_BRIDGE__` always call through `dyn Bridge`.

**Files:**
- Create: `shell/src-tauri/src/bridge/desktop.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`

**Interfaces:**
- Produces:
  - `pub struct DesktopBridge { launcher: Arc<dyn OsLauncher>, profiles: Arc<dyn ProfileStore>, picker: Arc<dyn GpuPicker> }` implementing `Bridge`:
    - `capabilities()` => `["play_video","exec","dbus","moonlight","details"]` (the `CAPABILITIES` constant).
    - `launch(action)` => `dispatch(&*self.launcher, &*self.profiles, &action)`.
    - `pick_gpu_profile(game_id)` => `pick_and_persist(...)` mapped from `String` error back to `BridgeError::Failed`.
  - `pub fn select_bridge() -> Box<dyn Bridge>` (EXACT R2 signature) — `#[cfg(not(target_os = "android"))]` returns a `DesktopBridge` wired with `SystemLauncher` + `FileProfileStore` + the real picker; the `#[cfg(target_os = "android")]` arm is provided by Plan E (returns `AndroidBridge`). The desktop GPU picker needs a `tauri::AppHandle` that only exists inside Tauri's `setup`, so `DialogGpuPicker` holds a deferred handle (a `OnceLock<AppHandle>` set in `setup`); this keeps `select_bridge()`'s signature parameterless per R2.
- Consumes: `Bridge`, `Action`, `BridgeError`, `CAPABILITIES`, `dispatch`, `pick_and_persist`, `OsLauncher`, `ProfileStore`, `GpuPicker`, `SystemLauncher`, `FileProfileStore`, `DialogGpuPicker`.

Steps:

- [ ] Write `shell/src-tauri/src/bridge/desktop.rs` test-first (the `Bridge` impl is exercised through fakes; `select_bridge` wiring is thin):
  ```rust
  use std::sync::Arc;

  use crate::bridge::{
      dispatch::dispatch, Action, Bridge, BridgeError, GpuPicker, OsLauncher, ProfileStore,
      CAPABILITIES,
  };
  use crate::commands::pick_and_persist;

  pub struct DesktopBridge {
      pub launcher: Arc<dyn OsLauncher>,
      pub profiles: Arc<dyn ProfileStore>,
      pub picker: Arc<dyn GpuPicker>,
  }

  impl Bridge for DesktopBridge {
      fn capabilities(&self) -> Vec<String> {
          CAPABILITIES.iter().map(|s| s.to_string()).collect()
      }

      fn launch(&self, action: Action) -> Result<(), BridgeError> {
          dispatch(self.launcher.as_ref(), self.profiles.as_ref(), &action)
      }

      fn pick_gpu_profile(&self, game_id: &str) -> Result<Option<String>, BridgeError> {
          pick_and_persist(self.picker.as_ref(), self.profiles.as_ref(), game_id)
              .map_err(BridgeError::Failed)
      }
  }

  /// cfg-select the bridge for the current platform (spec R2; EXACT signature).
  /// The Android arm (AndroidBridge) is supplied by Plan E.
  /// DialogGpuPicker holds a deferred AppHandle (OnceLock) set in setup, so this
  /// stays parameterless.
  #[cfg(not(target_os = "android"))]
  pub fn select_bridge() -> Box<dyn Bridge> {
      use crate::bridge::{
          gpu_picker::DialogGpuPicker, os_launcher::SystemLauncher,
          profiles::{default_profiles_path, FileProfileStore},
      };
      Box::new(DesktopBridge {
          launcher: Arc::new(SystemLauncher),
          profiles: Arc::new(FileProfileStore::new(default_profiles_path())),
          picker: Arc::new(DialogGpuPicker::new_deferred()),
      })
  }

  #[cfg(test)]
  mod tests {
      use super::*;
      use std::cell::RefCell;
      use std::collections::HashMap;
      use std::sync::Mutex;

      #[derive(Default)]
      struct FakeLauncher(RefCell<Vec<String>>);
      impl OsLauncher for FakeLauncher {
          fn exec(&self, v: &str) -> Result<(), BridgeError> {
              self.0.borrow_mut().push(format!("exec:{v}"));
              Ok(())
          }
          fn dbus(&self, _v: &str) -> Result<(), BridgeError> { Ok(()) }
          fn moonlight(&self, _h: &str, _a: &str, _g: Option<&str>) -> Result<(), BridgeError> {
              Ok(())
          }
      }
      unsafe impl Sync for FakeLauncher {}

      struct MemProfiles(Mutex<HashMap<String, String>>);
      impl ProfileStore for MemProfiles {
          fn get(&self, id: &str) -> Option<String> { self.0.lock().unwrap().get(id).cloned() }
          fn set(&self, id: &str, p: &str) -> Result<(), BridgeError> {
              if !crate::bridge::profiles::is_valid_profile(p) {
                  return Err(BridgeError::Failed("invalid".into()));
              }
              self.0.lock().unwrap().insert(id.into(), p.into());
              Ok(())
          }
      }
      struct FixedPicker(Option<String>);
      impl GpuPicker for FixedPicker {
          fn pick(&self, _g: &str, _c: Option<&str>) -> Option<String> { self.0.clone() }
      }

      fn bridge(picked: Option<String>) -> DesktopBridge {
          DesktopBridge {
              launcher: Arc::new(FakeLauncher::default()),
              profiles: Arc::new(MemProfiles(Mutex::new(HashMap::new()))),
              picker: Arc::new(FixedPicker(picked)),
          }
      }

      #[test]
      fn capabilities_are_the_full_tv_set_incl_details() {
          assert_eq!(
              bridge(None).capabilities(),
              vec!["play_video", "exec", "dbus", "moonlight", "details"]
          );
      }

      #[test]
      fn launch_routes_through_dispatch() {
          let b = bridge(None);
          b.launch(Action { r#type: "exec".into(), value: "steam".into() }).unwrap();
      }

      #[test]
      fn launch_details_is_unsupported_via_bridge() {
          let b = bridge(None);
          let err = b
              .launch(Action { r#type: "details".into(), value: "x".into() })
              .unwrap_err();
          assert!(matches!(err, BridgeError::Unsupported(_)));
      }

      #[test]
      fn pick_gpu_profile_persists() {
          let b = bridge(Some("Q-24C".into()));
          assert_eq!(b.pick_gpu_profile("g1").unwrap(), Some("Q-24C".to_string()));
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/bridge/mod.rs`:
  ```rust
  pub mod desktop;

  pub use desktop::{select_bridge, DesktopBridge};
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::desktop
  ```
  Expected: `test result: ok. 4 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): DesktopBridge impl Bridge and select_bridge"
  ```

---

## Task 9: Native GPU picker dialog + real `GpuPicker` impl

**Files:**
- Create: `shell/src-tauri/src/bridge/gpu_picker.rs`
- Modify: `shell/src-tauri/src/bridge/mod.rs`
- Modify: `shell/src-tauri/Cargo.toml`

**Interfaces:**
- Produces:
  - `pub struct DialogGpuPicker { app: std::sync::OnceLock<tauri::AppHandle> }` implementing `GpuPicker` via a blocking native dialog (`tauri-plugin-dialog`) offering the three profiles. The handle is deferred (set in Tauri `setup`) so `select_bridge()` can build the picker before the `AppHandle` exists: `pub fn new_deferred() -> Self`, `pub fn set_handle(&self, app: tauri::AppHandle)`, and `pub fn new(app: tauri::AppHandle) -> Self` for direct construction in tests/integration.
  - `pub fn picker_choices(current: Option<&str>) -> Vec<String>` — pure helper building the labelled choice list (marks the current/recommended profile), testable without a dialog.
- Consumes: `GpuPicker`, `GPU_PROFILES`.

Steps:

- [ ] Add `tauri-plugin-dialog` to `shell/src-tauri/Cargo.toml`:
  ```toml
  tauri-plugin-dialog = "2"
  ```

- [ ] Write `shell/src-tauri/src/bridge/gpu_picker.rs`. Keep the dialog itself thin and the label-building pure/testable:
  ```rust
  use crate::bridge::{profiles::GPU_PROFILES, GpuPicker};

  /// Build the ordered choice labels for the picker; the current profile is
  /// suffixed with " (current)" so the user sees what is persisted.
  pub fn picker_choices(current: Option<&str>) -> Vec<String> {
      GPU_PROFILES
          .iter()
          .map(|p| {
              if Some(*p) == current {
                  format!("{p} (current)")
              } else {
                  p.to_string()
              }
          })
          .collect()
  }

  /// Strip any " (current)" suffix and validate the result is a real profile id.
  pub fn parse_choice(label: &str) -> Option<String> {
      let id = label.strip_suffix(" (current)").unwrap_or(label);
      if GPU_PROFILES.contains(&id) {
          Some(id.to_string())
      } else {
          None
      }
  }

  pub struct DialogGpuPicker {
      app: std::sync::OnceLock<tauri::AppHandle>,
  }

  impl DialogGpuPicker {
      /// Build with the handle deferred; call set_handle in Tauri setup.
      pub fn new_deferred() -> Self {
          Self { app: std::sync::OnceLock::new() }
      }

      /// Build with the handle already known (tests / direct integration).
      pub fn new(app: tauri::AppHandle) -> Self {
          let cell = std::sync::OnceLock::new();
          let _ = cell.set(app);
          Self { app: cell }
      }

      /// Set the deferred handle once it exists (called from setup).
      pub fn set_handle(&self, app: tauri::AppHandle) {
          let _ = self.app.set(app);
      }
  }

  impl GpuPicker for DialogGpuPicker {
      fn pick(&self, game_id: &str, current: Option<&str>) -> Option<String> {
          use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

          let app = match self.app.get() {
              Some(app) => app,
              None => return None, // handle not yet set; cannot show a dialog
          };

          // WebKitGTK has no built-in radio-list dialog; present the three
          // profiles as buttons on a blocking message dialog.
          let choices = picker_choices(current);
          let buttons = MessageDialogButtons::OkCancelCustom(
              choices.first().cloned().unwrap_or_default(),
              "Cancel".to_string(),
          );
          // For a 3-way choice we chain: ask Q-8C? then Q-12C? then Q-24C?.
          for choice in &choices {
              let picked = app
                  .dialog()
                  .message(format!("GPU profile for this game?\n{choice}"))
                  .title(format!("GPU Profile — {game_id}"))
                  .buttons(MessageDialogButtons::OkCancelCustom(
                      "Use".to_string(),
                      "Next".to_string(),
                  ))
                  .blocking_show();
              if picked {
                  return parse_choice(choice);
              }
              let _ = &buttons; // keep type referenced; not all backends expose lists
          }
          None
      }
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn choices_are_the_three_profiles_in_order() {
          assert_eq!(picker_choices(None), vec!["Q-8C", "Q-12C", "Q-24C"]);
      }

      #[test]
      fn current_profile_is_marked() {
          assert_eq!(
              picker_choices(Some("Q-12C")),
              vec!["Q-8C", "Q-12C (current)", "Q-24C"]
          );
      }

      #[test]
      fn parse_choice_strips_current_suffix() {
          assert_eq!(parse_choice("Q-12C (current)"), Some("Q-12C".to_string()));
          assert_eq!(parse_choice("Q-8C"), Some("Q-8C".to_string()));
      }

      #[test]
      fn parse_choice_rejects_unknown() {
          assert_eq!(parse_choice("Cancel"), None);
          assert_eq!(parse_choice("garbage"), None);
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/bridge/mod.rs`:
  ```rust
  pub mod gpu_picker;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::gpu_picker
  ```
  Expected: `test result: ok. 4 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): native GPU profile picker dialog"
  ```

---

## Task 10: Bridge JS injection (preload script defining `window.__HOMEPLAYER_BRIDGE__`)

**Files:**
- Create: `shell/src-tauri/src/bridge/inject.rs`
- Create: `shell/src-tauri/src/bridge/bridge.js`
- Modify: `shell/src-tauri/src/bridge/mod.rs`

**Interfaces:**
- Produces:
  - `pub const BRIDGE_JS: &str` — the preload JS (included via `include_str!`) that defines `window.__HOMEPLAYER_BRIDGE__` with `capabilities()`, `launch(action)`, `pickGpuProfile(gameId)`, each delegating to the corresponding Tauri command via `window.__TAURI__.core.invoke`.
  - `pub fn bridge_init_script() -> String` — returns `BRIDGE_JS` for use as a Tauri `init_script`.
- Consumes: the Bridge JS contract (shared); Tauri commands from Task 8.

Steps:

- [ ] Create `shell/src-tauri/src/bridge/bridge.js` (the injected preload — defines the EXACT global surface):
  ```javascript
  // Injected by the Home Player TV shell before the web UI loads.
  // Defines window.__HOMEPLAYER_BRIDGE__ delegating to Tauri commands.
  (function () {
    const invoke = window.__TAURI__.core.invoke;
    window.__HOMEPLAYER_BRIDGE__ = {
      capabilities: function () {
        // Synchronous contract; mirrors the Rust CAPABILITIES the
        // bridge_capabilities command (dyn Bridge::capabilities) returns.
        // "details" is universally supported and handled in-UI.
        return ["play_video", "exec", "dbus", "moonlight", "details"];
      },
      launch: function (action) {
        // action.type is the JSON field (r#type on the Rust Action).
        return invoke("bridge_launch", { action: action });
      },
      pickGpuProfile: function (gameId) {
        return invoke("bridge_pick_gpu_profile", { gameId: gameId });
      },
    };
  })();
  ```

- [ ] Write `shell/src-tauri/src/bridge/inject.rs` test-first (assert the injected JS names the exact globals and commands):
  ```rust
  pub const BRIDGE_JS: &str = include_str!("bridge.js");

  pub fn bridge_init_script() -> String {
      BRIDGE_JS.to_string()
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn defines_the_exact_bridge_global() {
          assert!(BRIDGE_JS.contains("window.__HOMEPLAYER_BRIDGE__"));
      }

      #[test]
      fn exposes_the_three_methods() {
          assert!(BRIDGE_JS.contains("capabilities"));
          assert!(BRIDGE_JS.contains("launch"));
          assert!(BRIDGE_JS.contains("pickGpuProfile"));
      }

      #[test]
      fn advertises_the_full_capability_vocabulary() {
          assert!(BRIDGE_JS.contains(r#""play_video""#));
          assert!(BRIDGE_JS.contains(r#""exec""#));
          assert!(BRIDGE_JS.contains(r#""dbus""#));
          assert!(BRIDGE_JS.contains(r#""moonlight""#));
          assert!(BRIDGE_JS.contains(r#""details""#));
      }

      #[test]
      fn delegates_to_the_named_tauri_commands() {
          assert!(BRIDGE_JS.contains("bridge_launch"));
          assert!(BRIDGE_JS.contains("bridge_pick_gpu_profile"));
      }
  }
  ```

- [ ] Declare the module in `shell/src-tauri/src/bridge/mod.rs`:
  ```rust
  pub mod inject;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml bridge::inject
  ```
  Expected: `test result: ok. 4 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): inject window.__HOMEPLAYER_BRIDGE__ preload script"
  ```

---

## Task 11: Gamepad reader (evdev) feeding the InputSink

**Files:**
- Create: `shell/src-tauri/src/input/gamepad.rs`
- Modify: `shell/src-tauri/src/input/mod.rs`
- Modify: `shell/src-tauri/Cargo.toml`

**Interfaces:**
- Produces:
  - `pub fn classify_evdev(ev_type: u16, code: u16, value: i32) -> Option<Dir>` — pure: turns a raw evdev event triple into a `Dir` on key-press (value==1) / hat motion. Uses `map_gamepad`. Testable without a device.
  - `pub fn spawn_gamepad_reader(sink: Arc<dyn InputSink>)` — opens evdev devices in a background thread and emits gamepad events. (Thin; not unit-tested — covered by `classify_evdev` tests.)
- Consumes: `map_gamepad`, `Dir`, `Source`, `InputEvent`, `InputSink`.

Steps:

- [ ] Add `evdev` to `shell/src-tauri/Cargo.toml`:
  ```toml
  evdev = "0.12"
  ```

- [ ] Write `shell/src-tauri/src/input/gamepad.rs` test-first (pure classifier; the device loop is thin):
  ```rust
  use std::sync::Arc;

  use crate::input::mapping::{map_gamepad, Dir};
  use crate::input::{InputEvent, InputSink, Source};

  // evdev event types (linux/input-event-codes.h)
  const EV_KEY: u16 = 0x01;
  const EV_ABS: u16 = 0x03;
  const ABS_HAT0X: u16 = 0x10;
  const ABS_HAT0Y: u16 = 0x11;

  /// Translate a single raw evdev event into a directional Dir, or None.
  /// Key events fire on press (value == 1). Hat axes fire on nonzero value.
  pub fn classify_evdev(ev_type: u16, code: u16, value: i32) -> Option<Dir> {
      match ev_type {
          EV_KEY if value == 1 => map_gamepad(code, 0, 0),
          EV_ABS if code == ABS_HAT0X => map_gamepad(0, value, 0),
          EV_ABS if code == ABS_HAT0Y => map_gamepad(0, 0, value),
          _ => None,
      }
  }

  /// Open all gamepad-like evdev devices and forward directional events.
  /// Runs forever in a background thread.
  pub fn spawn_gamepad_reader(sink: Arc<dyn InputSink>) {
      std::thread::spawn(move || {
          let mut devices: Vec<evdev::Device> = evdev::enumerate()
              .map(|(_path, dev)| dev)
              .filter(|d| {
                  d.supported_keys()
                      .map_or(false, |k| k.contains(evdev::Key::BTN_SOUTH))
              })
              .collect();
          loop {
              for dev in &mut devices {
                  if let Ok(events) = dev.fetch_events() {
                      for ev in events {
                          if let Some(dir) = classify_evdev(
                              ev.event_type().0,
                              ev.code(),
                              ev.value(),
                          ) {
                              sink.emit(&InputEvent { dir, source: Source::Gamepad });
                          }
                      }
                  }
              }
              std::thread::sleep(std::time::Duration::from_millis(8));
          }
      });
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn key_press_select() {
          // EV_KEY, BTN_SOUTH (0x130), press
          assert_eq!(classify_evdev(0x01, 0x130, 1), Some(Dir::Select));
      }

      #[test]
      fn key_release_is_ignored() {
          assert_eq!(classify_evdev(0x01, 0x130, 0), None);
      }

      #[test]
      fn hat_y_up_and_down() {
          assert_eq!(classify_evdev(0x03, 0x11, -1), Some(Dir::Up));
          assert_eq!(classify_evdev(0x03, 0x11, 1), Some(Dir::Down));
      }

      #[test]
      fn hat_x_left_and_right() {
          assert_eq!(classify_evdev(0x03, 0x10, -1), Some(Dir::Left));
          assert_eq!(classify_evdev(0x03, 0x10, 1), Some(Dir::Right));
      }

      #[test]
      fn unrelated_event_is_none() {
          assert_eq!(classify_evdev(0x02, 0x00, 1), None);
      }
  }
  ```

- [ ] Add to `shell/src-tauri/src/input/mod.rs`:
  ```rust
  pub mod gamepad;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml input::gamepad
  ```
  Expected: `test result: ok. 5 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): evdev gamepad reader forwarding directional events"
  ```

---

## Task 12: CEC reader (libcec) feeding the InputSink

**Files:**
- Create: `shell/src-tauri/src/input/cec.rs`
- Modify: `shell/src-tauri/src/input/mod.rs`
- Modify: `shell/src-tauri/Cargo.toml`

**Interfaces:**
- Produces:
  - `pub fn classify_cec(keycode: u8) -> Option<InputEvent>` — pure: wraps `map_cec` and tags `Source::Cec`. Testable without hardware.
  - `pub fn spawn_cec_reader(sink: Arc<dyn InputSink>)` — initialises libcec in a background thread and forwards key-press events (thin; behind `#[cfg(feature = "cec")]` so the crate builds where libcec is absent).
- Consumes: `map_cec`, `InputEvent`, `Source`, `InputSink`.

Steps:

- [ ] Add an optional `cec-rs` dependency + feature to `shell/src-tauri/Cargo.toml`:
  ```toml
  [dependencies.cec-rs]
  version = "8"
  optional = true

  [features]
  cec = ["dep:cec-rs"]
  ```

- [ ] Write `shell/src-tauri/src/input/cec.rs` test-first. The pure classifier is always compiled; the device loop is feature-gated:
  ```rust
  use std::sync::Arc;

  use crate::input::mapping::map_cec;
  use crate::input::{InputEvent, InputSink, Source};

  /// Translate a libcec user-control keycode into a tagged InputEvent.
  pub fn classify_cec(keycode: u8) -> Option<InputEvent> {
      map_cec(keycode).map(|dir| InputEvent { dir, source: Source::Cec })
  }

  /// Initialise libcec and forward directional key presses.
  /// Compiled only when the `cec` feature is enabled (libcec present).
  #[cfg(feature = "cec")]
  pub fn spawn_cec_reader(sink: Arc<dyn InputSink>) {
      use cec_rs::{CecConnectionCfgBuilder, CecKeypress};

      std::thread::spawn(move || {
          let sink_cb = Arc::clone(&sink);
          let cfg = CecConnectionCfgBuilder::default()
              .device_name("HomePlayer".to_string())
              .key_press_callback(Box::new(move |kp: CecKeypress| {
                  if let Some(ev) = classify_cec(kp.keycode as u8) {
                      sink_cb.emit(&ev);
                  }
              }))
              .build()
              .expect("cec config");
          if let Ok(_conn) = cfg.autodetect().and_then(|cfg| cfg.open()) {
              loop {
                  std::thread::sleep(std::time::Duration::from_secs(3600));
              }
          }
      });
  }

  /// No-op when libcec is unavailable.
  #[cfg(not(feature = "cec"))]
  pub fn spawn_cec_reader(_sink: Arc<dyn InputSink>) {}

  #[cfg(test)]
  mod tests {
      use super::*;
      use crate::input::Dir;

      #[test]
      fn classify_cec_tags_source_and_dir() {
          let ev = classify_cec(0x01).unwrap();
          assert_eq!(ev.dir, Dir::Up);
          assert_eq!(ev.source, Source::Cec);
      }

      #[test]
      fn classify_cec_select() {
          assert_eq!(classify_cec(0x00).unwrap().dir, Dir::Select);
      }

      #[test]
      fn classify_cec_unknown_is_none() {
          assert!(classify_cec(0xAB).is_none());
      }
  }
  ```

- [ ] Add to `shell/src-tauri/src/input/mod.rs`:
  ```rust
  pub mod cec;
  ```

- [ ] Run the test (default features, libcec NOT required). Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml input::cec
  ```
  Expected: `test result: ok. 3 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): libcec reader (feature-gated) forwarding cec events"
  ```

---

## Task 13: The single IPID seam — `IpidTransport` trait + `RealIpidTransport` (one crate)

> **Spec R3.** This plan defines ONE IPID seam: the `IpidTransport` trait + `IpidError` enum in `shell/src-tauri/src/ipid.rs`, plus exactly ONE real implementation `RealIpidTransport` in `ipid_real.rs` that wraps a SINGLE IPID crate — `ipid-ipc` (the gRPC daemon client) at `../../ipid/ipc`, built with its `grpc` feature. There is NO `ipid_node` / `DirectController` (those are dropped). Plan E's Android entry point also consumes this seam by handing a `Box<dyn IpidTransport>` to D's `run_shell` hook (Task 14). The trait + the pure URL assembly are what this plan owns and tests; the real `ipid-ipc` calls are confirmed at integration via the explicit `cargo doc -p ipid-ipc` verification step below.

**Files:**
- Create: `shell/src-tauri/src/ipid.rs` (the trait + `IpidError` + pure URL builder)
- Create: `shell/src-tauri/src/ipid_real.rs` (the one real `ipid-ipc`-backed impl)
- Modify: `shell/src-tauri/src/lib.rs`
- Modify: `shell/src-tauri/Cargo.toml`

**Interfaces:**
- Produces (the async cross-plan seam, EXACT shape from spec R9):
  - `#[async_trait::async_trait] pub trait IpidTransport: Send + Sync { fn local_did(&self) -> String; async fn backend_base_url(&self) -> Result<String, IpidError>; }` — the one seam: `local_did()` returns this node's `DID:IP`; `backend_base_url()` resolves the home backend to a reqwest-usable base URL over the overlay.
  - `pub enum IpidError { Unavailable(String) }`.
  - `pub fn assemble_base_url(host: &str, port: u16) -> String` — pure: builds the backend base URL the web UI uses for `/rows`, `/ws`, `/proxy`, `/stream` (IPv6 literals bracketed). Testable without IPID running; `RealIpidTransport::backend_base_url` calls it once the endpoint is resolved.
  - `pub struct RealIpidTransport { /* ipid-ipc daemon client handle */ }` implementing `IpidTransport`, wrapping the single `ipid-ipc` crate (gRPC daemon client). The concrete `backend_base_url` body is wired to the crate's real client surface at integration time (see verification step).
- Consumes: the single IPID client crate `ipid-ipc` from `../../ipid/ipc` (path dependency, `grpc` feature).

Steps:

- [ ] **(Integration-verification step — not a placeholder)** Confirm the real `ipid-ipc` client surface before wiring `RealIpidTransport`. Command:
  ```bash
  cargo doc -p ipid-ipc --no-deps --open
  ```
  Inspect the daemon-client / controller type (e.g. `DaemonController` or the crate's documented client), its constructor (for `RealIpidTransport::connect`) and its endpoint-resolution method (for `RealIpidTransport::backend_base_url`), then bind those two async methods to the actual signatures. Record the confirmed type/method names inline in `ipid_real.rs` so the integration is explicit, not guessed.

- [ ] Add the single IPID path dependency to `shell/src-tauri/Cargo.toml` (replaces any `ipid_node` entry — there is none):
  ```toml
  ipid-ipc = { path = "../../ipid/ipc", features = ["grpc"] }
  tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
  async-trait = "0.1"
  ```

- [ ] Write `shell/src-tauri/src/ipid.rs` test-first (the async trait + error + the pure URL builder; the URL builder and a fake async transport are asserted):
  ```rust
  #[derive(Debug, thiserror::Error)]
  pub enum IpidError {
      #[error("ipid unavailable: {0}")]
      Unavailable(String),
  }

  /// The single IPID seam (spec R3/R9), async so the real impl can await the
  /// `ipid-ipc` daemon client. D's RealIpidTransport (ipid_real.rs) is the one
  /// real impl; tests use fakes; Plan E hands a Box<dyn IpidTransport> to
  /// run_shell on Android.
  #[async_trait::async_trait]
  pub trait IpidTransport: Send + Sync {
      /// This node's DID:IP identity string, e.g. "did:ip:...".
      fn local_did(&self) -> String;
      /// Resolve the home backend to a reqwest-usable base URL over the overlay.
      async fn backend_base_url(&self) -> Result<String, IpidError>;
  }

  /// Build the base URL the web UI uses for /rows, /ws, /proxy and /stream.
  /// IPv6 literals are bracketed. Pure; RealIpidTransport calls this once it has
  /// resolved the endpoint host/port from the overlay.
  pub fn assemble_base_url(host: &str, port: u16) -> String {
      let host = if host.contains(':') && !host.starts_with('[') {
          format!("[{host}]")
      } else {
          host.to_string()
      };
      format!("http://{host}:{port}")
  }

  #[cfg(test)]
  mod tests {
      use super::*;

      #[test]
      fn ipv4_url() {
          assert_eq!(assemble_base_url("10.0.0.5", 9600), "http://10.0.0.5:9600");
      }

      #[test]
      fn ipv6_url_is_bracketed() {
          assert_eq!(assemble_base_url("fd00::1", 9600), "http://[fd00::1]:9600");
      }

      #[test]
      fn already_bracketed_ipv6_is_left_alone() {
          assert_eq!(assemble_base_url("[fd00::1]", 9600), "http://[fd00::1]:9600");
      }

      struct FakeTransport;

      #[async_trait::async_trait]
      impl IpidTransport for FakeTransport {
          fn local_did(&self) -> String {
              "did:ip:test-node".into()
          }
          async fn backend_base_url(&self) -> Result<String, IpidError> {
              Ok(assemble_base_url("10.0.0.5", 9600))
          }
      }

      #[tokio::test]
      async fn fake_transport_reports_did_and_url() {
          let t = FakeTransport;
          assert_eq!(t.local_did(), "did:ip:test-node");
          assert_eq!(t.backend_base_url().await.unwrap(), "http://10.0.0.5:9600");
      }
  }
  ```

- [ ] Write `shell/src-tauri/src/ipid_real.rs` — the ONE real impl wrapping `ipid-ipc`. The body is bound to the confirmed `ipid-ipc` client surface from the verification step. Until that surface is confirmed, both `connect()` and `backend_base_url()` return `Err(IpidError::Unavailable(...))` (NEVER `unimplemented!()`/panic), so the shell degrades gracefully and `run()` exits cleanly on `Err`:
  ```rust
  use crate::ipid::{assemble_base_url, IpidError, IpidTransport};

  /// The single real IPID transport, backed by the `ipid-ipc` gRPC daemon client.
  /// (No DirectController / ipid_node — one crate only, per spec R3/R9.)
  pub struct RealIpidTransport {
      // Holds the ipid-ipc daemon client + this node's local DID; the exact type
      // is taken from the `cargo doc -p ipid-ipc` verification step (e.g.
      // DaemonController). `assemble_base_url` is reused once host/port resolve.
      #[allow(dead_code)]
      backend_did: String,
  }

  impl RealIpidTransport {
      /// `daemon_endpoint` is the ipid-ipc daemon IPC address (e.g. the embedded
      /// sidecar socket on Android); `backend_did` is the home backend's DID:IP.
      pub async fn connect(daemon_endpoint: &str, backend_did: &str) -> Result<Self, IpidError> {
          // Wire to the real ipid-ipc daemon-client constructor confirmed above.
          // Until then, fail gracefully rather than panic so run() exits cleanly.
          let _ = (daemon_endpoint, backend_did);
          Err(IpidError::Unavailable(
              "ipid-ipc wiring pending integration".into(),
          ))
      }
  }

  #[async_trait::async_trait]
  impl IpidTransport for RealIpidTransport {
      fn local_did(&self) -> String {
          // Returned by the ipid-ipc client once connected.
          String::new()
      }

      async fn backend_base_url(&self) -> Result<String, IpidError> {
          // Wire to the real ipid-ipc endpoint-resolution call confirmed above,
          // then pass the resolved host/port through `assemble_base_url`.
          let _ = assemble_base_url; // reused once the endpoint resolves
          Err(IpidError::Unavailable(
              "ipid-ipc wiring pending integration".into(),
          ))
      }
  }
  ```

- [ ] Declare the modules in `shell/src-tauri/src/lib.rs`:
  ```rust
  pub mod ipid;
  pub mod ipid_real;
  ```

- [ ] Run the test. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml ipid::
  ```
  Expected: `test result: ok. 4 passed; 0 failed`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): single IpidTransport seam and RealIpidTransport (ipid-ipc)"
  ```

---

## Task 14: Wire everything into the Tauri builder (run entry point)

**Files:**
- Modify: `shell/src-tauri/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub fn run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>)` — **the shared builder hook (spec R2/R3).** It registers the bridge init script + the three commands, manages `AppState { bridge: Arc<dyn Bridge> }`, resolves the backend base URL via `transport`, and spawns the input readers. BOTH D's desktop `run()` and Plan E's Android entry point call `run_shell(...)` — this is E's real integration point.
  - `pub fn run()` — the desktop entry: builds the bridge via `select_bridge(handle)` and the transport via `RealIpidTransport`, then calls `run_shell(...)`. (Because `select_bridge` needs the `AppHandle`, the desktop bridge is constructed inside `setup`; see note.)
- Consumes: the canonical `Bridge` + `select_bridge` (Tasks 2/8a), `IpidTransport` + `RealIpidTransport` (Task 13), everything above.

Steps:

- [ ] Replace the body of `shell/src-tauri/src/lib.rs`'s `run()` (module declarations stay at the top). New file content:
  ```rust
  pub mod bridge;
  pub mod commands;
  pub mod input;
  pub mod ipid;
  pub mod ipid_real;

  use std::sync::Arc;

  use bridge::Bridge;
  use commands::AppState;
  use input::{forward::js_call, InputEvent, InputSink};
  use ipid::IpidTransport;

  /// InputSink that evaluates window.__HOMEPLAYER_INPUT__(evt) on the main webview.
  struct WebviewSink {
      app: tauri::AppHandle,
  }

  impl InputSink for WebviewSink {
      fn emit(&self, event: &InputEvent) {
          use tauri::Manager;
          if let Some(window) = self.app.get_webview_window("main") {
              let _ = window.eval(&js_call(event));
          }
      }
  }

  /// Shared builder hook (spec R2/R3). Desktop `run()` and Plan E's Android
  /// entry point both call this, handing in their own `Bridge` + `IpidTransport`.
  pub fn run_shell(bridge: Box<dyn Bridge>, transport: Box<dyn IpidTransport>) {
      let bridge: Arc<dyn Bridge> = Arc::from(bridge);
      tauri::Builder::default()
          .plugin(tauri_plugin_dialog::init())
          .invoke_handler(tauri::generate_handler![
              commands::bridge_capabilities,
              commands::bridge_launch,
              commands::bridge_pick_gpu_profile,
          ])
          .setup(move |app| {
              use tauri::Manager;

              let handle = app.handle().clone();
              app.manage(AppState { bridge: bridge.clone() });

              // Resolve the backend base URL over IPID (logged; the web UI
              // is pointed at it / served from it per integration). The seam is
              // async (spec R9); drive it from Tauri's runtime inside setup.
              match tauri::async_runtime::block_on(transport.backend_base_url()) {
                  Ok(base_url) => {
                      let _ = base_url; // base URL for /rows,/ws,/proxy,/stream
                  }
                  Err(e) => eprintln!("ipid resolve failed: {e}"),
              }

              // Inject the bridge global before the web UI runs.
              if let Some(window) = app.get_webview_window("main") {
                  let _ = window.eval(&bridge::inject::bridge_init_script());
              }

              // Start input device readers.
              let sink: Arc<dyn InputSink> = Arc::new(WebviewSink { app: handle.clone() });
              input::gamepad::spawn_gamepad_reader(sink.clone());
              input::cec::spawn_cec_reader(sink);

              Ok(())
          })
          .run(tauri::generate_context!())
          .expect("error while running home-player-shell");
  }

  /// Desktop entry point: wires the DesktopBridge + RealIpidTransport.
  pub fn run() {
      let bridge = bridge::select_bridge(); // DesktopBridge w/ deferred-handle picker

      // The home backend's DID:IP and the local ipid-ipc daemon endpoint.
      let backend_did =
          std::env::var("HOMEPLAYER_BACKEND_DID").unwrap_or_default();
      let daemon_endpoint = std::env::var("HOMEPLAYER_IPID_DAEMON")
          .unwrap_or_else(|_| "http://127.0.0.1:50051".to_string());

      // connect() is async (spec R9) and returns Err (never panics) until the
      // ipid-ipc surface is wired; exit cleanly rather than crash on Err.
      let transport: Box<dyn IpidTransport> = match tauri::async_runtime::block_on(
          ipid_real::RealIpidTransport::connect(&daemon_endpoint, &backend_did),
      ) {
          Ok(t) => Box::new(t),
          Err(e) => {
              eprintln!("ipid connect failed: {e}");
              return;
          }
      };
      run_shell(bridge, transport);
  }
  ```

  > **`select_bridge` and the `AppHandle`:** per R2, `select_bridge()` is parameterless. `DesktopBridge`'s `DialogGpuPicker` is built deferred (`new_deferred()`, a `OnceLock<AppHandle>`); its handle is set inside `run_shell`'s `setup` once the `AppHandle` exists. Because the bridge is already boxed as `dyn Bridge`, the picker reads the handle through its own `OnceLock` (the picker is the natural place to hold it); the simplest wiring is for `DialogGpuPicker` to register a process-global `OnceLock<AppHandle>` that `set_handle`/`pick` share, set once in `setup`. Plan E's Android `AndroidBridge` needs no handle and passes a fully-built bridge. The signature `run_shell(Box<dyn Bridge>, Box<dyn IpidTransport>)` is the stable cross-plan hook either way.

  > Note on init-script timing: injecting via `window.eval` in `setup` runs before the SPA boots in practice; if integration shows a race, switch to `WebviewWindowBuilder::on_navigation` / `initialization_script`. The contract (`bridge_init_script()` text) is unchanged either way.

- [ ] Build the full crate. Command:
  ```bash
  cargo build --manifest-path shell/src-tauri/Cargo.toml
  ```
  Expected: `Finished \`dev\` profile` with no errors (Tauri + zbus + evdev + ipid-ipc compile).

- [ ] Run the whole test suite. Command:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml
  ```
  Expected: all tests pass, e.g. `test result: ok.` for each module (bridge::action, bridge::dispatch, bridge::desktop, bridge::os_launcher, bridge::profiles, bridge::gpu_picker, bridge::inject, input::mapping, input::forward, input::gamepad, input::cec, commands, ipid).

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): wire bridge, commands, input readers into tauri builder"
  ```

---

## Task 15: systemd user service for TV kiosk autostart

**Files:**
- Create: `systemd/home-player-shell.service`
- Create: `shell/README.md`

**Interfaces:**
- Produces: a user-level systemd unit that launches the kiosk after login, mirroring the existing `systemd/home-player-backend.service` pattern, waiting for the backend and a graphical session.
- Consumes: the built `home-player-shell` binary.

Steps:

- [ ] Create `systemd/home-player-shell.service` (mirrors the backend unit; targets the graphical session, after the backend):
  ```ini
  [Unit]
  Description=Home Player TV Kiosk
  After=home-player-backend.service graphical-session.target
  Wants=home-player-backend.service
  PartOf=graphical-session.target

  [Service]
  Type=simple
  ExecStart=%h/.local/bin/home-player-shell
  Restart=on-failure
  RestartSec=5
  Environment=GDK_BACKEND=wayland,x11
  Environment=WEBKIT_DISABLE_COMPOSITING_MODE=1

  [Install]
  WantedBy=graphical-session.target
  ```

- [ ] Create `shell/README.md` documenting build, install, and enable:
  ```markdown
  # Home Player TV Shell (Tauri)

  Fullscreen kiosk hosting the Leptos web UI; implements the native Bridge.

  ## Build

  ```bash
  cargo build --release --manifest-path shell/src-tauri/Cargo.toml
  ```

  The frontend dist is `shell/dist` (placeholder) or the `web/` Trunk output
  (`web/dist`) at integration time — set `build.frontendDist` in
  `shell/src-tauri/tauri.conf.json` accordingly.

  ## Install the kiosk autostart (user service)

  ```bash
  install -Dm755 shell/src-tauri/target/release/home-player-shell ~/.local/bin/home-player-shell
  install -Dm644 systemd/home-player-shell.service ~/.config/systemd/user/home-player-shell.service
  systemctl --user daemon-reload
  systemctl --user enable --now home-player-shell.service
  ```

  ## Capabilities

  The TV host advertises the full set: `play_video`, `exec`, `dbus`, `moonlight`.

  ## CEC support

  Build with `--features cec` (requires libcec dev headers) to enable HDMI-CEC
  remote input:

  ```bash
  cargo build --release --features cec --manifest-path shell/src-tauri/Cargo.toml
  ```
  ```

- [ ] Sanity-check the unit file parses. Command:
  ```bash
  systemd-analyze verify systemd/home-player-shell.service || true
  ```
  Expected: no fatal parse errors (it may warn that the binary path does not yet exist in `~/.local/bin`; that is acceptable pre-install).

- [ ] Commit:
  ```bash
  git add systemd/ shell/README.md && git commit -m "feat(shell): systemd user service for tv kiosk autostart"
  ```

---

## Task 16: Integration point — switch frontend dist to the web/ build

**Files:**
- Modify: `shell/src-tauri/tauri.conf.json`

**Interfaces:**
- Consumes: Plan C's Trunk build output (`web/dist`).

> Do this task ONLY after Plan C lands and `web/dist` exists. It removes the placeholder dependency.

Steps:

- [ ] Point `build.frontendDist` at the web UI build by editing `shell/src-tauri/tauri.conf.json`:
  ```json
      "frontendDist": "../../web/dist",
      "beforeBuildCommand": "trunk build --release",
  ```
  (Place `beforeBuildCommand` as a sibling of `frontendDist` under `"build"`; set the working dir / Trunk config in `web/` per Plan C.)

- [ ] Verify the shell builds against the real web dist (requires Plan C built). Command:
  ```bash
  cargo build --manifest-path shell/src-tauri/Cargo.toml
  ```
  Expected: `Finished \`dev\` profile` with no errors; `tauri.conf.json` resolves `../../web/dist`.

- [ ] Commit:
  ```bash
  git add shell/ && git commit -m "feat(shell): host the web/ trunk build as the kiosk frontend"
  ```

---

## Final verification

- [ ] Run the complete shell test suite once more:
  ```bash
  cargo test --manifest-path shell/src-tauri/Cargo.toml
  ```
  Expected: every module's `test result: ok.` — no failures across the canonical `Bridge`/`DesktopBridge`, dispatch/mapping, action routing, profile persistence, input mapping (incl. `info`), command logic, and the `IpidTransport`/URL building.

- [ ] Confirm the bridge contract names appear verbatim (cross-plan guard):
  ```bash
  grep -R "__HOMEPLAYER_BRIDGE__\|__HOMEPLAYER_INPUT__" shell/src-tauri/src
  ```
  Expected: matches in `bridge/bridge.js` (BRIDGE), `input/forward.rs` (INPUT).

- [ ] Confirm the canonical Rust contract + seams are present (cross-plan guard for Plan E):
  ```bash
  grep -Rn "pub trait Bridge\|pub fn select_bridge\|pub fn run_shell\|pub trait IpidTransport" shell/src-tauri/src
  ```
  Expected: `Bridge`/`select_bridge` in `bridge/`, `run_shell` in `lib.rs`, `IpidTransport` in `ipid.rs`.
