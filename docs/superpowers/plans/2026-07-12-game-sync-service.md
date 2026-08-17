# game-sync-service Implementation Plan (Phase F)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the `game-sync-service` FastAPI daemon (new repo `~/Repos/game-sync-service`) that discovers installed games from Lutris/RetroArch, regenerates Sunshine's `apps.json`, enriches games with IGDB text facts + SteamGridDB art in a non-blocking background pipeline, and serves the `/games` wire contract that home-player's `GameSyncProvider` already consumes; extend the terranse gaming role with the `[metadata]` config keys.

**Architecture:** A single Python 3.12 package. `Library` builds an in-memory snapshot of games by reading a *copy* of Lutris `pga.db` (stdlib sqlite3) plus a RetroArch ROM directory scan; a `watchdog` observer on the pga.db directory triggers debounced rescans. Each rescan atomically regenerates Sunshine `apps.json` (a sidecar file tracks which entries we manage; Sunshine 2026 builds do NOT watch the file, so an optional configured `reload_cmd` runs on real change). Enrichment is a background asyncio task decoupled from `/games`: it matches games to IGDB (Twitch client-credentials token, 4 req/s throttle, batched appid lookups + multiquery name searches) and SteamGridDB (bearer key), downloads hero/logo/grid art to disk once, and persists everything in a SQLite metadata store; `/games` only ever merges snapshot + cached metadata and never awaits the network.

**Tech Stack:** Python 3.12, uv, FastAPI + uvicorn, httpx, watchdog, stdlib sqlite3/configparser/tomllib; tests: pytest (asyncio_mode=auto), pytest-asyncio, respx.

## Global Constraints

- **Wire contract is frozen** (terranse sketch §2 + home-player fixture): `GET /games` → `{vm_hostname, games: [{id, name, source: steam|epic|gog|retroarch|lutris, platform, cover_url (relative "/covers/…"), state: installed|installing|not_installed|queued|update_available, sunshine_app_name, gpu_profile_recommended, emulator, family_shared}]}`. New fields are **additive only**; home-player's `GAMES_RESPONSE` fixture must remain a valid subset of real responses (Task 12 contract test).
- New additive fields: `description`, `genres: []`, `release_year`, `rating`, `backdrop_url`, `logo_url` — all nullable (`genres` defaults `[]`) while enrichment is pending.
- `/games` NEVER blocks on IGDB/SGDB. Un-enriched games are valid entries.
- Package name `game-sync-service`, console script `game-sync-service` accepting `--config /etc/game-sync/game-sync.conf` (terranse systemd unit runs `/usr/local/bin/game-sync-service --config /etc/game-sync/game-sync.conf`).
- Config is INI; sections `[general] port/hostname`, `[lutris] db_path/lutris_cmd`, `[sunshine] apps_path`, `[storage] cover_cache_dir/game_profiles_path`, `[stores] *_enabled/retroarch_rom_path`, new `[metadata] igdb_client_id/igdb_client_secret/steamgriddb_api_key`. Extend, don't redesign. Missing `[metadata]` keys → enrichment silently disabled.
- Never hotlink art: download to `cover_cache_dir` once, serve statically as `/covers/{id}.jpg`, `/backdrops/{id}.jpg`, `/logos/{id}.png` (relative URLs in payload).
- Open Lutris `pga.db` read-only via a temp copy (Lutris may hold it). Select columns defensively — schema varies across Lutris versions.
- `gpu_profile_recommended` reads `/etc/gpu-manager/game-profiles.json` **if present, else null**. Profile keys look like `steam:1245620` and `emulator:retroarch`; `defaults.unknown_game` is the fallback for known file + unknown game.
- Explicitly deferred (do NOT build, do NOT preclude): install/uninstall API, install-progress endpoint, family-sharing detection, owned-but-uninstalled store-API scanning. `family_shared` is always `false` for now; `state` for pga.db rows is only `installed`/`not_installed`.
- Secrets stay out of git: real keys only in `/etc/game-sync/game-sync.conf` or a scratch conf under the scratchpad, never committed.
- IGDB rate limit 4 req/s (min 0.25 s spacing). Twitch token ~60-day expiry — cache in the metadata store.
- Prefer SteamGridDB for all art, IGDB only for text facts. Cover preference: Lutris's own coverart cache (if configured/present) → SGDB 600×900 grid.
- Strict TDD: every task = failing test → minimal code → pass → commit. Run tests from the repo root with `uv run pytest`.
- New repo: `git init -b main` in `~/Repos/game-sync-service`; commits go straight to `main` (fresh repo). Terranse changes go on a branch `feat/game-sync-metadata` in `~/Repos/terranse`. Never run the terranse playbook against prod without asking Daniele.

