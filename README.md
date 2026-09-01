# Home Player

A TV homescreen: a Python FastAPI backend aggregating Jellyfin, Sonarr,
Radarr, desktop apps, Waydroid, and GameSync behind one API, a Leptos/WASM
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
with what `nix build .#backend` tests; and `just test-web` drives a real
browser through geckodriver, so it needs one installed on the host.

### Building

```bash
nix build .#backend   # bin/home-player-backend
nix build .#web       # static dist tree; the output *is* the document root
nix build .#shell     # bin/home-player-shell (Tauri kiosk)
```

There is deliberately no `packages.shell-cec`. An HDMI-CEC build is reached
through the overlay instead — `pkgs.home-player-shell.override { withCec =
true; }` — and does not currently build offline; see `shell/README.md`.

### Deploying

`nixosModules.default` provides `services.home-player` (backend as a system
service, optional nginx for the web UI, optional Wake-on-LAN re-arming).
`homeModules.default` provides `services.home-player-shell` for the kiosk,
which is a graphical-session service rather than a daemon.

Put secrets in `services.home-player.environmentFile` and reference them from
`settings` as `${env:NAME}`. `op://` references need a 1Password session and
will not resolve inside the hardened system unit.

The manual install path (`systemd/*.service`, `install -Dm755 …`) still works
and is unchanged.
