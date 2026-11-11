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

Laid out for a G60S-style air mouse (2.4 GHz dongle, seen as a USB keyboard +
mouse). While the kiosk is in front, most keys reach the web UI directly; the
shell reads Home, ≡, Power and volume straight from evdev, so they work over
games and the desktop too.

| Button | Sends | Does |
| --- | --- | --- |
| D-pad, OK | arrow keys, Enter | move, select |
| ↩/⌂ (shared Back/Home) | a right click, or AC Back/Home | straight to the homescreen (over a game it stays a right click; over an Android app it leaves the app) |
| DEL | Backspace / Delete | back one layer |
| ≡ | Menu key | on a card: a menu (Play, More info); over a game or the desktop: the in-game menu |
| Power | Power key | a tap: the TV off and the box to sleep; held half a second: the power menu (big Sleep, small Restart and Shut down); a tap while the TV says over CEC it is in standby: the TV on |
| Vol −/+, mute | volume keys | the receiver's volume, through Home Assistant |
| Media keys | media keys | play/pause in the player; the rest are untouched |
| Voice | — | not yet used |
| Mouse toggle, light | — | handled by the remote itself |

While the TV is off, the box holds on to the remote (`EVIOCGRAB`): a key brings
the TV on and does nothing else until there is a picture. If the TV cannot be
reached the remote is given back, so it never dies along with the link.

The in-game menu and the power menu live in a second, transparent window
("Home Player overlay") that comes up over whatever is in front. Sleep and Shut
down ask Home Assistant to turn the TV off first; when the box wakes, the shell
asks it to turn the TV back on.

Setup on the box:

- **`/dev/input` access** for the kiosk user (the `input` group), as the gamepad
  reader already needs.
- **KDE must let go of the keys and the screen**: `scripts/kde-remote-setup.sh`
  makes the power button do nothing in PowerDevil, unbinds Plasma's volume keys,
  adds KWin rules keeping the overlay above fullscreen games and opening Android
  and Moonlight fullscreen in front, and turns off the screen lock, dimming and
  automatic suspend. With home-manager, set
  `services.home-player-shell.configureKde = true` instead. Log out and in once.
- **Wake from the remote**: allow USB wake in the firmware, and enable wakeup for
  the dongle — `services.home-player.remote.wakeUsbIds = [ "<vendor>:<product>" ]`
  on NixOS (ids from `lsusb`), or by hand:
  `echo enabled | sudo tee /sys/bus/usb/devices/<port>/power/wakeup`.
  The key that wakes the box is never delivered, so a resume hook has to say
  that the remote did it, by touching `/run/home-player/remote-woke`; the TV then
  comes on by itself. Without the hook the first key after a wake does that.
- **Home Assistant** in the backend config, with `tv` and `receiver` set; see
  `docs/tv-box-power.md`.

Gamepad Guide is Home too.

Gamepads are picked up whenever they connect (the shell looks at
`/dev/input` every two seconds), so a Bluetooth pad that pairs after start, or
wakes from sleep, works without a restart. Which face button confirms follows
the letters on the pad, set by `HOMEPLAYER_GAMEPAD_LAYOUT`:

- `nintendo` (the default): A, on the right, confirms; B, at the bottom, goes
  back. For the 8BitDo SN30 Pro+ in X-input mode, which reports by position.
- `xbox`: A, at the bottom, confirms; B, on the right, goes back.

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
