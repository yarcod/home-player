# Plan D (TV Tauri shell) — Status & Remaining Gates

**Plan D is implemented and the kiosk is verified running.** The Tauri 2 shell
(`shell/src-tauri/`) hosts the Leptos web UI in a native WebKitGTK window, with the
full native bridge active. What remains are **hardware/integration gates** that need the
actual TV box (CEC adapter, gamepad, gaming VM) or the `ipid-ipc` wiring.

## ✅ Done & verified (2026-06-30)
All Plan D tasks (T1, T4, T7, T8, T8a, T9, T10, T11, T12, T14, T15; T16 satisfied by T1)
are implemented in `shell/src-tauri/` on top of the tested `shell/core/` crate.
- **Builds + links** against system `webkit2gtk-4.1` (2.52.3) and (feature-gated) `libcec`.
- **Runs**: launching `home-player-shell` opens a native kiosk window rendering the real
  Home Player homescreen with live Jellyfin data + artwork.
- **Native bridge active**: the kiosk's web UI sends
  `X-Client-Capabilities: play_video,exec,dbus,moonlight,details` (full host set, not the
  browser stub) — confirming `window.__HOMEPLAYER_BRIDGE__` install + capability detection.
- **Unit tests**: 50 in `shell/core`, 38 in `shell/src-tauri`, all green.

### Fullscreen — resolved 2026-09-02
The kiosk now goes genuinely fullscreen (measured 1920×1200 on this Wayland
session, previously stuck at ~890×690). Root cause was `.resizable(false)` on
the window builder: a non-resizable GTK window refuses the compositor's
fullscreen configure on Wayland, so the surface kept its default size while
KWin still reported `fullScreen=true` — which is why it looked like the
fullscreen request was being ignored rather than accepted-then-dropped.
Removing `.resizable(false)` fixes it, and costs nothing: a decorationless
fullscreen kiosk offers no way to resize anyway.

Note this was never a regression from moving window creation into `setup()`
(commit ee7e656) — the shell was first run 13 minutes after that commit, so
the config-declared path was simply never observed at runtime.

## Build & run on this machine (nix toolchain + system/apt libs)
The nix-managed toolchain needs to be pointed at the apt-installed GUI libs:
```bash
# Build (nix pkg-config must find the apt .pc files):
PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig:/usr/share/pkgconfig:/usr/lib/pkgconfig \
  cargo build [--features cec]          # from shell/src-tauri/
# Run (nix ld-linux must find the system .so):
LD_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu:/usr/lib ./target/debug/home-player-shell
```
Prereqs (already installed here): `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libglib2.0-dev libcec-dev pkg-config build-essential`, and
`cargo install tauri-cli --version "^2.0"` (build WITHOUT `--locked` to avoid an old-rustix
vs nix-nightly incompatibility).

## Remaining gates (need the real TV box / external wiring)
| Gate | What's left | Needs |
|---|---|---|
| **CEC live** | TV-remote input actually drives nav (reader is built, feature-gated) | CEC-capable HDMI + `--features cec` build |
| **Gamepad live** | Controller nav end-to-end; also **no hot-plug** (device discovery runs once at startup) | a gamepad on the TV |
| **GPU picker dialog** | The native dialog appears + selection persists | a real launch flow + display |
| **App/game/D-Bus launch** | `SystemLauncher` actually spawns apps / Moonlight / D-Bus calls | desktop apps + the gaming VM (Sunshine) |
| **ipid-ipc (Task 13)** | Replace the `RealIpidTransport` Err-stub with real daemon wiring (3 `TODO(ipid-ipc integration gate)` in `shell/core/src/ipid_real.rs`); `cargo doc -p ipid-ipc` to confirm the API. Until then the kiosk uses the `OfflineTransport` fallback (default backend `127.0.0.1:9600`) — which is correct for local/LAN. | the `ipid-ipc` crate API |
| **GPU claim launch** | Play on an installed game shows the overlay, claims via gpu-manager, auto-starts Moonlight at ready | gpu-manager daemon live on the Proxmox host (Plan 1 Task 12), `gpu_manager:` key in config.yaml |
| **Preempt confirmation** | Launch while another VM has an active session → "Suspend it / Cancel" dialog; confirm suspends and proceeds | two gaming VMs + an active Sunshine session |
| **Degraded launch** | Stop the daemon → Play still launches Moonlight directly (no overlay stall); a daemon 400 (bad vm_map) shows a failed overlay instead | daemon stopped or `gpu_manager:` removed / misconfigured vm_map |
| **Profile override end-to-end** | Set Q-12C in details view → daemon reconfigures to 2×Q-12C on next launch | real reconfigure on hardware |

## Portability note
`shell/src-tauri/.cargo/config.toml` (added in T14) carries a nix libudev linker path for
this machine. **Verify it doesn't break the build on the actual TV box** (it may be
machine-specific) — see the final review.

## Moonlight action format (resolved)
The moonlight action `value` is tab-separated `{vm_host}\t{sunshine_app}`
(`backend/.../gamesync.py` emits it; `shell/core/.../dispatch.rs` parses on `\t`). The web
UI passes it through opaquely; the real Moonlight launch in `SystemLauncher` (T4) consumes
the parsed `(vm_host, sunshine_app)`.
