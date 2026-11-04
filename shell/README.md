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

## Remote buttons

An air mouse remote (2.4 GHz dongle, seen as a USB keyboard + mouse) needs no
setup: while the kiosk has focus its keys reach the web UI directly.

| Button | Sends | Does |
| --- | --- | --- |
| D-pad | arrow keys | move focus |
| OK | Enter (or left click) | select |
| Back | AC Back, or a right click | back one layer |
| Home | AC Home | straight to the homescreen |
| Menu (≡) | Menu key | details for the focused item |
| Play/pause | media key | play/pause in the player |
| Volume, power | — | left to the OS |

Home is also read straight from evdev, so it brings the kiosk back after
**Desktop** has minimised it. That needs read access to `/dev/input/event*`
(the `input` group), as the gamepad reader already does. Gamepad Guide and CEC
Root Menu are Home too.

## CEC support

Build with `--features cec` (requires libcec dev headers) to enable HDMI-CEC
remote input:

```bash
cargo build --release --features cec --manifest-path shell/src-tauri/Cargo.toml
```

On a normal Linux distro the system toolchain resolves `libudev` and `libcec`
automatically via pkg-config.  Set `PKG_CONFIG_PATH` if headers are installed
in a non-default prefix:

```bash
PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig:/usr/share/pkgconfig \
  cargo build --release --features cec --manifest-path shell/src-tauri/Cargo.toml
```

On a machine with this repo's flake, `nix develop` puts webkitgtk, gtk3,
libsoup, openssl and libudev on the pkg-config search path and their shared
objects on `LD_LIBRARY_PATH`, so `cargo build` resolves them with no local
configuration — including the CEC build, whose `libudev` is exactly what the
old `.cargo/config.toml` hack existed to point at:

```bash
nix develop -c cargo build --release --features cec \
  --manifest-path shell/src-tauri/Cargo.toml
```

Two caveats, both about libcec rather than libudev:

- `pkg-config --libs libcec` does *not* resolve in the dev shell, and adding
  nixpkgs' `libcec` would not change that: its `libcec.pc` declares
  `Requires: p8-platform`, and nixpkgs has no `p8-platform` package. It does
  not matter, because `libcec-sys` falls back to its own libcec.
- That fallback **downloads** a prebuilt static libcec from GitHub during the
  build. So `--features cec` works under `nix develop` (network available) but
  `pkgs.home-player-shell.override { withCec = true; }` — the only route to a
  CEC build of the packaged shell, since there is no `packages.shell-cec` —
  fails in the pure Nix sandbox, which has no network.

Outside `nix develop`, a local `shell/src-tauri/.cargo/config.toml` pointing the
linker at store paths is still an option, but it is **intentionally untracked**
(`.gitignore`d): the committed repo must NOT carry machine-specific nix store
paths, which would break builds on the real TV box and on Android.
