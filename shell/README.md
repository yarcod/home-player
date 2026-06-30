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
