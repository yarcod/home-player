# Plan D (TV Tauri shell) — Manual Gates

Plan D's **pure logic** is implemented and natively unit-tested in the `shell/core/`
crate (no Tauri/WebKitGTK dependency, runs `cargo test` anywhere). The remaining tasks
require a GUI toolchain and/or hardware that are **not present in the dev sandbox**, so
they are documented here as manual gates to complete on the TV box.

## Why these are gated
The dev sandbox is missing every GUI/hardware build dependency: `webkit2gtk-4.1`, `gtk+-3.0`,
`glib-2.0`, `libsoup-3.0` (so the `tauri`/`wry` crates won't compile), `libcec`, the `tauri`
CLI, and the Android NDK. Any code in a `tauri`-dependent crate therefore cannot be built or
tested here.

## What `shell/core/` already delivers (done + tested)
A `tauri`-free library crate, ~49 native tests green:
- **`bridge/`** — canonical `Bridge` trait + `Action {r#type,value}` + `BridgeError` (spec R2; Plan E impls this directly), the `OsLauncher` seam, `CAPABILITIES` vocab.
- **`bridge/dispatch.rs`** — `launch()` routing: exec/dbus/moonlight via `OsLauncher`; play_video/details → `Unsupported`.
- **`bridge/profiles.rs`** — file-backed per-game GPU `ProfileStore` (`Q-8C`/`Q-12C`/`Q-24C`), XDG path, atomic write (power-loss safe), missing/corrupt → empty.
- **`input/mapping.rs`** — gamepad(evdev)/CEC/key raw codes → `{dir,source}` (dir vocab exact-matches the web UI's `window.__HOMEPLAYER_INPUT__`, incl. `info`).
- **`ipid.rs` / `ipid_real.rs`** — the single async `IpidTransport` seam (spec R9) + `RealIpidTransport` graceful Err-stub (no panic) pending the `ipid-ipc` wiring.

## Prerequisites to finish on the TV box
```bash
# Debian/Ubuntu names (adjust for your distro):
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libglib2.0-dev libsoup-3.0-dev \
                 libcec-dev pkg-config
cargo install tauri-cli            # the `tauri` CLI
rustup target add ...              # (already have wasm32 for the web/ build)
```

## Gated tasks (author against `shell/src-tauri/`, depend on `shell/core/`)
The Tauri binary crate `shell/src-tauri/` depends on `home-player-shell-core` (path dep) +
`tauri`, and wires the tested core to the runtime. Each task's brief is in
`docs/superpowers/plans/2026-06-24-d-tv-tauri-shell-bridge.md`.

| Task | What it does | Needs |
|---|---|---|
| **T1** | Scaffold the Tauri 2 crate; fullscreen kiosk window | tauri CLI + WebKitGTK |
| **T4** | Real `OsLauncher` impl (process spawn, D-Bus via zbus, Moonlight command) | runtime; D-Bus session |
| **T7** | Input-forwarding sink → JS-eval forwarder (`window.__HOMEPLAYER_INPUT__`) | Tauri webview |
| **T8** | Tauri command handlers (`bridge_capabilities`/`bridge_launch`/`bridge_pick_gpu_profile`) | tauri |
| **T8a** | `DesktopBridge` (impl the core `Bridge`) + `select_bridge()` | tauri + core |
| **T9** | Native GPU-picker dialog + real `GpuPicker` impl | tauri-plugin-dialog |
| **T10** | Bridge JS injection (preload script defining `window.__HOMEPLAYER_BRIDGE__`) | tauri webview |
| **T11** | Gamepad reader (evdev) feeding the input sink | gamepad hardware |
| **T12** | CEC reader (libcec) feeding the input sink | libcec + CEC-capable HDMI |
| **T14** | Wire everything into the Tauri builder (run entry point) | tauri |
| **T15** | systemd user service for kiosk autostart | the TV box |
| **T16** | Point Tauri `frontendDist` at the `web/` Trunk build output | web/ dist (done) |

The `cargo doc -p ipid-ipc` verification (Task 13's real wiring) is also a gate — confirm the
`ipid-ipc` daemon-client API, then replace the `RealIpidTransport` Err-stub (3 `TODO(ipid-ipc
integration gate)` markers in `shell/core/src/ipid_real.rs`).

## ⚠️ Cross-plan contract decision required: the moonlight action value
There is a **format mismatch** that must be reconciled before games can launch:
- **Backend (Plan B, already on `master`)** — `backend/home_player/providers/gamesync.py` emits the
  moonlight action `value` as a command-like string: `moonlight stream {vm_host} "{sunshine_app}"`.
- **Shell dispatch (Plan D, `shell/core/src/bridge/dispatch.rs`)** — parses the value as
  tab-separated: `{vm_host}\t{sunshine_app}`.

These will not interoperate; the web UI passes the value through opaquely, so the contract is
purely B↔D. Pick one canonical format (the choice depends on how Moonlight/Sunshine is actually
invoked on the gaming VM):
- **A** — D's parser adapts to B's `moonlight stream … "…"` command string (no change to merged B).
- **B** — B's gamesync emits `{vm_host}\t{sunshine_app}` (cleaner; unambiguous; touches `master`).
- **C** — a normalization step translates B→D format in the action pipeline.

Until resolved, T4's real Moonlight launch (a gate anyway) cannot be validated end to end.