**Verified findings baked into this plan (don't re-derive):**
- Lutris master schema: `games(id, name, sortname, slug, installer_slug, parent_slug, platform, runner, executable, directory, updated, lastplayed, installed, installed_at, year, configpath, has_custom_banner, has_custom_icon, has_custom_coverart_big, playtime, service, service_id, discord_id)`. Older versions may lack `sortname`. Lutris `service` values map: `steam→steam`, `egs→epic`, `gog→gog`, anything else/NULL→`lutris`.
- Sunshine `v2026.516.143833` (pinned in terranse) loads `apps.json` at startup and re-parses only when its own Web UI/API writes it; there is no reload endpoint (only `POST /api/restart`) and no file watcher. Hence the configurable `[sunshine] reload_cmd` executed only when file content actually changed (default empty = no-op).
- terranse gaming role already creates `/etc/game-sync`, `/var/lib/game-sync`, `/var/lib/game-sync/covers`, installs pip package `{{ game_sync_package_url | default(game_sync_package) }}`, and templates `game-sync.conf.j2` with `game_sync_port: 9766`.
- 1Password pattern in the role: either `lookup('community.general.onepassword', <item>, field=...)` (used for `sunshine_admin_password`) or shell `op read 'op://Private/{{ op_epic_item }}/auth_token'`. Mirror the lookup() style for template vars.
- IGDB: `external_games` filtering by `uid = "<steam appid>"` — use `external_game_source = 1` (the old `category` field was deprecated); verify at live-verify and fall back to `category = 1` if the sandbox key rejects it.

---

## File Structure

```
~/Repos/game-sync-service/
  pyproject.toml
  README.md
  .gitignore
  src/game_sync_service/
    __init__.py
    config.py        # INI → Config dataclass
    models.py        # Game, Enrichment, serialize_game()
    lutris.py        # pga.db copy-reader + source mapping
    retroarch.py     # ROM scan + system→core mapping
    profiles.py      # gpu-manager game-profiles.json lookup
    library.py       # merge scan sources, sunshine names, sort; snapshot holder
    sunshine.py      # apps.json regen (sidecar-managed, atomic, reload_cmd)
    watcher.py       # watchdog debounced pga.db watcher
    store.py         # SQLite metadata store (enrichment rows + kv)
    overrides.py     # overrides.toml loader
    igdb.py          # IGDB client (token, throttle, batch, multiquery)
    sgdb.py          # SteamGridDB client (match, art pick, download)
    pipeline.py      # background enrichment orchestration
    api.py           # FastAPI app: /games + static art mounts
    main.py          # argparse entrypoint, wiring, uvicorn
  tests/
    conftest.py      # pga.db fixture builder, config factory
    test_config.py
    test_models.py
    test_lutris.py
    test_retroarch.py
    test_profiles.py
    test_library.py
    test_sunshine.py
    test_store.py
    test_overrides.py
    test_igdb.py
    test_sgdb.py
    test_pipeline.py
    test_api.py
    test_contract.py # home-player GAMES_RESPONSE subset assertion
```

Art layout on disk (all under `cover_cache_dir`, which terranse sets to `/var/lib/game-sync/covers`): covers at `{cover_cache_dir}/{game_id}.jpg`, backdrops at `{cover_cache_dir}/backdrops/{game_id}.jpg`, logos at `{cover_cache_dir}/logos/{game_id}.png`. API mounts `/covers` → `cover_cache_dir`, `/backdrops` → `cover_cache_dir/backdrops`, `/logos` → `cover_cache_dir/logos`.

Metadata SQLite DB: `{data_dir}/metadata.db`; sunshine sidecar: `{data_dir}/sunshine-managed.json`; overrides: `{data_dir}/overrides.toml`. `data_dir` defaults to `/var/lib/game-sync` (new `[storage] data_dir` key, additive).

---

### Task 1: Repo scaffold + config loader

**Files:**
- Create: `~/Repos/game-sync-service/pyproject.toml`, `.gitignore`, `src/game_sync_service/__init__.py`, `src/game_sync_service/config.py`
- Test: `tests/test_config.py`

**Interfaces:**
- Produces: `load_config(path: str | Path) -> Config`; `Config` dataclass with attributes `port: int`, `hostname: str`, `lutris_db_path: Path`, `lutris_cmd: str`, `lutris_coverart_dir: Path | None`, `sunshine_apps_path: Path`, `sunshine_reload_cmd: str`, `cover_cache_dir: Path`, `game_profiles_path: Path`, `data_dir: Path`, `steam_enabled: bool`, `epic_enabled: bool`, `gog_enabled: bool`, `retroarch_enabled: bool`, `retroarch_rom_path: Path | None`, `retroarch_cmd: str`, `retroarch_core_dir: Path`, `igdb_client_id: str`, `igdb_client_secret: str`, `steamgriddb_api_key: str`, and properties `igdb_enabled: bool`, `sgdb_enabled: bool`.

- [ ] **Step 1: Initialize repo and packaging**

```bash
mkdir -p ~/Repos/game-sync-service/src/game_sync_service ~/Repos/game-sync-service/tests
cd ~/Repos/game-sync-service && git init -b main
touch src/game_sync_service/__init__.py tests/__init__.py
printf '.venv/\n__pycache__/\n*.egg-info/\ndist/\n*.part\n' > .gitignore
```

`pyproject.toml`:

```toml
[project]
name = "game-sync-service"
version = "0.1.0"
description = "Bridges Lutris/RetroArch libraries to Sunshine and serves enriched game metadata"
requires-python = ">=3.12"
dependencies = [
    "fastapi>=0.111",
    "uvicorn>=0.30",
    "httpx>=0.27",
    "watchdog>=4",
]

[project.scripts]
game-sync-service = "game_sync_service.main:main"

[build-system]
requires = ["hatchling"]
build-backend = "hatchling.build"

[tool.hatch.build.targets.wheel]
packages = ["src/game_sync_service"]

[dependency-groups]
dev = [
    "pytest>=8",
    "pytest-asyncio>=0.24",
    "respx>=0.21",
]

[tool.pytest.ini_options]
asyncio_mode = "auto"
testpaths = ["tests"]
```

Run: `cd ~/Repos/game-sync-service && uv sync` — expect a `.venv` with fastapi/httpx/watchdog/pytest/respx resolved.

- [ ] **Step 2: Write the failing test** — `tests/test_config.py`:

```python
from pathlib import Path

import pytest

from game_sync_service.config import load_config

FULL_CONF = """
[general]
port = 9766
hostname = gaming-01

[lutris]
db_path = /home/gamer/.var/app/net.lutris.Lutris/data/lutris/pga.db
lutris_cmd = flatpak run net.lutris.Lutris
coverart_dir = /home/gamer/.var/app/net.lutris.Lutris/cache/lutris/coverart

[sunshine]
apps_path = /home/gamer/.config/sunshine/apps.json
reload_cmd = systemctl restart sunshine

[storage]
cover_cache_dir = /var/lib/game-sync/covers
game_profiles_path = /etc/gpu-manager/game-profiles.json
data_dir = /var/lib/game-sync

[stores]
steam_enabled = true
epic_enabled = true
gog_enabled = false
retroarch_enabled = true
retroarch_rom_path = /mnt/games/emulation/roms

[metadata]
igdb_client_id = abc
igdb_client_secret = shh
steamgriddb_api_key = key123
"""

MINIMAL_CONF = """
[general]
port = 9700

[lutris]
db_path = /tmp/pga.db

[sunshine]
apps_path = /tmp/apps.json

[storage]
cover_cache_dir = /tmp/covers
game_profiles_path = /tmp/game-profiles.json
"""


def _write(tmp_path: Path, content: str) -> Path:
    p = tmp_path / "game-sync.conf"
    p.write_text(content)
    return p


def test_full_config_parses(tmp_path):
    cfg = load_config(_write(tmp_path, FULL_CONF))
    assert cfg.port == 9766
    assert cfg.hostname == "gaming-01"
    assert cfg.lutris_db_path == Path("/home/gamer/.var/app/net.lutris.Lutris/data/lutris/pga.db")
    assert cfg.lutris_cmd == "flatpak run net.lutris.Lutris"
    assert cfg.lutris_coverart_dir == Path("/home/gamer/.var/app/net.lutris.Lutris/cache/lutris/coverart")
    assert cfg.sunshine_reload_cmd == "systemctl restart sunshine"
    assert cfg.gog_enabled is False
    assert cfg.retroarch_enabled is True
    assert cfg.retroarch_rom_path == Path("/mnt/games/emulation/roms")
    assert cfg.igdb_client_id == "abc"
    assert cfg.igdb_enabled is True
    assert cfg.sgdb_enabled is True
    assert cfg.data_dir == Path("/var/lib/game-sync")


def test_minimal_config_defaults(tmp_path):
    cfg = load_config(_write(tmp_path, MINIMAL_CONF))
    assert cfg.port == 9700
    assert cfg.hostname  # defaults to local hostname, non-empty
    assert cfg.lutris_cmd == "lutris"
    assert cfg.lutris_coverart_dir is None
    assert cfg.sunshine_reload_cmd == ""
    assert cfg.steam_enabled is True
    assert cfg.retroarch_enabled is False
    assert cfg.retroarch_rom_path is None
    assert cfg.retroarch_cmd == "flatpak run org.libretro.RetroArch"
    assert cfg.retroarch_core_dir == Path("/usr/lib/x86_64-linux-gnu/libretro")
    assert cfg.igdb_enabled is False
    assert cfg.sgdb_enabled is False
    assert cfg.data_dir == Path("/var/lib/game-sync")


def test_missing_file_raises(tmp_path):
    with pytest.raises(FileNotFoundError):
        load_config(tmp_path / "nope.conf")
```

- [ ] **Step 3: Run test to verify it fails**

Run: `uv run pytest tests/test_config.py -v` — expect: `ModuleNotFoundError: No module named 'game_sync_service.config'`.

- [ ] **Step 4: Write minimal implementation** — `src/game_sync_service/config.py`:

```python
from __future__ import annotations

import configparser
import socket
from dataclasses import dataclass
from pathlib import Path


@dataclass
class Config:
    port: int
    hostname: str
    lutris_db_path: Path
    lutris_cmd: str
    lutris_coverart_dir: Path | None
    sunshine_apps_path: Path
    sunshine_reload_cmd: str
    cover_cache_dir: Path
    game_profiles_path: Path
    data_dir: Path
    steam_enabled: bool
    epic_enabled: bool
    gog_enabled: bool
    retroarch_enabled: bool
    retroarch_rom_path: Path | None
    retroarch_cmd: str
    retroarch_core_dir: Path
    igdb_client_id: str
    igdb_client_secret: str
    steamgriddb_api_key: str

    @property
    def igdb_enabled(self) -> bool:
        return bool(self.igdb_client_id and self.igdb_client_secret)

    @property
    def sgdb_enabled(self) -> bool:
        return bool(self.steamgriddb_api_key)


def _opt_path(value: str) -> Path | None:
    return Path(value) if value else None


def load_config(path: str | Path) -> Config:
    parser = configparser.ConfigParser()
    if not parser.read(path):
        raise FileNotFoundError(path)
    return Config(
        port=parser.getint("general", "port", fallback=9766),
        hostname=parser.get("general", "hostname", fallback=socket.gethostname()),
        lutris_db_path=Path(parser.get("lutris", "db_path")),
        lutris_cmd=parser.get("lutris", "lutris_cmd", fallback="lutris"),
        lutris_coverart_dir=_opt_path(parser.get("lutris", "coverart_dir", fallback="")),
        sunshine_apps_path=Path(parser.get("sunshine", "apps_path")),
        sunshine_reload_cmd=parser.get("sunshine", "reload_cmd", fallback=""),
        cover_cache_dir=Path(parser.get("storage", "cover_cache_dir")),
        game_profiles_path=Path(parser.get("storage", "game_profiles_path")),
        data_dir=Path(parser.get("storage", "data_dir", fallback="/var/lib/game-sync")),
        steam_enabled=parser.getboolean("stores", "steam_enabled", fallback=True),
        epic_enabled=parser.getboolean("stores", "epic_enabled", fallback=True),
        gog_enabled=parser.getboolean("stores", "gog_enabled", fallback=True),
        retroarch_enabled=parser.getboolean("stores", "retroarch_enabled", fallback=False),
        retroarch_rom_path=_opt_path(parser.get("stores", "retroarch_rom_path", fallback="")),
        retroarch_cmd=parser.get(
            "stores", "retroarch_cmd", fallback="flatpak run org.libretro.RetroArch"
        ),
        retroarch_core_dir=Path(
            parser.get(
                "stores", "retroarch_core_dir", fallback="/usr/lib/x86_64-linux-gnu/libretro"
            )
        ),
        igdb_client_id=parser.get("metadata", "igdb_client_id", fallback=""),
        igdb_client_secret=parser.get("metadata", "igdb_client_secret", fallback=""),
        steamgriddb_api_key=parser.get("metadata", "steamgriddb_api_key", fallback=""),
    )
```

- [ ] **Step 5: Run test to verify it passes**

Run: `uv run pytest tests/test_config.py -v` — expect 3 PASS.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat: repo scaffold, packaging, INI config loader"
```

---

### Task 2: Models + wire serialization

**Files:**
- Create: `src/game_sync_service/models.py`
- Test: `tests/test_models.py`

**Interfaces:**
- Produces:
  - `@dataclass Game`: `id: str`, `name: str`, `source: str`, `platform: str | None`, `state: str`, `sunshine_app_name: str | None = None`, `gpu_profile_recommended: str | None = None`, `emulator: str | None = None`, `family_shared: bool = False`, `installed_at: int | None = None`, `slug: str | None = None`, `service_appid: str | None = None`, `release_year_hint: int | None = None`, `rom_path: str | None = None`, `lutris_id: int | None = None`.
  - `@dataclass Enrichment`: `game_id: str`, `igdb_id: int | None = None`, `sgdb_id: int | None = None`, `description: str | None = None`, `genres: list[str] = field(default_factory=list)`, `release_year: int | None = None`, `rating: float | None = None`, `has_cover: bool = False`, `has_backdrop: bool = False`, `has_logo: bool = False`.
  - `serialize_game(game: Game, enrichment: Enrichment | None = None) -> dict` producing exactly the wire contract keys.

- [ ] **Step 1: Write the failing test** — `tests/test_models.py`:

```python
from game_sync_service.models import Enrichment, Game, serialize_game


def _game(**kw):
    base = dict(
        id="steam-12345", name="Elden Ring", source="steam", platform="linux",
        state="installed", sunshine_app_name="Elden Ring",
        gpu_profile_recommended="Q-12C",
    )
    base.update(kw)
    return Game(**base)


def test_serialize_unenriched_game_has_all_contract_keys():
    data = serialize_game(_game())
    assert data == {
        "id": "steam-12345",
        "name": "Elden Ring",
        "source": "steam",
        "platform": "linux",
        "cover_url": None,
        "state": "installed",
        "sunshine_app_name": "Elden Ring",
        "gpu_profile_recommended": "Q-12C",
        "emulator": None,
        "family_shared": False,
        "description": None,
        "genres": [],
        "release_year": None,
        "rating": None,
        "backdrop_url": None,
        "logo_url": None,
    }


def test_serialize_enriched_game_builds_relative_art_urls():
    enr = Enrichment(
        game_id="steam-12345", igdb_id=119133, sgdb_id=5247,
        description="A vast world…", genres=["Role-playing (RPG)"],
        release_year=2022, rating=94.5,
        has_cover=True, has_backdrop=True, has_logo=True,
    )
    data = serialize_game(_game(), enr)
    assert data["cover_url"] == "/covers/steam-12345.jpg"
    assert data["backdrop_url"] == "/backdrops/steam-12345.jpg"
    assert data["logo_url"] == "/logos/steam-12345.png"
    assert data["description"] == "A vast world…"
    assert data["genres"] == ["Role-playing (RPG)"]
    assert data["release_year"] == 2022
    assert data["rating"] == 94.5


def test_serialize_partial_enrichment_keeps_missing_art_null():
    enr = Enrichment(game_id="steam-12345", description="text only")
    data = serialize_game(_game(), enr)
    assert data["cover_url"] is None
    assert data["backdrop_url"] is None
    assert data["logo_url"] is None
    assert data["description"] == "text only"
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_models.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/models.py`:

```python
from __future__ import annotations

from dataclasses import dataclass, field


@dataclass
class Game:
    id: str
    name: str
    source: str  # steam|epic|gog|retroarch|lutris
    platform: str | None
    state: str  # installed|installing|not_installed|queued|update_available
    sunshine_app_name: str | None = None
    gpu_profile_recommended: str | None = None
    emulator: str | None = None
    family_shared: bool = False
    # internal hints, not serialized
    installed_at: int | None = None
    slug: str | None = None
    service_appid: str | None = None
    release_year_hint: int | None = None
    rom_path: str | None = None
    lutris_id: int | None = None


@dataclass
class Enrichment:
    game_id: str
    igdb_id: int | None = None
    sgdb_id: int | None = None
    description: str | None = None
    genres: list[str] = field(default_factory=list)
    release_year: int | None = None
    rating: float | None = None
    has_cover: bool = False
    has_backdrop: bool = False
    has_logo: bool = False


def serialize_game(game: Game, enrichment: Enrichment | None = None) -> dict:
    enr = enrichment or Enrichment(game_id=game.id)
    return {
        "id": game.id,
        "name": game.name,
        "source": game.source,
        "platform": game.platform,
        "cover_url": f"/covers/{game.id}.jpg" if enr.has_cover else None,
        "state": game.state,
        "sunshine_app_name": game.sunshine_app_name,
        "gpu_profile_recommended": game.gpu_profile_recommended,
        "emulator": game.emulator,
        "family_shared": game.family_shared,
        "description": enr.description,
        "genres": list(enr.genres),
        "release_year": enr.release_year,
        "rating": enr.rating,
        "backdrop_url": f"/backdrops/{game.id}.jpg" if enr.has_backdrop else None,
        "logo_url": f"/logos/{game.id}.png" if enr.has_logo else None,
    }
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_models.py -v` — expect 3 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: Game/Enrichment models and wire-contract serialization"
```

---

### Task 3: Lutris pga.db reader + fixture builder

**Files:**
- Create: `src/game_sync_service/lutris.py`, `tests/conftest.py`
- Test: `tests/test_lutris.py`

**Interfaces:**
- Consumes: `Config` (Task 1), `Game` (Task 2).
- Produces:
  - `read_lutris_games(config: Config) -> list[Game]` — copies the db to a temp file, reads defensively, applies store-enabled filters.
  - conftest: `make_pga_db(path: Path, games: list[dict]) -> Path` and pytest fixture `pga_db_factory(tmp_path)`; fixture `config_factory(tmp_path)` returning `Config` objects with all paths under `tmp_path` and keyword overrides.

- [ ] **Step 1: Write conftest fixtures** — `tests/conftest.py`:

```python
from __future__ import annotations

import sqlite3
from pathlib import Path

import pytest

from game_sync_service.config import Config

GAMES_DDL = """
CREATE TABLE games (
    id INTEGER PRIMARY KEY,
    name TEXT, sortname TEXT, slug TEXT, installer_slug TEXT, parent_slug TEXT,
    platform TEXT, runner TEXT, executable TEXT, directory TEXT,
    updated DATETIME, lastplayed INTEGER, installed INTEGER, installed_at INTEGER,
    year INTEGER, configpath TEXT, has_custom_banner INTEGER, has_custom_icon INTEGER,
    has_custom_coverart_big INTEGER, playtime REAL, service TEXT, service_id TEXT,
    discord_id TEXT
)
"""


def make_pga_db(path: Path, games: list[dict]) -> Path:
    conn = sqlite3.connect(path)
    conn.execute(GAMES_DDL)
    for g in games:
        cols = ", ".join(g)
        placeholders = ", ".join("?" * len(g))
        conn.execute(f"INSERT INTO games ({cols}) VALUES ({placeholders})", list(g.values()))
    conn.commit()
    conn.close()
    return path


@pytest.fixture
def pga_db_factory(tmp_path):
    def _make(games: list[dict], filename: str = "pga.db") -> Path:
        return make_pga_db(tmp_path / filename, games)

    return _make


@pytest.fixture
def config_factory(tmp_path):
    def _make(**overrides) -> Config:
        base = dict(
            port=9766,
            hostname="gaming-test",
            lutris_db_path=tmp_path / "pga.db",
            lutris_cmd="lutris",
            lutris_coverart_dir=None,
            sunshine_apps_path=tmp_path / "apps.json",
            sunshine_reload_cmd="",
            cover_cache_dir=tmp_path / "covers",
            game_profiles_path=tmp_path / "game-profiles.json",
            data_dir=tmp_path / "data",
            steam_enabled=True,
            epic_enabled=True,
            gog_enabled=True,
            retroarch_enabled=False,
            retroarch_rom_path=None,
            retroarch_cmd="flatpak run org.libretro.RetroArch",
            retroarch_core_dir=Path("/usr/lib/x86_64-linux-gnu/libretro"),
            igdb_client_id="",
            igdb_client_secret="",
            steamgriddb_api_key="",
        )
        base.update(overrides)
        cfg = Config(**base)
        cfg.data_dir.mkdir(parents=True, exist_ok=True)
        cfg.cover_cache_dir.mkdir(parents=True, exist_ok=True)
        return cfg

    return _make
```

- [ ] **Step 2: Write the failing test** — `tests/test_lutris.py`:

```python
from game_sync_service.lutris import read_lutris_games

ELDEN = dict(
    id=1, name="Elden Ring", slug="elden-ring", runner="steam", platform="Linux",
    installed=1, installed_at=1700000000, year=2022, service="steam", service_id="1245620",
)
FORTNITE = dict(
    id=2, name="Fortnite", slug="fortnite", runner="wine", platform="Windows",
    installed=0, installed_at=None, year=2017, service="egs", service_id="fn-uid",
)
CUSTOM = dict(
    id=3, name="Some Mod", slug="some-mod", runner="linux", platform="Linux",
    installed=1, installed_at=1690000000, service=None, service_id=None,
)


def test_reads_and_maps_games(pga_db_factory, config_factory):
    db = pga_db_factory([ELDEN, FORTNITE, CUSTOM])
    games = read_lutris_games(config_factory(lutris_db_path=db))
    by_id = {g.id: g for g in games}

    elden = by_id["steam-1245620"]
    assert elden.name == "Elden Ring"
    assert elden.source == "steam"
    assert elden.state == "installed"
    assert elden.platform == "linux"
    assert elden.service_appid == "1245620"
    assert elden.release_year_hint == 2022
    assert elden.installed_at == 1700000000
    assert elden.lutris_id == 1

    fortnite = by_id["epic-fn-uid"]
    assert fortnite.source == "epic"
    assert fortnite.state == "not_installed"

    custom = by_id["lutris-some-mod"]
    assert custom.source == "lutris"
    assert custom.state == "installed"


def test_store_disabled_filters_source(pga_db_factory, config_factory):
    db = pga_db_factory([ELDEN, FORTNITE])
    games = read_lutris_games(config_factory(lutris_db_path=db, epic_enabled=False))
    assert [g.id for g in games] == ["steam-1245620"]


def test_missing_db_returns_empty(config_factory, tmp_path):
    games = read_lutris_games(config_factory(lutris_db_path=tmp_path / "absent.db"))
    assert games == []


def test_older_schema_without_some_columns(config_factory, tmp_path):
    import sqlite3

    db = tmp_path / "old.db"
    conn = sqlite3.connect(db)
    conn.execute(
        "CREATE TABLE games (id INTEGER PRIMARY KEY, name TEXT, slug TEXT,"
        " runner TEXT, platform TEXT, installed INTEGER, service TEXT, service_id TEXT)"
    )
    conn.execute(
        "INSERT INTO games (id, name, slug, runner, platform, installed, service, service_id)"
        " VALUES (1, 'Witcher 3', 'witcher-3', 'gog', 'Linux', 1, 'gog', '1207664663')"
    )
    conn.commit()
    conn.close()
    games = read_lutris_games(config_factory(lutris_db_path=db))
    assert games[0].id == "gog-1207664663"
    assert games[0].installed_at is None
    assert games[0].release_year_hint is None


def test_rows_without_name_or_slug_are_skipped(pga_db_factory, config_factory):
    db = pga_db_factory([dict(id=9, name=None, slug=None, installed=1)])
    assert read_lutris_games(config_factory(lutris_db_path=db)) == []
```

- [ ] **Step 3: Run test to verify it fails**

Run: `uv run pytest tests/test_lutris.py -v` — expect `ModuleNotFoundError: No module named 'game_sync_service.lutris'`.

- [ ] **Step 4: Write minimal implementation** — `src/game_sync_service/lutris.py`:

```python
from __future__ import annotations

import shutil
import sqlite3
import tempfile
from pathlib import Path

from game_sync_service.config import Config
from game_sync_service.models import Game

SERVICE_TO_SOURCE = {"steam": "steam", "egs": "epic", "gog": "gog"}

_WANTED = [
    "id", "name", "slug", "runner", "platform",
    "installed", "installed_at", "year", "service", "service_id",
]


def _source_enabled(source: str, config: Config) -> bool:
    return {
        "steam": config.steam_enabled,
        "epic": config.epic_enabled,
        "gog": config.gog_enabled,
    }.get(source, True)


def read_lutris_games(config: Config) -> list[Game]:
    if not config.lutris_db_path.exists():
        return []
    # Lutris may hold the db open mid-write; read a private copy.
    with tempfile.TemporaryDirectory(prefix="game-sync-pga") as tmp:
        copy = Path(tmp) / "pga.db"
        shutil.copy(config.lutris_db_path, copy)
        conn = sqlite3.connect(f"file:{copy}?mode=ro", uri=True)
        try:
            conn.row_factory = sqlite3.Row
            available = {r[1] for r in conn.execute("PRAGMA table_info(games)")}
            select = ", ".join(c for c in _WANTED if c in available)
            rows = conn.execute(f"SELECT {select} FROM games").fetchall()
        finally:
            conn.close()

    games: list[Game] = []
    for row in rows:
        r = dict(row)
        name, slug = r.get("name"), r.get("slug")
        if not name or not slug:
            continue
        source = SERVICE_TO_SOURCE.get(r.get("service") or "", "lutris")
        if not _source_enabled(source, config):
            continue
        service_id = r.get("service_id")
        game_id = f"{source}-{service_id}" if source != "lutris" and service_id else f"lutris-{slug}"
        platform = r.get("platform")
        games.append(
            Game(
                id=game_id,
                name=name,
                source=source,
                platform=platform.lower() if platform else None,
                state="installed" if r.get("installed") else "not_installed",
                installed_at=r.get("installed_at"),
                slug=slug,
                service_appid=service_id if source == "steam" else None,
                release_year_hint=r.get("year"),
                lutris_id=r.get("id"),
            )
        )
    return games
```

- [ ] **Step 5: Run test to verify it passes**

Run: `uv run pytest tests/test_lutris.py -v` — expect 5 PASS.

- [ ] **Step 6: Commit**

```bash
git add -A && git commit -m "feat: Lutris pga.db copy-reader with defensive schema handling"
```

---

### Task 4: RetroArch ROM scanner

**Files:**
- Create: `src/game_sync_service/retroarch.py`
- Test: `tests/test_retroarch.py`

**Interfaces:**
- Consumes: `Config`, `Game`.
- Produces: `scan_retroarch_games(config: Config) -> list[Game]`; module constant `SYSTEM_CORES: dict[str, tuple[str, set[str]]]` mapping system dir name → `(core, {extensions})`; helper `clean_rom_name(stem: str) -> str`.

ROM layout assumption (matches `/mnt/games/emulation/roms` on the VM): one subdirectory per system (`n64/`, `snes/`, …), ROM files inside. Cores follow the terranse apt set: mupen64plus_next, snes9x, nestopia, mgba (GBA+GB/GBC), beetle_psx_hw, pcsx2, ppsspp, dolphin (GC+Wii), desmume.

- [ ] **Step 1: Write the failing test** — `tests/test_retroarch.py`:

```python
from game_sync_service.retroarch import clean_rom_name, scan_retroarch_games


def _roms(tmp_path):
    root = tmp_path / "roms"
    (root / "n64").mkdir(parents=True)
    (root / "n64" / "Super Mario 64 (USA).z64").touch()
    (root / "n64" / "notes.txt").touch()
    (root / "snes").mkdir()
    (root / "snes" / "Chrono_Trigger.sfc").touch()
    (root / "unknown-system").mkdir()
    (root / "unknown-system" / "thing.bin").touch()
    return root


def test_scans_known_systems_only(tmp_path, config_factory):
    cfg = config_factory(retroarch_enabled=True, retroarch_rom_path=_roms(tmp_path))
    games = scan_retroarch_games(cfg)
    ids = sorted(g.id for g in games)
    assert ids == ["retroarch-n64-super-mario-64", "retroarch-snes-chrono-trigger"]
    mario = next(g for g in games if "mario" in g.id)
    assert mario.name == "Super Mario 64"
    assert mario.source == "retroarch"
    assert mario.platform == "n64"
    assert mario.state == "installed"
    assert mario.emulator == "mupen64plus_next"
    assert mario.rom_path and mario.rom_path.endswith("Super Mario 64 (USA).z64")


def test_disabled_or_missing_path_returns_empty(tmp_path, config_factory):
    assert scan_retroarch_games(config_factory(retroarch_enabled=False)) == []
    cfg = config_factory(retroarch_enabled=True, retroarch_rom_path=tmp_path / "nope")
    assert scan_retroarch_games(cfg) == []


def test_clean_rom_name_strips_tags_and_underscores():
    assert clean_rom_name("Super Mario 64 (USA)") == "Super Mario 64"
    assert clean_rom_name("Chrono_Trigger") == "Chrono Trigger"
    assert clean_rom_name("Zelda [!] (E) [f1]") == "Zelda"
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_retroarch.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/retroarch.py`:

```python
from __future__ import annotations

import re

from game_sync_service.config import Config
from game_sync_service.models import Game

# system dir name -> (libretro core, accepted extensions)
SYSTEM_CORES: dict[str, tuple[str, set[str]]] = {
    "nes": ("nestopia", {".nes"}),
    "snes": ("snes9x", {".sfc", ".smc"}),
    "n64": ("mupen64plus_next", {".z64", ".n64", ".v64"}),
    "gb": ("mgba", {".gb", ".gbc"}),
    "gba": ("mgba", {".gba"}),
    "nds": ("desmume", {".nds"}),
    "psx": ("beetle_psx_hw", {".cue", ".chd", ".pbp"}),
    "ps2": ("pcsx2", {".iso", ".chd"}),
    "psp": ("ppsspp", {".iso", ".cso"}),
    "gamecube": ("dolphin", {".iso", ".rvz", ".gcm"}),
    "wii": ("dolphin", {".iso", ".rvz", ".wbfs"}),
}

_TAG_RE = re.compile(r"[\(\[][^\)\]]*[\)\]]")


def clean_rom_name(stem: str) -> str:
    name = _TAG_RE.sub("", stem).replace("_", " ")
    return re.sub(r"\s+", " ", name).strip()


def _slugify(text: str) -> str:
    return re.sub(r"-+", "-", re.sub(r"[^a-z0-9]", "-", text.lower())).strip("-")


def scan_retroarch_games(config: Config) -> list[Game]:
    root = config.retroarch_rom_path
    if not config.retroarch_enabled or root is None or not root.is_dir():
        return []
    games: list[Game] = []
    for system_dir in sorted(root.iterdir()):
        entry = SYSTEM_CORES.get(system_dir.name)
        if not entry or not system_dir.is_dir():
            continue
        core, extensions = entry
        for rom in sorted(system_dir.iterdir()):
            if rom.suffix.lower() not in extensions:
                continue
            name = clean_rom_name(rom.stem)
            games.append(
                Game(
                    id=f"retroarch-{system_dir.name}-{_slugify(name)}",
                    name=name,
                    source="retroarch",
                    platform=system_dir.name,
                    state="installed",
                    emulator=core,
                    slug=_slugify(name),
                    rom_path=str(rom),
                )
            )
    return games
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_retroarch.py -v` — expect 3 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: RetroArch ROM scanner with per-system core mapping"
```

---

### Task 5: GPU profile lookup

**Files:**
- Create: `src/game_sync_service/profiles.py`
- Test: `tests/test_profiles.py`

**Interfaces:**
- Consumes: `Game`.
- Produces: `load_profiles(path: Path) -> dict | None` (None when file absent/unreadable) and `recommended_profile(game: Game, profiles: dict | None) -> str | None`.

Profile file format (real template at `terranse/ansible/roles/gpu-manager/templates/game-profiles.json.j2`): `{"profiles": {"steam:1245620": {"recommended_profile": "Q-8C", ...}, "emulator:retroarch": {...}}, "defaults": {"unknown_game": "Q-4C", ...}}`.

- [ ] **Step 1: Write the failing test** — `tests/test_profiles.py`:

```python
import json

from game_sync_service.models import Game
from game_sync_service.profiles import load_profiles, recommended_profile

PROFILES = {
    "profiles": {
        "steam:1245620": {"name": "Elden Ring", "recommended_profile": "Q-8C"},
        "emulator:retroarch": {"name": "RetroArch", "recommended_profile": "Q-1C"},
    },
    "defaults": {"unknown_game": "Q-4C"},
}


def _game(**kw):
    base = dict(id="steam-1245620", name="Elden Ring", source="steam",
                platform="linux", state="installed", service_appid="1245620")
    base.update(kw)
    return Game(**base)


def test_missing_file_yields_none_profile(tmp_path):
    profiles = load_profiles(tmp_path / "absent.json")
    assert profiles is None
    assert recommended_profile(_game(), profiles) is None


def test_steam_appid_lookup(tmp_path):
    p = tmp_path / "game-profiles.json"
    p.write_text(json.dumps(PROFILES))
    profiles = load_profiles(p)
    assert recommended_profile(_game(), profiles) == "Q-8C"


def test_retroarch_uses_emulator_key(tmp_path):
    p = tmp_path / "game-profiles.json"
    p.write_text(json.dumps(PROFILES))
    game = _game(id="retroarch-n64-mario", source="retroarch", service_appid=None)
    assert recommended_profile(game, load_profiles(p)) == "Q-1C"


def test_unknown_game_falls_back_to_default(tmp_path):
    p = tmp_path / "game-profiles.json"
    p.write_text(json.dumps(PROFILES))
    game = _game(id="gog-999", source="gog", service_appid=None)
    assert recommended_profile(game, load_profiles(p)) == "Q-4C"


def test_corrupt_file_yields_none(tmp_path):
    p = tmp_path / "game-profiles.json"
    p.write_text("{nope")
    assert load_profiles(p) is None
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_profiles.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/profiles.py`:

```python
from __future__ import annotations

import json
import logging
from pathlib import Path

from game_sync_service.models import Game

logger = logging.getLogger(__name__)


def load_profiles(path: Path) -> dict | None:
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        return None
    except (OSError, json.JSONDecodeError):
        logger.warning("Unreadable game profiles file: %s", path)
        return None


def recommended_profile(game: Game, profiles: dict | None) -> str | None:
    if profiles is None:
        return None
    table = profiles.get("profiles", {})
    if game.source == "retroarch":
        entry = table.get("emulator:retroarch")
    elif game.source == "steam" and game.service_appid:
        entry = table.get(f"steam:{game.service_appid}")
    else:
        entry = None
    if entry and entry.get("recommended_profile"):
        return entry["recommended_profile"]
    return profiles.get("defaults", {}).get("unknown_game")
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_profiles.py -v` — expect 5 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: gpu-manager game-profiles lookup with unknown_game fallback"
```

---

### Task 6: Library (merge, sunshine names, profiles, ordering)

**Files:**
- Create: `src/game_sync_service/library.py`
- Test: `tests/test_library.py`

**Interfaces:**
- Consumes: `read_lutris_games` (Task 3), `scan_retroarch_games` (Task 4), `load_profiles`/`recommended_profile` (Task 5).
- Produces: `class Library` with `__init__(self, config: Config)`, `scan(self) -> list[Game]` (blocking; safe to run in a thread) and `snapshot(self) -> list[Game]`. Scan rules: merge both sources; assign `sunshine_app_name = name` to every **installed** game, de-duplicating collisions as `"{name} ({source})"`; fill `gpu_profile_recommended`; sort installed-most-recently first (`installed_at` desc, `None` last, then name).

- [ ] **Step 1: Write the failing test** — `tests/test_library.py`:

```python
import json

from game_sync_service.library import Library

LUTRIS_ROWS = [
    dict(id=1, name="Elden Ring", slug="elden-ring", runner="steam", platform="Linux",
         installed=1, installed_at=100, service="steam", service_id="1245620"),
    dict(id=2, name="Elden Ring", slug="elden-ring-gog", runner="wine", platform="Windows",
         installed=1, installed_at=300, service="gog", service_id="99"),
    dict(id=3, name="Fortnite", slug="fortnite", runner="wine", platform="Windows",
         installed=0, service="egs", service_id="fn"),
]


def _library(pga_db_factory, config_factory, tmp_path, **cfg):
    db = pga_db_factory(LUTRIS_ROWS)
    roms = tmp_path / "roms" / "n64"
    roms.mkdir(parents=True)
    (roms / "Super Mario 64.z64").touch()
    profiles = tmp_path / "game-profiles.json"
    profiles.write_text(json.dumps({
        "profiles": {"steam:1245620": {"recommended_profile": "Q-8C"}},
        "defaults": {"unknown_game": "Q-4C"},
    }))
    config = config_factory(
        lutris_db_path=db, retroarch_enabled=True,
        retroarch_rom_path=tmp_path / "roms", game_profiles_path=profiles, **cfg,
    )
    return Library(config)


def test_scan_merges_sorts_and_snapshots(pga_db_factory, config_factory, tmp_path):
    lib = _library(pga_db_factory, config_factory, tmp_path)
    assert lib.snapshot() == []
    games = lib.scan()
    ids = [g.id for g in games]
    # installed_at desc first (gog 300, steam 100), then installed_at None sorted by name
    assert ids[:2] == ["gog-99", "steam-1245620"]
    assert set(ids) == {"gog-99", "steam-1245620", "epic-fn", "retroarch-n64-super-mario-64"}
    assert [g.id for g in lib.snapshot()] == ids


def test_sunshine_names_assigned_and_deduped(pga_db_factory, config_factory, tmp_path):
    games = _library(pga_db_factory, config_factory, tmp_path).scan()
    by_id = {g.id: g for g in games}
    names = {by_id["gog-99"].sunshine_app_name, by_id["steam-1245620"].sunshine_app_name}
    assert names == {"Elden Ring", "Elden Ring (steam)"} or names == {"Elden Ring (gog)", "Elden Ring"}
    assert by_id["epic-fn"].sunshine_app_name is None  # not installed
    assert by_id["retroarch-n64-super-mario-64"].sunshine_app_name == "Super Mario 64"


def test_gpu_profiles_applied(pga_db_factory, config_factory, tmp_path):
    games = _library(pga_db_factory, config_factory, tmp_path).scan()
    by_id = {g.id: g for g in games}
    assert by_id["steam-1245620"].gpu_profile_recommended == "Q-8C"
    assert by_id["gog-99"].gpu_profile_recommended == "Q-4C"
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_library.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/library.py`:

```python
from __future__ import annotations

from game_sync_service.config import Config
from game_sync_service.lutris import read_lutris_games
from game_sync_service.models import Game
from game_sync_service.profiles import load_profiles, recommended_profile
from game_sync_service.retroarch import scan_retroarch_games


def _assign_sunshine_names(games: list[Game]) -> None:
    taken: set[str] = set()
    for game in games:
        if game.state != "installed":
            continue
        name = game.name if game.name not in taken else f"{game.name} ({game.source})"
        game.sunshine_app_name = name
        taken.add(name)


class Library:
    def __init__(self, config: Config):
        self._config = config
        self._games: list[Game] = []

    def scan(self) -> list[Game]:
        games = read_lutris_games(self._config) + scan_retroarch_games(self._config)
        games.sort(key=lambda g: (g.installed_at is None, -(g.installed_at or 0), g.name))
        _assign_sunshine_names(games)
        profiles = load_profiles(self._config.game_profiles_path)
        for game in games:
            game.gpu_profile_recommended = recommended_profile(game, profiles)
        self._games = games
        return games

    def snapshot(self) -> list[Game]:
        return list(self._games)
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_library.py -v` — expect 3 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: Library merges sources, names sunshine apps, applies gpu profiles"
```

---

### Task 7: Sunshine apps.json sync

**Files:**
- Create: `src/game_sync_service/sunshine.py`
- Test: `tests/test_sunshine.py`

**Interfaces:**
- Consumes: `Config`, `Game`.
- Produces: `sync_sunshine_apps(games: list[Game], config: Config) -> bool` — returns True when the file content changed. Behavior:
  - Only installed games with a `sunshine_app_name` get entries.
  - Lutris-backed games: `cmd = "{lutris_cmd} lutris:rungameid/{lutris_id}"`.
  - RetroArch games: `cmd = '{retroarch_cmd} -L {core_dir}/{emulator}_libretro.so "{rom_path}"'`.
  - Entries we own are tracked in sidecar `{data_dir}/sunshine-managed.json` (JSON list of names); pre-existing entries (Desktop, Steam Big Picture, user additions) are preserved verbatim and their names are never reused.
  - Missing apps.json → start from `{"env": {}, "apps": []}`.
  - Atomic write (temp file + `os.replace` in same directory), only when content differs.
  - When changed and `config.sunshine_reload_cmd` non-empty, run it via `subprocess.run(cmd, shell=True)` (Sunshine 2026 does not watch the file).

- [ ] **Step 1: Write the failing test** — `tests/test_sunshine.py`:

```python
import json
from unittest.mock import patch

from game_sync_service.models import Game
from game_sync_service.sunshine import sync_sunshine_apps

EXISTING = {
    "env": {"PATH": "$(PATH):$(HOME)/.local/bin"},
    "apps": [
        {"name": "Desktop", "image-path": "", "cmd": "", "auto-detach": True},
        {"name": "Steam Big Picture", "cmd": "steam -gamepadui", "auto-detach": True},
    ],
}


def _games():
    return [
        Game(id="steam-1", name="Elden Ring", source="steam", platform="linux",
             state="installed", sunshine_app_name="Elden Ring", lutris_id=7),
        Game(id="epic-2", name="Fortnite", source="epic", platform="windows",
             state="not_installed"),
        Game(id="retroarch-n64-mario", name="Super Mario 64", source="retroarch",
             platform="n64", state="installed", sunshine_app_name="Super Mario 64",
             emulator="mupen64plus_next", rom_path="/roms/n64/mario.z64"),
    ]


def test_generates_entries_preserving_existing(config_factory):
    cfg = config_factory()
    cfg.sunshine_apps_path.write_text(json.dumps(EXISTING))
    changed = sync_sunshine_apps(_games(), cfg)
    assert changed is True
    data = json.loads(cfg.sunshine_apps_path.read_text())
    names = [a["name"] for a in data["apps"]]
    assert names == ["Desktop", "Steam Big Picture", "Elden Ring", "Super Mario 64"]
    elden = next(a for a in data["apps"] if a["name"] == "Elden Ring")
    assert elden["cmd"] == "lutris lutris:rungameid/7"
    mario = next(a for a in data["apps"] if a["name"] == "Super Mario 64")
    assert mario["cmd"] == (
        'flatpak run org.libretro.RetroArch'
        ' -L /usr/lib/x86_64-linux-gnu/libretro/mupen64plus_next_libretro.so'
        ' "/roms/n64/mario.z64"'
    )
    assert data["env"] == EXISTING["env"]
    sidecar = json.loads((cfg.data_dir / "sunshine-managed.json").read_text())
    assert sorted(sidecar) == ["Elden Ring", "Super Mario 64"]


def test_removes_stale_managed_entries_but_not_user_ones(config_factory):
    cfg = config_factory()
    cfg.sunshine_apps_path.write_text(json.dumps(EXISTING))
    sync_sunshine_apps(_games(), cfg)
    # game uninstalled -> entry disappears, user entries stay
    sync_sunshine_apps([g for g in _games() if g.source != "retroarch"], cfg)
    names = [a["name"] for a in json.loads(cfg.sunshine_apps_path.read_text())["apps"]]
    assert names == ["Desktop", "Steam Big Picture", "Elden Ring"]


def test_idempotent_and_no_reload_when_unchanged(config_factory):
    cfg = config_factory(sunshine_reload_cmd="echo reload")
    cfg.sunshine_apps_path.write_text(json.dumps(EXISTING))
    with patch("game_sync_service.sunshine.subprocess.run") as run:
        assert sync_sunshine_apps(_games(), cfg) is True
        run.assert_called_once_with("echo reload", shell=True, check=False)
        run.reset_mock()
        assert sync_sunshine_apps(_games(), cfg) is False
        run.assert_not_called()


def test_missing_apps_file_starts_fresh(config_factory):
    cfg = config_factory()
    assert sync_sunshine_apps(_games(), cfg) is True
    data = json.loads(cfg.sunshine_apps_path.read_text())
    assert [a["name"] for a in data["apps"]] == ["Elden Ring", "Super Mario 64"]
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_sunshine.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/sunshine.py`:

```python
from __future__ import annotations

import json
import logging
import os
import subprocess
import tempfile
from pathlib import Path

from game_sync_service.config import Config
from game_sync_service.models import Game

logger = logging.getLogger(__name__)


def _load_json(path: Path, default):
    try:
        return json.loads(path.read_text())
    except (FileNotFoundError, json.JSONDecodeError):
        return default


def _game_entry(game: Game, config: Config) -> dict | None:
    if game.source == "retroarch":
        if not game.rom_path or not game.emulator:
            return None
        core = config.retroarch_core_dir / f"{game.emulator}_libretro.so"
        cmd = f'{config.retroarch_cmd} -L {core} "{game.rom_path}"'
    else:
        if game.lutris_id is None:
            return None
        cmd = f"{config.lutris_cmd} lutris:rungameid/{game.lutris_id}"
    return {"name": game.sunshine_app_name, "cmd": cmd, "image-path": "", "auto-detach": True}


def _atomic_write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=path.name)
    try:
        with os.fdopen(fd, "w") as f:
            f.write(content)
        os.replace(tmp, path)
    except BaseException:
        os.unlink(tmp)
        raise


