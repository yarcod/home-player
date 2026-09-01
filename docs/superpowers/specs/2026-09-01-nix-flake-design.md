# Nix Flake Packaging — Design

**Status:** approved design, not yet planned
**Date:** 2026-09-01

Package home-player as an internal Nix flake: a reproducible dev shell, real
buildable artifacts for all three components, and NixOS + home-manager modules
so a TV box can be configured declaratively. Explicitly **not** aimed at the
nixpkgs registry — no upstreaming constraints, no `meta.maintainers`
ceremony, no obligation to match nixpkgs conventions where a simpler internal
choice reads better.

## 1. Goals

- `nix develop` produces a toolchain that builds every component with no
  machine-specific patching — retiring the untracked
  `shell/src-tauri/.cargo/config.toml` nix-store-path hack that
  `shell/README.md` currently documents.
- `nix build .#backend .#web .#shell` produces store artifacts that can be
  copied to the TV box, replacing manual `install -Dm755 … ~/.local/bin`.
- A NixOS module runs the backend as a hardened system service and optionally
  serves the web UI over HTTP (see §7 for how narrow that is today).
- A home-manager module lays down the kiosk shell's graphical-session user
  unit, which is where it belongs (it is a session service, not a daemon).

## 2. Non-goals

- The Android shell (Plan E). Different toolchain, different packaging story.
- The retired QML containment under `containment/`.
- The sibling repos (game-sync-service, gpu-manager). They package
  themselves.
- A binary cache, CI wiring, or anything published outside this machine and
  the TV box.
- Removing the existing manual-install path. The flake is purely additive;
  `systemd/*.service` and the README install steps stay as they are.

## 3. Verified current state

Established by direct inspection on 2026-09-01, not from prior notes.

- **Three independent Rust lock files**, all tracked:
  `web/Cargo.lock`, `shell/core/Cargo.lock`, `shell/src-tauri/Cargo.lock`.
  There is no single cargo workspace.
- **`backend/uv.lock` is deliberately untracked** — `.gitignore` says
  "generated; kept untracked per repo convention".
- **wasm-bindgen version gap.** `web/Cargo.lock` pins `wasm-bindgen 0.2.125`;
  nixpkgs currently ships `wasm-bindgen-cli 0.2.121`. Trunk hard-fails on that
  mismatch.
- **`nixpkgs` on this host resolves to DeterminateSystems' weekly flake**, so
  the flake must declare its own `nixpkgs` input rather than inherit the
  registry entry.
- **The backend hardcodes its config path.** `main.py:39` sets
  `DEFAULT_CONFIG_PATH = Path.home() / ".config" / "home-player" / "config.yaml"`
  and `cli()` (`main.py:747`) takes no arguments, so a system service has no
  way to point at a store-generated config except by controlling `$HOME`.
- **Secrets already resolve from two sources**: `${env:NAME}` from the process
  environment and `op://` 1Password references (`config.py:51`, `config.py:116`).
- **This box is not NixOS** (Ubuntu + Determinate Nix 3.17.0). The dev shell
  must therefore work as a plain `nix develop`, not as a NixOS system.
- **`web/dist` is a build input to the shell**, not just a dev artifact:
  `shell/src-tauri/tauri.conf.json` sets `frontendDist` to `../../web/dist`.

## 4. Decisions

Recorded with their rationale, since each closed off a real alternative.

- **Python deps come from `python313Packages`, not uv2nix.** The pyproject
  bounds are all loose (`>=`), so nixpkgs satisfies them, and `flake.lock`
  pinning nixpkgs is reproducibility enough for an internal flake. This avoids
  reversing the untracked-`uv.lock` convention and avoids two extra flake
  inputs. Accepted cost: nixpkgs' resolved versions may drift from what `uv`
  resolves in dev.
- **`rustPlatform`, not crane.** Crane would buy dependency-layer caching and
  easy cargo-test checks, at the cost of three more inputs and an API that
  churns. For a flake that must still build in a year with no attention, the
  nixpkgs-only path wins. Crane does not remove any of the wasm-bindgen
  pinning work, so it buys less here than it usually does.
- **The wasm-bindgen gap is closed in the flake, not in the lock.** A pinned
  `wasm-bindgen-cli` 0.2.125 derivation keeps `web/Cargo.lock` under the
  project's control rather than under nixpkgs'. Accepted cost: two hashes to
  bump whenever `wasm-bindgen` moves.
- **The backend gains an optional `--config` argument.** Rather than have the
  NixOS module lean on a `$HOME` that the code never promised to honour, the
  module passes the path explicitly. The argument is optional and defaults to
  `DEFAULT_CONFIG_PATH`, so every existing invocation is unaffected.
