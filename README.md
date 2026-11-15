# Home Player

A TV homescreen: a Python FastAPI backend aggregating Jellyfin, Sonarr,
Radarr, Waydroid, and GameSync behind one API, a Leptos/WASM
web UI, and a Tauri kiosk shell that renders it fullscreen on the TV box.

## Nix

This repo is an internal flake — it is not published to nixpkgs.

### Development

```bash
nix develop              # python + uv, rust + wasm32, trunk, tauri libs, geckodriver
nix develop -c just run  # backend on :9600 and the web UI on :8085
```

The shell exports `GECKODRIVER` and puts the Tauri build's system libraries
(webkitgtk, gtk3, libsoup, openssl, libudev) on the pkg-config search path, so
no local `.cargo/config.toml` is required. `shell/README.md` covers what is
still missing for HDMI-CEC builds.

Two things in the `justfile` are not hermetic, by design:
`just test-backend` runs `uv run pytest`, which resolves the backend's
dependencies from PyPI rather than from the nixpkgs pin, so it can disagree
with what `nix flake check` tests; and `just test-web` drives a real
browser through geckodriver, so it needs one installed on the host.

### Building

```bash
nix build .#backend   # bin/home-player-backend
nix build .#web       # static dist tree; the output *is* the document root
nix build .#shell     # bin/home-player-shell (Tauri kiosk)
nix build .#moonlight # bin/moonlight, configured for the kiosk
```

The packages do not run tests, so a deploy never waits on them. `nix flake
check` runs pytest (`checks.<system>.backend-tests`) and the shell's
`cargo test` (`checks.<system>.shell-tests`) along with the module checks.
Web and shell compile their Rust dependencies in a separate derivation
(crane's `buildDepsOnly`) that only Cargo.lock and Cargo.toml invalidate, so
a source edit recompiles just the app crate.

There is deliberately no `packages.shell-cec`. An HDMI-CEC build is reached
through the overlay instead — `pkgs.home-player-shell.override { withCec =
true; }` — and does not currently build offline; see `shell/README.md`.

### Deploying

`nixosModules.default` provides `services.home-player` (backend as a system
service, optional nginx for the web UI, optional Wake-on-LAN re-arming).
`homeModules.default` provides `services.home-player-shell` for the kiosk,
which is a graphical-session service rather than a daemon.

The shell streams games with Moonlight (upstream `moonlight-qt`), which is
built into its wrapper's `PATH` and also put on the session `PATH` for pairing
by hand. A thin `moonlight` wrapper adds the TV's preferences to every
`moonlight stream`: 1080p60 HEVC at 34 Mbps to match the gaming VM, fullscreen,
frame pacing, keep-awake, system keys captured while fullscreen, and no muting
when the overlay menu takes focus. Change those or set the rest — HDR, surround —
through
`services.home-player-shell.moonlight.settings`, using Moonlight's own option
names:

```nix
services.home-player-shell.moonlight.settings = {
  resolution = "3840x2160";
  fps = 60;
  video-codec = "HEVC";
  hdr = true;
  audio-config = "5.1-surround";
};
```

They go on the command line rather than into `Moonlight.conf`, because that
file also holds the pairing state and has to stay writable by Moonlight. A
different Moonlight build goes in `services.home-player-shell.moonlight.package`;
it has to keep upstream's `stream` and `pair --pin` CLI. Hardware decoding
needs VA-API on the host (`hardware.graphics.enable` on NixOS, plus the
driver for the GPU).

Put secrets in `services.home-player.environmentFile` and reference them from
`settings` as `${env:NAME}`. `op://` references need a 1Password session and
will not resolve inside the hardened system unit.

The manual install path (`systemd/*.service`, `install -Dm755 …`) still works
and is unchanged.