def sync_sunshine_apps(games: list[Game], config: Config) -> bool:
    apps_path = config.sunshine_apps_path
    sidecar = config.data_dir / "sunshine-managed.json"
    current = _load_json(apps_path, {"env": {}, "apps": []})
    managed = set(_load_json(sidecar, []))

    kept = [a for a in current.get("apps", []) if a.get("name") not in managed]
    kept_names = {a.get("name") for a in kept}

    entries = []
    for game in games:
        if game.state != "installed" or not game.sunshine_app_name:
            continue
        if game.sunshine_app_name in kept_names:
            continue  # never shadow a user-defined entry
        entry = _game_entry(game, config)
        if entry:
            entries.append(entry)

    desired = {**current, "apps": kept + entries}
    serialized = json.dumps(desired, indent=2)
    if _load_json(apps_path, None) == desired:
        return False

    _atomic_write(apps_path, serialized)
    config.data_dir.mkdir(parents=True, exist_ok=True)
    _atomic_write(sidecar, json.dumps(sorted(e["name"] for e in entries)))
    if config.sunshine_reload_cmd:
        logger.info("apps.json changed, running reload_cmd")
        subprocess.run(config.sunshine_reload_cmd, shell=True, check=False)
    return True
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_sunshine.py -v` — expect 4 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: sidecar-managed atomic Sunshine apps.json sync with reload hook"
```