- **Both module flavours ship.** The backend is a daemon (NixOS system
  service); the shell is a session service (home-manager user unit). Splitting
  them matches how the two things actually run.

## 5. Layout

```
flake.nix                    # outputs only; all logic lives in nix/
flake.lock
nix/
  backend.nix
  web.nix
  shell.nix
  wasm-bindgen-cli.nix       # the 0.2.125 pin, isolated for easy bumping
  devshell.nix
  checks.nix                 # the flake checks, so flake.nix stays outputs-only
  modules/nixos.nix
  modules/home-manager.nix
```

A single flake input, `nixpkgs` (`github:NixOS/nixpkgs/nixos-unstable`).
Systems are `x86_64-linux` and `aarch64-linux`, iterated by a local
`forAllSystems` helper — no `flake-utils`.

Outputs:

| Output | Contents |
|---|---|
| `packages.<system>.backend` | `bin/home-player-backend` |
| `packages.<system>.web` | static `dist/` tree |
| `packages.<system>.shell` | `bin/home-player-shell` |
| `packages.<system>.default` | alias for `backend` |
| `devShells.<system>.default` | full three-toolchain shell |
| `nixosModules.default` | `services.home-player` |
| `homeModules.default` | `services.home-player-shell` |
| `overlays.default` | the three packages, for NixOS configs |
| `formatter.<system>` | `nixfmt-tree` |

## 6. Components

### 6.1 `packages.backend`

`python313Packages.buildPythonApplication`, `pyproject = true`, hatchling
build backend, `src` filtered to `backend/`.

- `dependencies`: `fastapi`, `uvicorn` plus its `standard` optional
  dependencies, `httpx`, `pydantic`, `pyyaml`, `websockets`.
- `nativeCheckInputs`: `pytest`, `pytest-asyncio`, `pytest-httpx`. The suite
  runs inside the build, so a broken backend cannot produce a store path.

### 6.2 Backend `--config` argument

`cli()` grows an `argparse` parser with one optional `--config PATH`,
defaulting to `DEFAULT_CONFIG_PATH`. `build_app()` already accepts a path
parameter, so this is a wiring change with no new behaviour. Covered by a test
asserting that the default is unchanged when the argument is omitted and that
an explicit path reaches `build_app`.

### 6.3 `packages.web`

`stdenv.mkDerivation` over `rustPlatform.importCargoLock { lockFile =
./web/Cargo.lock; }`, building with:

```
trunk build --release --offline --dist $out
```

`--offline` is what stops Trunk from downloading its own toolchain; the
pinned `wasm-bindgen-cli` and `binaryen` (for `wasm-opt`) are supplied on
`PATH` instead. The `wasm32-unknown-unknown` std comes from nixpkgs' `rustc`.
`web/.cargo/config.toml` sets a wasm *test* runner only and is inert here.

### 6.4 `nix/wasm-bindgen-cli.nix`

Pins `wasm-bindgen-cli` to 0.2.125 to match `web/Cargo.lock`, via nixpkgs'
top-level `buildWasmBindgenCli` (which takes exactly `{ cargoDeps, src,
version }`). Verified to build, and already present in `cache.nixos.org`. Kept
in its own file so a future bump is a version string plus two hashes.

### 6.5 `packages.shell`

`rustPlatform.buildRustPackage` with `cargoRoot = "shell/src-tauri"` and
`cargoLock.lockFile = ./shell/src-tauri/Cargo.lock`. Source is the repo root
filtered to `shell/`; `preBuild` materialises `web/dist` from
`packages.web` at exactly the path `frontendDist` expects.

- `nativeBuildInputs`: `pkg-config`, `wrapGAppsHook3`.
- `buildInputs`: `webkitgtk_4_1`, `gtk3`, `libsoup_3`, `openssl`,
  `glib-networking`.
- Tauri's `deb`/`appimage` bundle targets are irrelevant under Nix; we build
  the plain binary.
- A `withCec ? false` argument adds the `cec` cargo feature and `systemdLibs`
  (for `libudev`). It deliberately does *not* add nixpkgs' `libcec`, whose
  `libcec.pc` requires an unpackaged `p8-platform`; `libcec-sys` supplies its
  own libcec instead — by downloading it, which is why `withCec = true` does
  not build in the sandbox. There is no `packages.shell-cec`; the override
  through the overlay is the only route.
- The wrapper sets `WEBKIT_DISABLE_COMPOSITING_MODE=1` and
  `GDK_BACKEND=wayland,x11`, matching the current unit, so those no longer
  have to be spelled out by whoever installs it.

**Risk, acknowledged up front:** this is the least certain derivation.
Tauri + webkitgtk under `buildRustPackage` is the classic place for this kind
of packaging to stall. If it does, ship §6.1–6.4 and §7–8 and carry the shell
as a follow-up. The flake must not be held hostage to its riskiest component.

