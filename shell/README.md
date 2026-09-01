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

On a normal Linux distro the system toolchain resolves `libudev` and `libcec`
automatically via pkg-config.  Set `PKG_CONFIG_PATH` if headers are installed
in a non-default prefix:

```bash
PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig:/usr/share/pkgconfig \
  cargo build --release --features cec --manifest-path shell/src-tauri/Cargo.toml
```

On a machine with this repo's flake, `nix develop` sets `PKG_CONFIG_PATH` and
`LD_LIBRARY_PATH` for webkitgtk, gtk3, libsoup and openssl, so `cargo build`
resolves them with no local configuration:

```bash
nix develop -c cargo build --release --manifest-path shell/src-tauri/Cargo.toml
```

Outside `nix develop`, a local `shell/src-tauri/.cargo/config.toml` pointing the
linker at store paths is still an option, but it is **intentionally untracked**
(`.gitignore`d): the committed repo must NOT carry machine-specific nix store
paths, which would break builds on the real TV box and on Android.