---

### Task 8: Metadata store + overrides

**Files:**
- Create: `src/game_sync_service/store.py`, `src/game_sync_service/overrides.py`
- Test: `tests/test_store.py`, `tests/test_overrides.py`

**Interfaces:**
- Consumes: `Enrichment` (Task 2).
- Produces:
  - `class MetadataStore` with `__init__(self, db_path: Path)` (creates parent dirs + schema, WAL), `get(self, game_id: str) -> Enrichment | None`, `get_all(self) -> dict[str, Enrichment]`, `status(self, game_id: str) -> str | None`, `upsert(self, enrichment: Enrichment, status: str) -> None`, `mark_failed(self, game_id: str) -> None`, `kv_get(self, key: str) -> str | None`, `kv_set(self, key: str, value: str) -> None`, `close(self) -> None`. Statuses: `pending|done|unmatched|failed`.
  - `load_overrides(path: Path) -> dict[str, dict]` — parses `overrides.toml` (`["steam-12345"]\nigdb_id = 119133\nsgdb_id = 5247`), `{}` when absent/corrupt.

- [ ] **Step 1: Write the failing tests** — `tests/test_store.py`:

```python
from game_sync_service.models import Enrichment
from game_sync_service.store import MetadataStore


def _store(tmp_path):
    return MetadataStore(tmp_path / "data" / "metadata.db")


def test_upsert_and_get_roundtrip(tmp_path):
    store = _store(tmp_path)
    enr = Enrichment(
        game_id="steam-1", igdb_id=11, sgdb_id=22, description="desc",
        genres=["RPG", "Adventure"], release_year=2022, rating=94.5,
        has_cover=True, has_backdrop=True, has_logo=False,
    )
    store.upsert(enr, status="done")
    got = store.get("steam-1")
    assert got == enr
    assert store.status("steam-1") == "done"
    assert store.get_all() == {"steam-1": enr}
    store.close()


def test_get_missing_returns_none(tmp_path):
    store = _store(tmp_path)
    assert store.get("nope") is None
    assert store.status("nope") is None


def test_upsert_overwrites(tmp_path):
    store = _store(tmp_path)
    store.upsert(Enrichment(game_id="g"), status="pending")
    store.upsert(Enrichment(game_id="g", description="now"), status="done")
    assert store.get("g").description == "now"
    assert store.status("g") == "done"


def test_mark_failed(tmp_path):
    store = _store(tmp_path)
    store.upsert(Enrichment(game_id="g"), status="pending")
    store.mark_failed("g")
    assert store.status("g") == "failed"


def test_kv_roundtrip(tmp_path):
    store = _store(tmp_path)
    assert store.kv_get("igdb_token") is None
    store.kv_set("igdb_token", "abc")
    store.kv_set("igdb_token", "def")
    assert store.kv_get("igdb_token") == "def"
```

`tests/test_overrides.py`:

```python
from game_sync_service.overrides import load_overrides

TOML = '''
["steam-12345"]
igdb_id = 119133
sgdb_id = 5247

["gog-99"]
sgdb_id = 1000
'''


def test_parses_overrides(tmp_path):
    p = tmp_path / "overrides.toml"
    p.write_text(TOML)
    ov = load_overrides(p)
    assert ov["steam-12345"] == {"igdb_id": 119133, "sgdb_id": 5247}
    assert ov["gog-99"] == {"sgdb_id": 1000}


def test_absent_or_corrupt_gives_empty(tmp_path):
    assert load_overrides(tmp_path / "absent.toml") == {}
    p = tmp_path / "bad.toml"
    p.write_text("not [ toml")
    assert load_overrides(p) == {}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `uv run pytest tests/test_store.py tests/test_overrides.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/store.py`:

```python
from __future__ import annotations

import json
import sqlite3
import threading
from datetime import UTC, datetime
from pathlib import Path

from game_sync_service.models import Enrichment

_SCHEMA = """
CREATE TABLE IF NOT EXISTS enrichment (
    game_id TEXT PRIMARY KEY,
    igdb_id INTEGER,
    sgdb_id INTEGER,
    description TEXT,
    genres TEXT NOT NULL DEFAULT '[]',
    release_year INTEGER,
    rating REAL,
    has_cover INTEGER NOT NULL DEFAULT 0,
    has_backdrop INTEGER NOT NULL DEFAULT 0,
    has_logo INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'pending',
    updated_at TEXT
);
CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT);
"""

_COLS = (
    "game_id, igdb_id, sgdb_id, description, genres, release_year, rating,"
    " has_cover, has_backdrop, has_logo"
)


def _row_to_enrichment(row: sqlite3.Row) -> Enrichment:
    return Enrichment(
        game_id=row["game_id"],
        igdb_id=row["igdb_id"],
        sgdb_id=row["sgdb_id"],
        description=row["description"],
        genres=json.loads(row["genres"]),
        release_year=row["release_year"],
        rating=row["rating"],
        has_cover=bool(row["has_cover"]),
        has_backdrop=bool(row["has_backdrop"]),
        has_logo=bool(row["has_logo"]),
    )