### 6.6 `devShells.default`

python313 and `uv`; `rustc`/`cargo`/`clippy`/`rustfmt` with the wasm32 target;
`trunk`; the pinned `wasm-bindgen-cli`; `binaryen`; `geckodriver` with
`GECKODRIVER` already exported; `just`; `curl` and `xdg-utils` for the
`justfile`'s `run` recipe; and the §6.5 build inputs — plus `systemdLibs` for
`libudev` — passed as `buildInputs` so pkg-config's own setup hook assembles
the search path and `cargo build` on `shell/` needs no local
`.cargo/config.toml`.

Two documented pains die here: the machine-specific linker config in
`shell/README.md`, and the `nix build --out-link geckodriver` workaround for
the wasm test suite.

## 7. `nixosModules.default` — `services.home-player`

| Option | Purpose |
|---|---|
| `enable` | — |
| `package` | defaults to this flake's `backend` via the overlay |
| `user`, `group` | default `home-player` |
| `stateDir` | default `/var/lib/home-player` |
| `settings` | freeform attrset rendered to `config.yaml` by `pkgs.formats.yaml` |
| `environmentFile` | systemd `EnvironmentFile`; feeds the existing `${env:NAME}` resolver without putting secrets in the store |
| `openFirewall` | opens `settings.backend.port` |
| `web.enable`, `web.package`, `web.virtualHost` | serves the `dist` store path via nginx, **on the box itself only** (see below) |
| `wakeOnLan.enable` | oneshot unit wrapping `scripts/arm-wol.sh` with `ethtool` on `PATH`, replacing the manual `install`/`cp` steps in `systemd/home-player-wol.service` |

The service invokes `home-player-backend --config <store path>` (§6.2) and
runs as the configured `user`/`group` — not `DynamicUser`, which would conflict
with those options and with a stable `stateDir` the operator can inspect.
Hardening: `StateDirectory=home-player`, `ProtectSystem=strict`,
`ProtectHome=true`, `NoNewPrivileges=true`, `PrivateTmp=true`.

**Scope of `web.enable`, stated honestly.** It does not serve a usable UI to
other devices, and nothing in this flake can make it do so. `web/index.html`
compiles `window.__HOMEPLAYER_BACKEND__ = "http://127.0.0.1:9600"` into the
`dist` bundle, so a phone loading it would call its own loopback; and
`backend/home_player/main.py` allows only loopback and `tauri://` CORS
origins, so a LAN origin is rejected even if the bundle pointed at the box.
`openFirewall` covers the backend port only — nothing here opens port 80.
The option is therefore useful from the box itself (or over an SSH tunnel),
and becomes a LAN option only once the frontend gains a configurable backend
origin and the backend's CORS policy is widened. Both are out of scope for
this packaging work.

**Secrets guidance to carry in the option docs:** `op://` references cannot
resolve inside a hardened unit with no 1Password session. On the box, use
`${env:NAME}` plus `environmentFile`; keep `op://` for interactive dev.

## 8. `homeModules.default` — `services.home-player-shell`

Emits the user unit that `systemd/home-player-shell.service` describes today:
`WantedBy=graphical-session.target`, `PartOf=graphical-session.target`,
`After`/`Wants` on the backend. Options: `enable`, `package`,
`extraEnvironment`, and an optional `backend.enable` that adds a user-level
backend unit for non-NixOS hosts such as this development box.

Because §6.5 bakes `GDK_BACKEND` and `WEBKIT_DISABLE_COMPOSITING_MODE` into
the wrapper, the generated unit is shorter than the hand-written one.

## 9. Verification

- `nix flake check`
- `nix build .#backend .#web .#shell` — each must produce a store path
- `nix develop -c just test-backend`
- `nix develop -c bash -c 'cd web && cargo test --target wasm32-unknown-unknown'`
- A throwaway `nixosSystem` evaluation importing `nixosModules.default`, and a
  home-manager evaluation importing `homeModules.default`, to prove both
  modules evaluate without a real host
- `backend/tests` gains the `--config` coverage described in §6.2

## 10. Open questions

None. The one judgement call originally deferred to implementation — how to
produce a 0.2.125 `wasm-bindgen-cli` (§6.4) — was resolved before planning:
`buildWasmBindgenCli` accepts the pin directly, both hashes are known, and the
result builds. See the plan's "Verified facts" section for the values.

Two things were found while resolving it, neither blocking:

- `web/index.html` declares `<link data-trunk rel="scss" …>`, so the web build
  needs `dart-sass` on `PATH`. Folded into §6.3.
- `web/index.html` loads `hls.js` from a CDN at runtime, so a fully offline TV
  box cannot play HLS. That is a frontend concern, not a packaging one, and is
  listed as out of scope.
