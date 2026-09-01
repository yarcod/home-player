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

The shell exports `GECKODRIVER` and the `PKG_CONFIG_PATH` the Tauri build
needs, so no local `.cargo/config.toml` is required.

### Building

```bash
nix build .#backend   # bin/home-player-backend
nix build .#web       # static dist tree; the output *is* the document root
nix build .#shell     # bin/home-player-shell (Tauri kiosk)
```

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