class MetadataStore:
    def __init__(self, db_path: Path):
        db_path.parent.mkdir(parents=True, exist_ok=True)
        self._conn = sqlite3.connect(db_path, check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        self._lock = threading.Lock()
        with self._lock, self._conn:
            self._conn.execute("PRAGMA journal_mode=WAL")
            self._conn.executescript(_SCHEMA)

    def get(self, game_id: str) -> Enrichment | None:
        with self._lock:
            row = self._conn.execute(
                f"SELECT {_COLS} FROM enrichment WHERE game_id = ?", (game_id,)
            ).fetchone()
        return _row_to_enrichment(row) if row else None

    def get_all(self) -> dict[str, Enrichment]:
        with self._lock:
            rows = self._conn.execute(f"SELECT {_COLS} FROM enrichment").fetchall()
        return {row["game_id"]: _row_to_enrichment(row) for row in rows}

    def status(self, game_id: str) -> str | None:
        with self._lock:
            row = self._conn.execute(
                "SELECT status FROM enrichment WHERE game_id = ?", (game_id,)
            ).fetchone()
        return row["status"] if row else None

    def upsert(self, enrichment: Enrichment, status: str) -> None:
        with self._lock, self._conn:
            self._conn.execute(
                f"""INSERT OR REPLACE INTO enrichment ({_COLS}, status, updated_at)
                    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                (
                    enrichment.game_id, enrichment.igdb_id, enrichment.sgdb_id,
                    enrichment.description, json.dumps(enrichment.genres),
                    enrichment.release_year, enrichment.rating,
                    int(enrichment.has_cover), int(enrichment.has_backdrop),
                    int(enrichment.has_logo), status,
                    datetime.now(tz=UTC).isoformat(),
                ),
            )

    def mark_failed(self, game_id: str) -> None:
        with self._lock, self._conn:
            self._conn.execute(
                "UPDATE enrichment SET status = 'failed' WHERE game_id = ?", (game_id,)
            )

    def kv_get(self, key: str) -> str | None:
        with self._lock:
            row = self._conn.execute("SELECT value FROM kv WHERE key = ?", (key,)).fetchone()
        return row["value"] if row else None

    def kv_set(self, key: str, value: str) -> None:
        with self._lock, self._conn:
            self._conn.execute("INSERT OR REPLACE INTO kv (key, value) VALUES (?, ?)", (key, value))

    def close(self) -> None:
        self._conn.close()
```

`src/game_sync_service/overrides.py`:

```python
from __future__ import annotations

import logging
import tomllib
from pathlib import Path

logger = logging.getLogger(__name__)


def load_overrides(path: Path) -> dict[str, dict]:
    try:
        with open(path, "rb") as f:
            data = tomllib.load(f)
    except FileNotFoundError:
        return {}
    except (OSError, tomllib.TOMLDecodeError):
        logger.warning("Unreadable overrides file: %s", path)
        return {}
    return {k: v for k, v in data.items() if isinstance(v, dict)}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `uv run pytest tests/test_store.py tests/test_overrides.py -v` — expect 7 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: SQLite metadata store and overrides.toml loader"
```

---

### Task 9: IGDB client

**Files:**
- Create: `src/game_sync_service/igdb.py`
- Test: `tests/test_igdb.py`

**Interfaces:**
- Consumes: `MetadataStore` (Task 8) for token kv-caching.
- Produces: `class IGDBClient` with:
  - `__init__(self, client_id: str, client_secret: str, store: MetadataStore, http: httpx.AsyncClient | None = None)` (own client created if None; keep a reference for `aclose`).
  - `async games_by_steam_appids(self, appids: list[str]) -> dict[str, dict]` — `external_games` filtered `where uid = ("<a>","<b>") & external_game_source = 1` (chunked ≤100), then `games` by id; returns appid→game-dict.
  - `async search_games_multi(self, queries: list[tuple[str, int | None]]) -> list[dict | None]` — multiquery `query games "q{i}" {...search...}` in chunks of 10, picking by year (±1) when given, else first.
  - `async game_by_id(self, igdb_id: int) -> dict | None`
  - `async aclose(self)`
  - Module constant `GAME_FIELDS = "name,summary,genres.name,first_release_date,aggregated_rating"`.
  - Token: POST `https://id.twitch.tv/oauth2/token` with `client_id/client_secret/grant_type=client_credentials` params; cache `{token, expires_at}` JSON in kv key `igdb_token`; refresh when <60 s left or on a 401 (once).
  - Throttle: async lock enforcing ≥0.25 s between API calls (4 req/s limit).

- [ ] **Step 1: Write the failing test** — `tests/test_igdb.py`:

```python
import json

import httpx
import pytest
import respx

from game_sync_service.igdb import IGDBClient
from game_sync_service.store import MetadataStore

TOKEN_URL = "https://id.twitch.tv/oauth2/token"
API = "https://api.igdb.com/v4"

ELDEN = {
    "id": 119133, "name": "Elden Ring", "summary": "A vast world…",
    "genres": [{"id": 12, "name": "Role-playing (RPG)"}],
    "first_release_date": 1645747200, "aggregated_rating": 94.5,
}


@pytest.fixture
def store(tmp_path):
    s = MetadataStore(tmp_path / "meta.db")
    yield s
    s.close()


def _mock_token(respx_mock, token="tok1"):
    return respx_mock.post(TOKEN_URL).respond(
        200, json={"access_token": token, "expires_in": 5000000}
    )


@respx.mock
async def test_games_by_steam_appids(store):
    _mock_token(respx.mock)
    ext = respx.post(f"{API}/external_games").respond(
        200, json=[{"id": 1, "uid": "1245620", "game": 119133}]
    )
    games = respx.post(f"{API}/games").respond(200, json=[ELDEN])
    client = IGDBClient("cid", "secret", store)
    result = await client.games_by_steam_appids(["1245620", "404404"])
    assert result == {"1245620": ELDEN}
    assert ext.calls[0].request.headers["Client-ID"] == "cid"
    assert ext.calls[0].request.headers["Authorization"] == "Bearer tok1"
    body = ext.calls[0].request.content.decode()
    assert 'uid = ("1245620","404404")' in body
    assert "external_game_source = 1" in body
    assert "where id = (119133)" in games.calls[0].request.content.decode()
    await client.aclose()


@respx.mock
async def test_token_cached_in_store(store):
    token_route = _mock_token(respx.mock)
    respx.post(f"{API}/games").respond(200, json=[ELDEN])
    client = IGDBClient("cid", "secret", store)
    await client.game_by_id(119133)
    await client.game_by_id(119133)
    assert token_route.call_count == 1
    assert json.loads(store.kv_get("igdb_token"))["token"] == "tok1"
    await client.aclose()


@respx.mock
async def test_expired_token_refreshes_on_401(store):
    _mock_token(respx.mock, token="tok2")
    store.kv_set("igdb_token", json.dumps({"token": "stale", "expires_at": 9999999999}))
    respx.post(f"{API}/games").mock(
        side_effect=[
            httpx.Response(401),
            httpx.Response(200, json=[ELDEN]),
        ]
    )
    client = IGDBClient("cid", "secret", store)
    assert await client.game_by_id(119133) == ELDEN
    await client.aclose()


@respx.mock
async def test_search_games_multi_picks_by_year(store):
    _mock_token(respx.mock)
    other = {"id": 5, "name": "Doom", "first_release_date": 745459200}       # 1993
    doom2016 = {"id": 7, "name": "DOOM", "first_release_date": 1463097600}   # 2016
    respx.post(f"{API}/multiquery").respond(
        200,
        json=[
            {"name": "q0", "result": [other, doom2016]},
            {"name": "q1", "result": []},
        ],
    )
    client = IGDBClient("cid", "secret", store)
    results = await client.search_games_multi([("Doom", 2016), ("Nothing", None)])
    assert results == [doom2016, None]
    await client.aclose()


async def test_game_by_id_returns_none_when_no_match(store):
    with respx.mock:
        _mock_token(respx.mock)
        respx.post(f"{API}/games").respond(200, json=[])
        client = IGDBClient("cid", "secret", store)
        assert await client.game_by_id(1) is None
        await client.aclose()
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_igdb.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/igdb.py`:

```python
from __future__ import annotations

import asyncio
import json
import time
from datetime import UTC, datetime

import httpx

from game_sync_service.store import MetadataStore

TOKEN_URL = "https://id.twitch.tv/oauth2/token"
API = "https://api.igdb.com/v4"
GAME_FIELDS = "name,summary,genres.name,first_release_date,aggregated_rating"
_MIN_INTERVAL = 0.25  # IGDB allows 4 req/s


def _chunks(items: list, size: int):
    for i in range(0, len(items), size):
        yield items[i : i + size]


def _release_year(game: dict) -> int | None:
    ts = game.get("first_release_date")
    return datetime.fromtimestamp(ts, tz=UTC).year if ts else None


def _pick_by_year(candidates: list[dict], year: int | None) -> dict | None:
    if not candidates:
        return None
    if year is not None:
        for game in candidates:
            got = _release_year(game)
            if got is not None and abs(got - year) <= 1:
                return game
    return candidates[0]


class IGDBClient:
    def __init__(
        self,
        client_id: str,
        client_secret: str,
        store: MetadataStore,
        http: httpx.AsyncClient | None = None,
    ):
        self._client_id = client_id
        self._client_secret = client_secret
        self._store = store
        self._http = http or httpx.AsyncClient(timeout=30)
        self._throttle_lock = asyncio.Lock()
        self._last_call = 0.0

    async def aclose(self) -> None:
        await self._http.aclose()

    async def _get_token(self, force: bool = False) -> str:
        if not force:
            cached = self._store.kv_get("igdb_token")
            if cached:
                data = json.loads(cached)
                if data["expires_at"] > time.time() + 60:
                    return data["token"]
        resp = await self._http.post(
            TOKEN_URL,
            params={
                "client_id": self._client_id,
                "client_secret": self._client_secret,
                "grant_type": "client_credentials",
            },
        )
        resp.raise_for_status()
        payload = resp.json()
        self._store.kv_set(
            "igdb_token",
            json.dumps(
                {"token": payload["access_token"], "expires_at": time.time() + payload["expires_in"]}
            ),
        )
        return payload["access_token"]

    async def _wait_turn(self) -> None:
        async with self._throttle_lock:
            wait = self._last_call + _MIN_INTERVAL - time.monotonic()
            if wait > 0:
                await asyncio.sleep(wait)
            self._last_call = time.monotonic()

    async def _post(self, endpoint: str, body: str) -> list[dict]:
        token = await self._get_token()
        for attempt in (1, 2):
            await self._wait_turn()
            resp = await self._http.post(
                f"{API}/{endpoint}",
                content=body,
                headers={"Client-ID": self._client_id, "Authorization": f"Bearer {token}"},
            )
            if resp.status_code == 401 and attempt == 1:
                token = await self._get_token(force=True)
                continue
            if resp.status_code == 429 and attempt == 1:
                await asyncio.sleep(1)
                continue
            resp.raise_for_status()
            return resp.json()
        raise RuntimeError("unreachable")

    async def game_by_id(self, igdb_id: int) -> dict | None:
        rows = await self._post("games", f"fields {GAME_FIELDS}; where id = ({igdb_id});")
        return rows[0] if rows else None

    async def games_by_steam_appids(self, appids: list[str]) -> dict[str, dict]:
        result: dict[str, dict] = {}
        for chunk in _chunks(appids, 100):
            uids = ",".join(f'"{a}"' for a in chunk)
            rows = await self._post(
                "external_games",
                f"fields game,uid; where uid = ({uids}) & external_game_source = 1; limit 500;",
            )
            uid_to_game = {r["uid"]: r["game"] for r in rows if r.get("game")}
            if not uid_to_game:
                continue
            ids = ",".join(str(gid) for gid in sorted(set(uid_to_game.values())))
            games = await self._post(
                "games", f"fields {GAME_FIELDS}; where id = ({ids}); limit 500;"
            )
            by_id = {g["id"]: g for g in games}
            for uid, gid in uid_to_game.items():
                if gid in by_id:
                    result[uid] = by_id[gid]
        return result

    async def search_games_multi(
        self, queries: list[tuple[str, int | None]]
    ) -> list[dict | None]:
        results: list[dict | None] = []
        for chunk in _chunks(queries, 10):
            body = "".join(
                f'query games "q{i}" {{ fields {GAME_FIELDS};'
                f' search "{name.replace(chr(34), "")}"; limit 5; }};\n'
                for i, (name, _year) in enumerate(chunk)
            )
            rows = await self._post("multiquery", body)
            by_name = {r.get("name"): r.get("result", []) for r in rows}
            for i, (_name, year) in enumerate(chunk):
                results.append(_pick_by_year(by_name.get(f"q{i}", []), year))
        return results
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_igdb.py -v` — expect 5 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: IGDB client with cached twitch token, throttle, batch and multiquery"
```

---

### Task 10: SteamGridDB client

**Files:**
- Create: `src/game_sync_service/sgdb.py`
- Test: `tests/test_sgdb.py`

**Interfaces:**
- Consumes: nothing internal (pure httpx).
- Produces: `class SGDBClient` with:
  - `__init__(self, api_key: str, http: httpx.AsyncClient | None = None)`
  - `async game_id_by_steam_appid(self, appid: str) -> int | None` — `GET /games/steam/{appid}`; 404 → None.
  - `async search(self, name: str, year: int | None = None) -> int | None` — `GET /search/autocomplete/{quoted name}`; prefer result whose `release_date` year within ±1 of hint, else first; None when empty.
  - `async best_hero(self, game_id: int) -> str | None` — `GET /heroes/game/{id}`, first result's `url`.
  - `async best_logo(self, game_id: int) -> str | None` — `GET /logos/game/{id}`.
  - `async best_grid(self, game_id: int) -> str | None` — `GET /grids/game/{id}?dimensions=600x900`.
  - `async download(self, url: str, dest: Path) -> None` — streams to `dest` via `.part` temp + `os.replace`; no Authorization header on CDN downloads.
  - `async aclose(self)`
  - All API calls send `Authorization: Bearer {api_key}`; responses are `{"success": true, "data": …}`.

- [ ] **Step 1: Write the failing test** — `tests/test_sgdb.py`:

```python
import httpx
import respx

from game_sync_service.sgdb import SGDBClient

API = "https://www.steamgriddb.com/api/v2"


@respx.mock
async def test_game_id_by_steam_appid():
    route = respx.get(f"{API}/games/steam/1245620").respond(
        200, json={"success": True, "data": {"id": 5247, "name": "Elden Ring"}}
    )
    client = SGDBClient("key123")
    assert await client.game_id_by_steam_appid("1245620") == 5247
    assert route.calls[0].request.headers["Authorization"] == "Bearer key123"
    await client.aclose()


@respx.mock
async def test_missing_appid_returns_none():
    respx.get(f"{API}/games/steam/404404").respond(404, json={"success": False})
    client = SGDBClient("key123")
    assert await client.game_id_by_steam_appid("404404") is None
    await client.aclose()


@respx.mock
async def test_search_prefers_year_match():
    respx.get(f"{API}/search/autocomplete/Doom").respond(
        200,
        json={"success": True, "data": [
            {"id": 1, "name": "Doom", "release_date": 745459200},      # 1993
            {"id": 2, "name": "DOOM", "release_date": 1463097600},     # 2016
        ]},
    )
    client = SGDBClient("key123")
    assert await client.search("Doom", year=2016) == 2
    assert await client.search("Doom") == 1
    await client.aclose()


@respx.mock
async def test_art_pickers_take_first_url():
    respx.get(f"{API}/heroes/game/5247").respond(
        200, json={"success": True, "data": [{"url": "https://cdn/h.jpg"}, {"url": "x"}]}
    )
    respx.get(f"{API}/logos/game/5247").respond(200, json={"success": True, "data": []})
    respx.get(f"{API}/grids/game/5247", params={"dimensions": "600x900"}).respond(
        200, json={"success": True, "data": [{"url": "https://cdn/g.png"}]}
    )
    client = SGDBClient("key123")
    assert await client.best_hero(5247) == "https://cdn/h.jpg"
    assert await client.best_logo(5247) is None
    assert await client.best_grid(5247) == "https://cdn/g.png"
    await client.aclose()


@respx.mock
async def test_download_writes_atomically(tmp_path):
    respx.get("https://cdn/h.jpg").mock(
        return_value=httpx.Response(200, content=b"JPEGDATA")
    )
    client = SGDBClient("key123")
    dest = tmp_path / "art" / "steam-1.jpg"
    await client.download("https://cdn/h.jpg", dest)
    assert dest.read_bytes() == b"JPEGDATA"
    assert not list(tmp_path.glob("**/*.part"))
    await client.aclose()
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_sgdb.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/sgdb.py`:

```python
from __future__ import annotations

import os
from datetime import UTC, datetime
from pathlib import Path
from urllib.parse import quote

import httpx

API = "https://www.steamgriddb.com/api/v2"


class SGDBClient:
    def __init__(self, api_key: str, http: httpx.AsyncClient | None = None):
        self._http = http or httpx.AsyncClient(timeout=30, follow_redirects=True)
        self._headers = {"Authorization": f"Bearer {api_key}"}

    async def aclose(self) -> None:
        await self._http.aclose()

    async def _get_data(self, path: str, **params):
        resp = await self._http.get(f"{API}{path}", headers=self._headers, params=params)
        if resp.status_code == 404:
            return None
        resp.raise_for_status()
        payload = resp.json()
        return payload.get("data") if payload.get("success") else None

    async def game_id_by_steam_appid(self, appid: str) -> int | None:
        data = await self._get_data(f"/games/steam/{appid}")
        return data["id"] if data else None

    async def search(self, name: str, year: int | None = None) -> int | None:
        data = await self._get_data(f"/search/autocomplete/{quote(name)}")
        if not data:
            return None
        if year is not None:
            for entry in data:
                ts = entry.get("release_date")
                if ts and abs(datetime.fromtimestamp(ts, tz=UTC).year - year) <= 1:
                    return entry["id"]
        return data[0]["id"]

    async def _first_url(self, path: str, **params) -> str | None:
        data = await self._get_data(path, **params)
        return data[0]["url"] if data else None

    async def best_hero(self, game_id: int) -> str | None:
        return await self._first_url(f"/heroes/game/{game_id}")

    async def best_logo(self, game_id: int) -> str | None:
        return await self._first_url(f"/logos/game/{game_id}")

    async def best_grid(self, game_id: int) -> str | None:
        return await self._first_url(f"/grids/game/{game_id}", dimensions="600x900")

    async def download(self, url: str, dest: Path) -> None:
        dest.parent.mkdir(parents=True, exist_ok=True)
        tmp = dest.with_suffix(dest.suffix + ".part")
        try:
            async with self._http.stream("GET", url) as resp:
                resp.raise_for_status()
                with open(tmp, "wb") as f:
                    async for chunk in resp.aiter_bytes():
                        f.write(chunk)
            os.replace(tmp, dest)
        except BaseException:
            tmp.unlink(missing_ok=True)
            raise
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_sgdb.py -v` — expect 5 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: SteamGridDB client with art pickers and atomic downloads"
```

---

### Task 11: Enrichment pipeline

**Files:**
- Create: `src/game_sync_service/pipeline.py`
- Test: `tests/test_pipeline.py`

**Interfaces:**
- Consumes: `Config`, `Game`, `Enrichment`, `MetadataStore`, `load_overrides`, `IGDBClient`, `SGDBClient`.
- Produces: `class EnrichmentPipeline` with:
  - `__init__(self, config: Config, store: MetadataStore, igdb: IGDBClient | None, sgdb: SGDBClient | None)` — clients are None when the respective keys are missing.
  - `async enrich_library(self, games: list[Game]) -> None` — the only public entrypoint; called as a background task after each scan. Never raises (per-game failures are logged + `mark_failed`).
- Behavior:
  - A game needs enrichment when its store status is `None`, `pending`, or `failed` — or when `overrides.toml` (at `{data_dir}/overrides.toml`, re-read on every call) specifies an `igdb_id`/`sgdb_id` different from the stored row.
  - IGDB text pass (batched): steam games with `service_appid` → `games_by_steam_appids`; all others → `search_games_multi([(name, release_year_hint)])`. Games with an `igdb_id` override use `game_by_id` instead.
  - SGDB art per game: sgdb id from override → by steam appid → name search (with year hint). Hero → `{cover_cache_dir}/backdrops/{id}.jpg`; logo → `{cover_cache_dir}/logos/{id}.png`; cover: if `config.lutris_coverart_dir` contains `{slug}.jpg`, copy it, else grid 600×900 → `{cover_cache_dir}/{id}.jpg`. Existing files on disk are not re-downloaded.
  - Persist one `Enrichment` row per game: status `done` when either source matched, `unmatched` when both missed, `failed` on exception.

- [ ] **Step 1: Write the failing test** — `tests/test_pipeline.py`:

```python
from unittest.mock import AsyncMock

import pytest

from game_sync_service.models import Enrichment, Game
from game_sync_service.pipeline import EnrichmentPipeline
from game_sync_service.store import MetadataStore

ELDEN_IGDB = {
    "id": 119133, "name": "Elden Ring", "summary": "A vast world…",
    "genres": [{"name": "Role-playing (RPG)"}],
    "first_release_date": 1645747200, "aggregated_rating": 94.5,
}


def _steam_game(**kw):
    base = dict(id="steam-1245620", name="Elden Ring", source="steam", platform="linux",
                state="installed", slug="elden-ring", service_appid="1245620")
    base.update(kw)
    return Game(**base)


@pytest.fixture
def store(tmp_path):
    s = MetadataStore(tmp_path / "data" / "metadata.db")
    yield s
    s.close()


def _mock_igdb(**overrides):
    igdb = AsyncMock()
    igdb.games_by_steam_appids.return_value = {"1245620": ELDEN_IGDB}
    igdb.search_games_multi.return_value = []
    igdb.game_by_id.return_value = None
    for k, v in overrides.items():
        getattr(igdb, k).return_value = v
    return igdb


def _mock_sgdb(config):
    sgdb = AsyncMock()
    sgdb.game_id_by_steam_appid.return_value = 5247
    sgdb.search.return_value = None
    sgdb.best_hero.return_value = "https://cdn/hero.jpg"
    sgdb.best_logo.return_value = "https://cdn/logo.png"
    sgdb.best_grid.return_value = "https://cdn/grid.png"

    async def _download(url, dest):
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(b"IMG:" + url.encode())

    sgdb.download.side_effect = _download
    return sgdb


async def test_full_enrichment_flow(config_factory, store):
    cfg = config_factory()
    pipeline = EnrichmentPipeline(cfg, store, _mock_igdb(), _mock_sgdb(cfg))
    await pipeline.enrich_library([_steam_game()])

    enr = store.get("steam-1245620")
    assert enr.igdb_id == 119133
    assert enr.description == "A vast world…"
    assert enr.genres == ["Role-playing (RPG)"]
    assert enr.release_year == 2022
    assert enr.rating == 94.5
    assert enr.sgdb_id == 5247
    assert enr.has_cover and enr.has_backdrop and enr.has_logo
    assert (cfg.cover_cache_dir / "steam-1245620.jpg").exists()
    assert (cfg.cover_cache_dir / "backdrops" / "steam-1245620.jpg").exists()
    assert (cfg.cover_cache_dir / "logos" / "steam-1245620.png").exists()
    assert store.status("steam-1245620") == "done"


async def test_done_games_are_skipped(config_factory, store):
    cfg = config_factory()
    igdb = _mock_igdb()
    store.upsert(Enrichment(game_id="steam-1245620", igdb_id=119133), status="done")
    pipeline = EnrichmentPipeline(cfg, store, igdb, _mock_sgdb(cfg))
    await pipeline.enrich_library([_steam_game()])
    igdb.games_by_steam_appids.assert_not_called()


async def test_no_match_marks_unmatched(config_factory, store):
    cfg = config_factory()
    igdb = _mock_igdb(games_by_steam_appids={})
    sgdb = _mock_sgdb(cfg)
    sgdb.game_id_by_steam_appid.return_value = None
    sgdb.search.return_value = None
    pipeline = EnrichmentPipeline(cfg, store, igdb, sgdb)
    await pipeline.enrich_library([_steam_game()])
    assert store.status("steam-1245620") == "unmatched"


async def test_name_search_used_for_non_steam(config_factory, store):
    cfg = config_factory()
    igdb = _mock_igdb(search_games_multi=[ELDEN_IGDB])
    pipeline = EnrichmentPipeline(cfg, store, igdb, _mock_sgdb(cfg))
    game = _steam_game(id="gog-99", source="gog", service_appid=None, release_year_hint=2022)
    await pipeline.enrich_library([game])
    igdb.search_games_multi.assert_awaited_once_with([("Elden Ring", 2022)])
    assert store.get("gog-99").igdb_id == 119133


async def test_override_forces_reenrich_with_given_ids(config_factory, store):
    cfg = config_factory()
    (cfg.data_dir / "overrides.toml").write_text(
        '["steam-1245620"]\nigdb_id = 42\nsgdb_id = 77\n'
    )
    store.upsert(Enrichment(game_id="steam-1245620", igdb_id=119133), status="done")
    other = dict(ELDEN_IGDB, id=42, name="Override Game")
    igdb = _mock_igdb(game_by_id=other)
    sgdb = _mock_sgdb(cfg)
    pipeline = EnrichmentPipeline(cfg, store, igdb, sgdb)
    await pipeline.enrich_library([_steam_game()])
    enr = store.get("steam-1245620")
    assert enr.igdb_id == 42
    assert enr.sgdb_id == 77
    igdb.game_by_id.assert_awaited_once_with(42)
    sgdb.best_hero.assert_awaited_once_with(77)


async def test_lutris_coverart_preferred_over_grid(config_factory, store, tmp_path):
    coverart = tmp_path / "coverart"
    coverart.mkdir()
    (coverart / "elden-ring.jpg").write_bytes(b"LUTRIS-ART")
    cfg = config_factory(lutris_coverart_dir=coverart)
    sgdb = _mock_sgdb(cfg)
    pipeline = EnrichmentPipeline(cfg, store, _mock_igdb(), sgdb)
    await pipeline.enrich_library([_steam_game()])
    assert (cfg.cover_cache_dir / "steam-1245620.jpg").read_bytes() == b"LUTRIS-ART"
    sgdb.best_grid.assert_not_called()


async def test_per_game_failure_is_contained(config_factory, store):
    cfg = config_factory()
    sgdb = _mock_sgdb(cfg)
    sgdb.best_hero.side_effect = RuntimeError("boom")
    pipeline = EnrichmentPipeline(cfg, store, _mock_igdb(), sgdb)
    games = [_steam_game(), _steam_game(id="steam-2", name="Other", service_appid="2")]
    await pipeline.enrich_library(games)  # must not raise
    assert store.status("steam-1245620") == "failed"
    assert store.status("steam-2") == "failed"


async def test_enrichment_disabled_without_clients(config_factory, store):
    pipeline = EnrichmentPipeline(config_factory(), store, None, None)
    await pipeline.enrich_library([_steam_game()])
    assert store.status("steam-1245620") == "unmatched"
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_pipeline.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/pipeline.py`:

```python
from __future__ import annotations

import logging
import shutil
from datetime import UTC, datetime

from game_sync_service.config import Config
from game_sync_service.igdb import IGDBClient
from game_sync_service.models import Enrichment, Game
from game_sync_service.overrides import load_overrides
from game_sync_service.sgdb import SGDBClient
from game_sync_service.store import MetadataStore

logger = logging.getLogger(__name__)

_RETRYABLE = (None, "pending", "failed")


class EnrichmentPipeline:
    def __init__(
        self,
        config: Config,
        store: MetadataStore,
        igdb: IGDBClient | None,
        sgdb: SGDBClient | None,
    ):
        self._config = config
        self._store = store
        self._igdb = igdb
        self._sgdb = sgdb

    def _needs_enrichment(self, game: Game, overrides: dict[str, dict]) -> bool:
        status = self._store.status(game.id)
        if status in _RETRYABLE:
            return True
        override = overrides.get(game.id)
        if override:
            row = self._store.get(game.id)
            if override.get("igdb_id") and override["igdb_id"] != row.igdb_id:
                return True
            if override.get("sgdb_id") and override["sgdb_id"] != row.sgdb_id:
                return True
        return False

    async def enrich_library(self, games: list[Game]) -> None:
        overrides = load_overrides(self._config.data_dir / "overrides.toml")
        pending = [g for g in games if self._needs_enrichment(g, overrides)]
        if not pending:
            return
        logger.info("Enriching %d game(s)", len(pending))
        igdb_matches = await self._igdb_text_pass(pending, overrides)
        for game in pending:
            try:
                await self._enrich_one(game, igdb_matches.get(game.id), overrides.get(game.id, {}))
            except Exception:
                logger.exception("Enrichment failed for %s", game.id)
                self._store.mark_failed(game.id)

    async def _igdb_text_pass(
        self, games: list[Game], overrides: dict[str, dict]
    ) -> dict[str, dict]:
        if self._igdb is None:
            return {}
        matches: dict[str, dict] = {}
        by_appid: list[Game] = []
        by_search: list[Game] = []
        try:
            for game in games:
                override_id = overrides.get(game.id, {}).get("igdb_id")
                if override_id:
                    found = await self._igdb.game_by_id(override_id)
                    if found:
                        matches[game.id] = found
                elif game.source == "steam" and game.service_appid:
                    by_appid.append(game)
                else:
                    by_search.append(game)
            if by_appid:
                found_by_appid = await self._igdb.games_by_steam_appids(
                    [g.service_appid for g in by_appid]
                )
                for game in by_appid:
                    if game.service_appid in found_by_appid:
                        matches[game.id] = found_by_appid[game.service_appid]
            if by_search:
                results = await self._igdb.search_games_multi(
                    [(g.name, g.release_year_hint) for g in by_search]
                )
                for game, result in zip(by_search, results):
                    if result:
                        matches[game.id] = result
        except Exception:
            logger.exception("IGDB text pass failed; continuing without text facts")
        return matches

    async def _match_sgdb(self, game: Game, override: dict) -> int | None:
        if override.get("sgdb_id"):
            return override["sgdb_id"]
        if game.source == "steam" and game.service_appid:
            found = await self._sgdb.game_id_by_steam_appid(game.service_appid)
            if found:
                return found
        return await self._sgdb.search(game.name, year=game.release_year_hint)

    async def _enrich_one(self, game: Game, igdb_game: dict | None, override: dict) -> None:
        enr = Enrichment(game_id=game.id)
        if igdb_game:
            enr.igdb_id = igdb_game["id"]
            enr.description = igdb_game.get("summary")
            enr.genres = [g["name"] for g in igdb_game.get("genres", [])]
            ts = igdb_game.get("first_release_date")
            enr.release_year = datetime.fromtimestamp(ts, tz=UTC).year if ts else None
            enr.rating = igdb_game.get("aggregated_rating")

        art_root = self._config.cover_cache_dir
        cover = art_root / f"{game.id}.jpg"
        backdrop = art_root / "backdrops" / f"{game.id}.jpg"
        logo = art_root / "logos" / f"{game.id}.png"

        lutris_cover = self._lutris_cover(game)
        if lutris_cover and not cover.exists():
            cover.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(lutris_cover, cover)

        if self._sgdb is not None:
            sgdb_id = await self._match_sgdb(game, override)
            if sgdb_id:
                enr.sgdb_id = sgdb_id
                if not backdrop.exists():
                    url = await self._sgdb.best_hero(sgdb_id)
                    if url:
                        await self._sgdb.download(url, backdrop)
                if not logo.exists():
                    url = await self._sgdb.best_logo(sgdb_id)
                    if url:
                        await self._sgdb.download(url, logo)
                if not cover.exists():
                    url = await self._sgdb.best_grid(sgdb_id)
                    if url:
                        await self._sgdb.download(url, cover)

        enr.has_cover = cover.exists()
        enr.has_backdrop = backdrop.exists()
        enr.has_logo = logo.exists()
        status = "done" if (enr.igdb_id or enr.sgdb_id) else "unmatched"
        self._store.upsert(enr, status=status)

    def _lutris_cover(self, game: Game):
        coverart_dir = self._config.lutris_coverart_dir
        if coverart_dir is None or not game.slug:
            return None
        candidate = coverart_dir / f"{game.slug}.jpg"
        return candidate if candidate.exists() else None
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_pipeline.py -v` — expect 8 PASS. Also run the whole suite: `uv run pytest` — all green.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: background enrichment pipeline (IGDB text, SGDB art, overrides)"
```

---

### Task 12: FastAPI app + contract test

**Files:**
- Create: `src/game_sync_service/api.py`
- Test: `tests/test_api.py`, `tests/test_contract.py`

**Interfaces:**
- Consumes: `Config`, `Library` (Task 6), `MetadataStore` (Task 8), `serialize_game` (Task 2).
- Produces: `create_app(config: Config, library: Library, store: MetadataStore) -> FastAPI` — `GET /games` returns `{"vm_hostname": config.hostname, "games": [serialize_game(g, enrichments.get(g.id)) …]}` from the in-memory snapshot + store only (no network); static mounts `/covers` → `cover_cache_dir`, `/backdrops` → `cover_cache_dir/backdrops`, `/logos` → `cover_cache_dir/logos` (dirs created if missing). Task 13's `main.py` attaches scanning/watching around this app.

- [ ] **Step 1: Write the failing test** — `tests/test_api.py`:

```python
import httpx

from game_sync_service.api import create_app
from game_sync_service.library import Library
from game_sync_service.models import Enrichment
from game_sync_service.store import MetadataStore

ELDEN = dict(
    id=1, name="Elden Ring", slug="elden-ring", runner="steam", platform="Linux",
    installed=1, installed_at=100, service="steam", service_id="1245620",
)


async def _client(app):
    transport = httpx.ASGITransport(app=app)
    return httpx.AsyncClient(transport=transport, base_url="http://gs")


async def test_games_serves_snapshot_with_enrichment(pga_db_factory, config_factory, tmp_path):
    cfg = config_factory(lutris_db_path=pga_db_factory([ELDEN]))
    store = MetadataStore(cfg.data_dir / "metadata.db")
    store.upsert(
        Enrichment(game_id="steam-1245620", description="A vast world…", genres=["RPG"],
                   release_year=2022, rating=94.5, has_backdrop=True),
        status="done",
    )
    library = Library(cfg)
    library.scan()
    app = create_app(cfg, library, store)
    async with await _client(app) as client:
        resp = await client.get("/games")
    assert resp.status_code == 200
    data = resp.json()
    assert data["vm_hostname"] == "gaming-test"
    game = data["games"][0]
    assert game["id"] == "steam-1245620"
    assert game["description"] == "A vast world…"
    assert game["backdrop_url"] == "/backdrops/steam-1245620.jpg"
    assert game["cover_url"] is None
    store.close()


async def test_static_art_served(pga_db_factory, config_factory):
    cfg = config_factory(lutris_db_path=pga_db_factory([ELDEN]))
    (cfg.cover_cache_dir / "backdrops").mkdir(parents=True, exist_ok=True)
    (cfg.cover_cache_dir / "steam-1245620.jpg").write_bytes(b"COVER")
    (cfg.cover_cache_dir / "backdrops" / "steam-1245620.jpg").write_bytes(b"HERO")
    store = MetadataStore(cfg.data_dir / "metadata.db")
    library = Library(cfg)
    app = create_app(cfg, library, store)
    async with await _client(app) as client:
        assert (await client.get("/covers/steam-1245620.jpg")).content == b"COVER"
        assert (await client.get("/backdrops/steam-1245620.jpg")).content == b"HERO"
        assert (await client.get("/logos/nope.png")).status_code == 404
    store.close()


async def test_empty_library_is_valid(config_factory, tmp_path):
    cfg = config_factory(lutris_db_path=tmp_path / "absent.db")
    store = MetadataStore(cfg.data_dir / "metadata.db")
    library = Library(cfg)
    library.scan()
    app = create_app(cfg, library, store)
    async with await _client(app) as client:
        resp = await client.get("/games")
    assert resp.json() == {"vm_hostname": "gaming-test", "games": []}
    store.close()
```

`tests/test_contract.py` — the home-player fixture below is copied **verbatim** from `~/Repos/home-player/backend/tests/providers/test_gamesync.py::GAMES_RESPONSE`; if that file changes, re-copy it:

```python
"""Contract test: home-player's GAMES_RESPONSE fixture must stay a valid
subset of a real serialized /games response."""

import json

import httpx

from game_sync_service.api import create_app
from game_sync_service.library import Library
from game_sync_service.store import MetadataStore

GAMES_RESPONSE = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
        },
    ],
}

LUTRIS_ROWS = [
    dict(id=1, name="Elden Ring", slug="elden-ring", runner="steam", platform="Linux",
         installed=1, installed_at=100, service="steam", service_id="12345"),
    dict(id=2, name="Fortnite", slug="fortnite", runner="wine", platform="Windows",
         installed=0, service="egs", service_id="67890"),
]

PROFILES = {
    "profiles": {"steam:12345": {"recommended_profile": "Q-12C"}},
    "defaults": {"unknown_game": "Q-8C"},
}


def assert_shape_subset(expected, actual, path="$"):
    """Every key/shape in expected must exist in actual with a compatible type."""
    if isinstance(expected, dict):
        assert isinstance(actual, dict), f"{path}: expected object"
        for key, value in expected.items():
            assert key in actual, f"{path}.{key} missing from real response"
            assert_shape_subset(value, actual[key], f"{path}.{key}")
    elif isinstance(expected, list):
        assert isinstance(actual, list), f"{path}: expected array"
        assert len(actual) >= len(expected), f"{path}: fewer items than fixture"
        for i, item in enumerate(expected):
            assert_shape_subset(item, actual[i], f"{path}[{i}]")
    elif expected is None:
        pass  # null in fixture — any value acceptable
    else:
        assert actual is not None and isinstance(actual, type(expected)), (
            f"{path}: fixture has {type(expected).__name__}, real has {type(actual).__name__}"
        )


async def test_home_player_fixture_is_subset_of_real_response(
    pga_db_factory, config_factory
):
    cfg = config_factory(hostname="gaming-01", lutris_db_path=pga_db_factory(LUTRIS_ROWS))
    cfg.game_profiles_path.write_text(json.dumps(PROFILES))
    # covers on disk so cover_url is a real string like the fixture's
    from game_sync_service.models import Enrichment

    store = MetadataStore(cfg.data_dir / "metadata.db")
    for gid in ("steam-12345", "epic-67890"):
        (cfg.cover_cache_dir / f"{gid}.jpg").write_bytes(b"x")
        store.upsert(Enrichment(game_id=gid, sgdb_id=1, has_cover=True), status="done")

    library = Library(cfg)
    library.scan()
    app = create_app(cfg, library, store)
    transport = httpx.ASGITransport(app=app)
    async with httpx.AsyncClient(transport=transport, base_url="http://gs") as client:
        real = (await client.get("/games")).json()

    # fixture order: installed steam game first — matches installed_at-desc ordering
    assert_shape_subset(GAMES_RESPONSE, real)
    store.close()
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `uv run pytest tests/test_api.py tests/test_contract.py -v` — expect `ModuleNotFoundError: No module named 'game_sync_service.api'`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/api.py`:

```python
from __future__ import annotations

from fastapi import FastAPI
from fastapi.staticfiles import StaticFiles

from game_sync_service.config import Config
from game_sync_service.library import Library
from game_sync_service.models import serialize_game
from game_sync_service.store import MetadataStore


def create_app(config: Config, library: Library, store: MetadataStore) -> FastAPI:
    app = FastAPI(title="game-sync-service")

    @app.get("/games")
    async def games() -> dict:
        enrichments = store.get_all()
        return {
            "vm_hostname": config.hostname,
            "games": [
                serialize_game(game, enrichments.get(game.id))
                for game in library.snapshot()
            ],
        }

    art_root = config.cover_cache_dir
    for mount, directory in (
        ("/backdrops", art_root / "backdrops"),
        ("/logos", art_root / "logos"),
        ("/covers", art_root),
    ):
        directory.mkdir(parents=True, exist_ok=True)
        app.mount(mount, StaticFiles(directory=directory), name=mount.strip("/"))

    return app
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `uv run pytest tests/test_api.py tests/test_contract.py -v` — expect 4 PASS.

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: /games API with static art mounts and home-player contract test"
```

---

### Task 13: Watcher + main entrypoint wiring

**Files:**
- Create: `src/game_sync_service/watcher.py`, `src/game_sync_service/main.py`, `README.md`
- Test: `tests/test_watcher.py`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `class DbWatcher` with `__init__(self, db_path: Path, callback: Callable[[], None], debounce: float = 1.0)`, `start()`, `stop()`. Watches the db's parent directory via watchdog; any created/modified/moved event whose path starts with `str(db_path)` (covers `pga.db`, `pga.db-wal`, `pga.db-journal`) resets a `threading.Timer(debounce, callback)`. `callback` fires on the timer thread.
  - `main() -> None` console entrypoint: `argparse` with required `--config`; builds config/store/library/clients/pipeline/app; a FastAPI lifespan does the initial rescan + starts the watcher, shutdown stops the watcher and closes clients/store; `uvicorn.run(app, host="0.0.0.0", port=config.port)`.
  - Internal `_rescan(...)` coroutine: `library.scan()` and `sync_sunshine_apps` via `asyncio.to_thread`, then `asyncio.create_task(pipeline.enrich_library(games))`. The watcher callback schedules `_rescan` onto the loop with `asyncio.run_coroutine_threadsafe`.

- [ ] **Step 1: Write the failing test** — `tests/test_watcher.py`:

```python
import time

from game_sync_service.watcher import DbWatcher


def test_debounced_callback_fires_once_for_burst(tmp_path):
    db = tmp_path / "pga.db"
    db.write_text("initial")
    calls = []
    watcher = DbWatcher(db, lambda: calls.append(time.monotonic()), debounce=0.2)
    watcher.start()
    try:
        for i in range(5):
            db.write_text(f"change-{i}")
            (tmp_path / "pga.db-wal").write_text(f"wal-{i}")
            time.sleep(0.05)
        deadline = time.monotonic() + 3
        while not calls and time.monotonic() < deadline:
            time.sleep(0.05)
        time.sleep(0.4)  # ensure no extra late firings
        assert len(calls) == 1
    finally:
        watcher.stop()


def test_unrelated_files_do_not_trigger(tmp_path):
    db = tmp_path / "pga.db"
    db.write_text("initial")
    calls = []
    watcher = DbWatcher(db, lambda: calls.append(1), debounce=0.1)
    watcher.start()
    try:
        (tmp_path / "other.txt").write_text("noise")
        time.sleep(0.5)
        assert calls == []
    finally:
        watcher.stop()


def test_stop_cancels_pending_timer(tmp_path):
    db = tmp_path / "pga.db"
    db.write_text("initial")
    calls = []
    watcher = DbWatcher(db, lambda: calls.append(1), debounce=0.3)
    watcher.start()
    db.write_text("change")
    time.sleep(0.05)
    watcher.stop()
    time.sleep(0.5)
    assert calls == []
```

- [ ] **Step 2: Run test to verify it fails**

Run: `uv run pytest tests/test_watcher.py -v` — expect `ModuleNotFoundError`.

- [ ] **Step 3: Write minimal implementation** — `src/game_sync_service/watcher.py`:

```python
from __future__ import annotations

import threading
from collections.abc import Callable
from pathlib import Path

from watchdog.events import FileSystemEvent, FileSystemEventHandler
from watchdog.observers import Observer


class _Handler(FileSystemEventHandler):
    def __init__(self, prefix: str, on_hit: Callable[[], None]):
        self._prefix = prefix
        self._on_hit = on_hit

    def on_any_event(self, event: FileSystemEvent) -> None:
        if event.is_directory:
            return
        paths = [event.src_path, getattr(event, "dest_path", "") or ""]
        if any(str(p).startswith(self._prefix) for p in paths):
            self._on_hit()


class DbWatcher:
    def __init__(self, db_path: Path, callback: Callable[[], None], debounce: float = 1.0):
        self._db_path = db_path
        self._callback = callback
        self._debounce = debounce
        self._observer = Observer()
        self._timer: threading.Timer | None = None
        self._lock = threading.Lock()
        self._stopped = False

    def _schedule(self) -> None:
        with self._lock:
            if self._stopped:
                return
            if self._timer is not None:
                self._timer.cancel()
            self._timer = threading.Timer(self._debounce, self._callback)
            self._timer.daemon = True
            self._timer.start()

    def start(self) -> None:
        handler = _Handler(str(self._db_path), self._schedule)
        self._observer.schedule(handler, str(self._db_path.parent))
        self._observer.start()

    def stop(self) -> None:
        with self._lock:
            self._stopped = True
            if self._timer is not None:
                self._timer.cancel()
        self._observer.stop()
        self._observer.join(timeout=5)
```

- [ ] **Step 4: Run test to verify it passes**

Run: `uv run pytest tests/test_watcher.py -v` — expect 3 PASS.

- [ ] **Step 5: Write the entrypoint** — `src/game_sync_service/main.py` (wiring; covered by the live verify in Task 15 rather than unit tests):

```python
from __future__ import annotations

import argparse
import asyncio
import contextlib
import logging

import uvicorn

from game_sync_service.api import create_app
from game_sync_service.config import Config, load_config
from game_sync_service.igdb import IGDBClient
from game_sync_service.library import Library
from game_sync_service.pipeline import EnrichmentPipeline
from game_sync_service.sgdb import SGDBClient
from game_sync_service.store import MetadataStore
from game_sync_service.sunshine import sync_sunshine_apps
from game_sync_service.watcher import DbWatcher

logger = logging.getLogger(__name__)


def build_app(config: Config):
    store = MetadataStore(config.data_dir / "metadata.db")
    library = Library(config)
    igdb = (
        IGDBClient(config.igdb_client_id, config.igdb_client_secret, store)
        if config.igdb_enabled
        else None
    )
    sgdb = SGDBClient(config.steamgriddb_api_key) if config.sgdb_enabled else None
    pipeline = EnrichmentPipeline(config, store, igdb, sgdb)

    async def rescan() -> None:
        games = await asyncio.to_thread(library.scan)
        logger.info("Scanned %d game(s)", len(games))
        try:
            await asyncio.to_thread(sync_sunshine_apps, games, config)
        except Exception:
            logger.exception("Sunshine sync failed")
        asyncio.create_task(pipeline.enrich_library(games))

    @contextlib.asynccontextmanager
    async def lifespan(app):
        loop = asyncio.get_running_loop()
        await rescan()
        watcher = DbWatcher(
            config.lutris_db_path,
            lambda: asyncio.run_coroutine_threadsafe(rescan(), loop),
        )
        if config.lutris_db_path.parent.is_dir():
            watcher.start()
            started = True
        else:
            logger.warning("Lutris db dir missing, watcher disabled")
            started = False
        yield
        if started:
            watcher.stop()
        for client in (igdb, sgdb):
            if client:
                await client.aclose()
        store.close()

    app = create_app(config, library, store)
    app.router.lifespan_context = lifespan
    return app


def main() -> None:
    parser = argparse.ArgumentParser(prog="game-sync-service")
    parser.add_argument("--config", required=True, help="Path to game-sync.conf")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    config = load_config(args.config)
    uvicorn.run(build_app(config), host="0.0.0.0", port=config.port)


if __name__ == "__main__":
    main()
```

- [ ] **Step 6: Write README.md** (short): what the service does, config reference (all INI keys incl. `[metadata]`), art URL layout, the Sunshine-doesn't-watch-apps.json finding + `reload_cmd`, overrides.toml example, dev commands (`uv sync`, `uv run pytest`, `uv run game-sync-service --config …`).

- [ ] **Step 7: Verify packaging end-to-end**

```bash
uv run pytest                                   # whole suite green
uv build                                        # wheel + sdist build
uv run game-sync-service --help                 # console script resolves
```

Expected: all tests pass, `dist/game_sync_service-0.1.0-py3-none-any.whl` exists, help text prints.

- [ ] **Step 8: Commit**

```bash
git add -A && git commit -m "feat: pga.db watcher, service entrypoint, README"
```

---

### Task 14: Terranse role extension (branch `feat/game-sync-metadata`)

**Files:**
- Modify: `~/Repos/terranse/ansible/roles/gaming/templates/game-sync.conf.j2`
- Modify: `~/Repos/terranse/ansible/roles/gaming/defaults/main.yaml`

**Interfaces:**
- Consumes: the INI contract from Task 1 (`[metadata]` keys, `[lutris] coverart_dir`, `[sunshine] reload_cmd`, `[storage] data_dir`).

- [ ] **Step 1: Create branch**

```bash
cd ~/Repos/terranse && git status --short   # must be clean before branching
git checkout -b feat/game-sync-metadata
```

If the working tree is dirty, STOP and ask Daniele.

- [ ] **Step 2: Extend `game-sync.conf.j2`** — append/adjust (keep existing sections intact):

In `[lutris]` add:

```jinja
# Lutris cover art cache (preferred cover source before SteamGridDB)
coverart_dir = {{ _lutris_cache_dir | default('/home/' + gaming_user + '/.var/app/net.lutris.Lutris/cache/lutris') }}/coverart
```

First check whether a `_lutris_cache_dir` (or similar) var already exists next to `_lutris_data_dir` (grep the role); if only `_lutris_data_dir` exists, derive the flatpak/apt split the same way that var is set and reuse the pattern rather than inventing a new one.

In `[sunshine]` add:

```jinja
# Sunshine (v2026.x) does not watch apps.json; run this after changes.
# Left empty by default: restarting sunshine kills active Moonlight streams.
reload_cmd =
```

In `[storage]` add:

```jinja
# Metadata db, sunshine sidecar, overrides.toml live here
data_dir = /var/lib/game-sync
```

Append new section:

```jinja
[metadata]
# IGDB via Twitch client-credentials; SteamGridDB static bearer key.
# Empty values disable enrichment.
igdb_client_id = {{ igdb_client_id }}
igdb_client_secret = {{ igdb_client_secret }}
steamgriddb_api_key = {{ steamgriddb_api_key }}
```

- [ ] **Step 3: Extend `defaults/main.yaml`** — next to the existing `op_epic_item`/`sunshine_admin_password` patterns add:

```yaml
# Metadata enrichment API keys (1Password items; Daniele registers the free keys)
op_igdb_item: "IGDB"
op_steamgriddb_item: "SteamGridDB"
igdb_client_id: "{{ lookup('community.general.onepassword', op_igdb_item, vault='Private', field='client_id') }}"
igdb_client_secret: "{{ lookup('community.general.onepassword', op_igdb_item, vault='Private', field='client_secret') }}"
steamgriddb_api_key: "{{ lookup('community.general.onepassword', op_steamgriddb_item, vault='Private', field='api_key') }}"
```

Match the vault name used by neighbouring lookups (`sunshine_admin_password` uses `vault='Infrastructure'` — inspect and pick the vault that the op:// `Private` pattern implies; be consistent with `op_epic_item` usage which reads `op://Private/...`).

Also point the package at the new repo: check `git -C ~/Repos/gpu-manager remote -v` (and any other self-built package installed by terranse) for the git-host convention. If a remote convention exists, set:

```yaml
game_sync_package_url: "git+<host>/game-sync-service.git"
```

If no convention exists (repo is local-only), leave `game_sync_package_url` commented but update the comment to name the repo path, e.g. `# game_sync_package_url: git+https://… (repo: ~/Repos/game-sync-service, not yet pushed)` — and flag it in the final report.

- [ ] **Step 4: Verify rendering**

```bash
cd ~/Repos/terranse
python3 - <<'EOF'
from jinja2 import Template
import pathlib
src = pathlib.Path("ansible/roles/gaming/templates/game-sync.conf.j2").read_text()
rendered = Template(src).render(
    game_sync_port=9766, ansible_hostname="gaming-01",
    _lutris_data_dir="/home/gamer/.var/app/net.lutris.Lutris/data/lutris",
    lutris_install_method="flatpak", gaming_user="gamer",
    epic_enabled=True, gog_enabled=True, steam_enabled=True, retroarch_enabled=False,
    igdb_client_id="x", igdb_client_secret="y", steamgriddb_api_key="z",
)
print(rendered)
import configparser
p = configparser.ConfigParser(); p.read_string(rendered)
assert p.get("metadata", "igdb_client_id") == "x"
print("INI parses OK")
EOF
```

Expected: rendered INI prints and parses; adjust the render vars if the template references others. Do **NOT** run the playbook.

- [ ] **Step 5: Commit (on the terranse branch)**

```bash
cd ~/Repos/terranse
git add ansible/roles/gaming/templates/game-sync.conf.j2 ansible/roles/gaming/defaults/main.yaml
git commit -m "feat(gaming): game-sync metadata enrichment config (IGDB + SteamGridDB)"
```

Leave the branch unmerged; do not push without asking.

---

### Task 15: Live dev-machine verification (acceptance bar)

**Files:**
- Create (scratchpad only, never committed): scratch conf, fixture `pga.db`, fake Lutris coverart, stub IGDB/SGDB server (only if no real keys).

No unit tests — this is the end-to-end acceptance check from the phase brief: run the service on the dev machine against a scratch conf + real-ish fixture db, `curl :9766/games`, confirm art lands on disk and static URLs serve.

- [ ] **Step 1: Check for real API keys**

```bash
op read 'op://Private/IGDB/client_id' 2>&1 | head -1
op read 'op://Private/SteamGridDB/api_key' 2>&1 | head -1
```

If both resolve, use them in the scratch conf (NEVER echo them into the report or commit them). If not (likely — Daniele hasn't registered yet), run the stub path below and note it in the final report.

- [ ] **Step 2: Build the scratch environment** under the session scratchpad (`$SCRATCH` = the session scratchpad directory):

Build a fixture `pga.db` with 3–4 recognizable games (reuse `tests/conftest.py::make_pga_db` via `uv run python`), e.g. Elden Ring (steam/1245620, installed), Celeste (steam/504230, installed), The Witcher 3 (gog, installed), Fortnite (egs, not installed). Write `$SCRATCH/game-sync.conf` pointing `db_path` at it, `apps_path=$SCRATCH/apps.json`, `cover_cache_dir=$SCRATCH/covers`, `game_profiles_path=$SCRATCH/game-profiles.json` (copy the terranse template's JSON body), `data_dir=$SCRATCH/data`, port 9766, and the `[metadata]` keys (real or stub).

**Stub path (no real keys):** write a small `$SCRATCH/stub_api.py` FastAPI app serving fake Twitch token, IGDB `external_games`/`games`/`multiquery`, SGDB endpoints and one tiny JPEG/PNG payload; run it on :9999; monkey-patch base URLs via two extra config-free env vars is NOT supported — instead run the service with `uv run python -c` that imports `game_sync_service.igdb`/`sgdb`, overrides `igdb.API`, `igdb.TOKEN_URL`, `sgdb.API` module constants to `http://127.0.0.1:9999/...`, then calls `main.build_app`+uvicorn. Keep the launcher script in the scratchpad.

- [ ] **Step 3: Run and verify**

```bash
cd ~/Repos/game-sync-service
uv run game-sync-service --config $SCRATCH/game-sync.conf &   # or the stub launcher
sleep 3
curl -s localhost:9766/games | python3 -m json.tool
```

Confirm, and capture as evidence for the report:
1. `/games` returns all fixture games with correct `id`/`source`/`state`/`sunshine_app_name`/`gpu_profile_recommended`.
2. After the background pipeline settles (a few seconds), `description`/`genres`/`release_year`/`rating` are populated and `backdrop_url`/`logo_url`/`cover_url` are non-null for matched games.
3. Art files exist: `ls $SCRATCH/covers $SCRATCH/covers/backdrops $SCRATCH/covers/logos`.
4. Static URLs serve bytes: `curl -sI localhost:9766/backdrops/steam-1245620.jpg` → 200.
5. `$SCRATCH/apps.json` contains one entry per installed game plus nothing else unexpected; run a second scan trigger (touch the fixture db) and confirm apps.json is unchanged (idempotent) and the service logs a rescan.
6. Kill the service; `uv run pytest` still fully green.

- [ ] **Step 4: Update home-player phase brief**

Mark Phase F state in `~/.claude/plans/home-player-games-phase-briefs.md` (add a line under Phase F: built date, repo path, verification mode real-keys vs stub, terranse branch name).

- [ ] **Step 5: Final commit + wrap-up**

```bash
cd ~/Repos/game-sync-service && git status --short   # expect clean
```

Then use superpowers:finishing-a-development-branch for both repos (new repo `main` stays; terranse branch presented as PR/merge options).

---

## Self-Review Notes

- Spec coverage: repo+packaging (T1), config incl. `[metadata]` (T1/T14), library discovery with immutable-read + service/runner mapping (T3), watchdog 1 s debounce (T13), RetroArch scan + emulator mapping (T4), Sunshine regen preserving non-game entries + atomic write + verified reload behavior (T7, finding documented), matching incl. steam appid + name/year + overrides.toml checked first (T9–T11), IGDB text facts + token cache + 4 req/s + multiquery batch (T9), SGDB hero/logo/grid + download-once + static serving (T10–T12), additive `/games` fields + never-blocks (T2/T12), contract test vs home-player fixture (T12), terranse `[metadata]` + op:// + package url (T14), live verify (T15).
- Deferred items (install API, family sharing, store-API library scan) are absent by construction; nothing precludes them (ids/states/fields untouched).
- Type consistency: `Game`/`Enrichment` fields defined in T2 are the ones consumed in T3–T13; `sync_sunshine_apps(games, config)` signature consistent in T7/T13; `create_app(config, library, store)` consistent in T12/T13.
