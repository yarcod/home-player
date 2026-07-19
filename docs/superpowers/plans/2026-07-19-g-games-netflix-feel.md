# Phase G — Netflix-feel Games Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Games become first-class homescreen citizens: enriched metadata (description, genres, year, rating) flows from game-sync through the backend into the web UI, game art routes through the backend image proxy, a recently installed game with backdrop+logo can headline the hero, and the details overlay renders game facts.

**Architecture:** Backend-only mapping changes in `GameSyncProvider` (rewrite game-sync-relative art paths to `/proxy/gamesync/…`, lift enrichment fields into `Item`), one tiny Jellyfin change to establish the shared `metadata["description"]` convention, then two web changes: a new tier in `select_hero` and game-aware rendering in `DetailOverlay`. No new endpoints — the existing `/proxy/{provider_id}/{path}` route already forwards to any provider with a `url` in config, and `gamesync` has one.

**Tech Stack:** Python 3.12 + FastAPI + pytest (backend, run with `uv`), Rust + Leptos + wasm-bindgen-test (web).

## Global Constraints

- Web + backend only — the QML containment is retired; **do not touch `containment/`**.
- Do not touch the `feat/gpu-orchestration` launch flow (claims, overlays, auto-dispatch). Phase G is presentation only.
- Browsers lack `Capability.MOONLIGHT`; games resolving to DETAILS-only in a browser is correct behavior, not a bug.
- game-sync wire contract fields are additive; the old thin fixture (no enrichment fields) must remain a valid input — keep it tested as the degraded case.
- Backend tests: run from `backend/` with `uv run pytest` (asyncio_mode=auto). Web tests: from `web/` with `cargo test --target wasm32-unknown-unknown` (wasm-bindgen browser runner; needs chromedriver/geckodriver).
- Commit messages end with `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`.
- Work happens on branch `feat/g-games-netflix-feel` (worktree off `master`).
- Config note: the brief's "enable gamesync in config" item is ALREADY DONE — the live `~/.config/home-player/config.yaml` has `gamesync: url: http://gaming.edholm.cc:9766` since 2026-07-13 and no example config file exists in the repo. No task needed.

### game-sync payload reference (what the provider consumes)

`GET /games` on :9766 returns (per `game-sync-service/src/game_sync_service/models.py::serialize_game`; games sorted recently-installed-first by the service):

```json
{
  "vm_hostname": "gaming-01",
  "games": [{
    "id": "steam-12345", "name": "Elden Ring", "source": "steam", "platform": "windows",
    "cover_url": "/covers/steam-12345.jpg",
    "state": "installed", "sunshine_app_name": "Elden Ring",
    "gpu_profile_recommended": "Q-12C", "emulator": null, "family_shared": false,
    "description": "…", "genres": ["RPG"], "release_year": 2022, "rating": 89.5,
    "backdrop_url": "/backdrops/steam-12345.jpg", "logo_url": "/logos/steam-12345.png"
  }]
}
```

All enrichment fields (`description`, `genres`, `release_year`, `rating`, `backdrop_url`, `logo_url`) are nullable/empty while enrichment is pending; `cover_url` is also null until art is cached.

---

### Task 1: GameSyncProvider — proxy art URLs and lift enrichment metadata

**Files:**
- Modify: `backend/home_player/providers/gamesync.py`
- Test: `backend/tests/providers/test_gamesync.py`

**Interfaces:**
- Consumes: game-sync payload (reference above); backend `/proxy/gamesync/{path}` route (already exists in `main.py`, keyed off `config.providers["gamesync"]["url"]`).
- Produces: `Item`s where `image_url`/`poster_url`/`logo_url` are `/proxy/gamesync/…` paths and `metadata` may contain `description: str`, `genres: list[str]`, `year: int`, `rating: float`, plus always `state`, `gpu_profile`, `source`, `has_backdrop: bool`. Tasks 3 and 4 rely on `has_backdrop`, `state`, and the enrichment keys exactly as named here. The `year` key deliberately matches Jellyfin's existing `metadata["year"]` so the overlay reads both uniformly.

- [ ] **Step 1: Write the failing tests** — append to `backend/tests/providers/test_gamesync.py`. Keep the existing `GAMES_RESPONSE` (thin fixture) and every existing test untouched; add an enriched fixture and a new test class:

```python
GAMES_RESPONSE_ENRICHED = {
    "vm_hostname": "gaming-01",
    "games": [
        {
            "id": "steam-12345",
            "name": "Elden Ring",
            "source": "steam",
            "platform": "windows",
            "cover_url": "/covers/steam-12345.jpg",
            "state": "installed",
            "sunshine_app_name": "Elden Ring",
            "gpu_profile_recommended": "Q-12C",
            "emulator": None,
            "family_shared": False,
            "description": "Rise, Tarnished.",
            "genres": ["RPG", "Adventure"],
            "release_year": 2022,
            "rating": 89.5,
            "backdrop_url": "/backdrops/steam-12345.jpg",
            "logo_url": "/logos/steam-12345.png",
        },
        {
            "id": "epic-67890",
            "name": "Fortnite",
            "source": "epic",
            "platform": "windows",
            "cover_url": "/covers/epic-67890.jpg",
            "state": "not_installed",
            "sunshine_app_name": None,
            "gpu_profile_recommended": "Q-8C",
            "emulator": None,
            "family_shared": False,
            "description": None,
            "genres": [],
            "release_year": None,
            "rating": None,
            "backdrop_url": None,
            "logo_url": None,
        },
    ],
}


class TestGameSyncEnrichment:
    @pytest.fixture
    async def provider(self):
        p = GameSyncProvider()
        await p.setup({"url": "http://gaming-vm:9766"})
        return p

    async def _poll(self, provider, response):
        with patch.object(provider, "_get", new_callable=AsyncMock, return_value=response):
            rows = await provider.poll()
        return rows[0].items

    async def test_art_urls_route_through_backend_proxy(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/backdrops/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url == "/proxy/gamesync/logos/steam-12345.png"

    async def test_image_url_falls_back_to_cover_without_backdrop(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        assert fortnite.image_url == "/proxy/gamesync/covers/epic-67890.jpg"
        assert fortnite.logo_url is None
        assert fortnite.metadata["has_backdrop"] is False

    async def test_enrichment_fields_land_in_metadata(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.metadata["description"] == "Rise, Tarnished."
        assert elden.metadata["genres"] == ["RPG", "Adventure"]
        assert elden.metadata["year"] == 2022
        assert elden.metadata["rating"] == 89.5
        assert elden.metadata["has_backdrop"] is True

    async def test_unenriched_game_omits_enrichment_keys(self, provider):
        items = await self._poll(provider, GAMES_RESPONSE_ENRICHED)
        fortnite = next(i for i in items if "Fortnite" in i.title)
        for key in ("description", "genres", "year", "rating"):
            assert key not in fortnite.metadata

    async def test_thin_fixture_still_maps_with_proxied_cover(self, provider):
        # Degraded case: pre-enrichment payload (no new fields at all).
        items = await self._poll(provider, GAMES_RESPONSE)
        elden = next(i for i in items if "Elden" in i.title)
        assert elden.image_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.poster_url == "/proxy/gamesync/covers/steam-12345.jpg"
        assert elden.logo_url is None
        assert elden.metadata["has_backdrop"] is False

    async def test_null_cover_yields_no_image(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "gog-1", "name": "Cyberpunk 2077", "source": "gog",
                "cover_url": None, "state": "installed",
                "sunshine_app_name": "Cyberpunk 2077",
                "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].image_url is None
        assert items[0].poster_url is None

    async def test_absolute_urls_pass_through_unproxied(self, provider):
        response = {
            "vm_hostname": "gaming-01",
            "games": [{
                "id": "steam-1", "name": "Hades", "source": "steam",
                "cover_url": "https://cdn.example/hades.jpg", "state": "installed",
                "sunshine_app_name": "Hades", "gpu_profile_recommended": None,
            }],
        }
        items = await self._poll(provider, response)
        assert items[0].poster_url == "https://cdn.example/hades.jpg"
```

- [ ] **Step 2: Run tests to verify the new ones fail**

Run: `cd backend && uv run pytest tests/providers/test_gamesync.py -q`
Expected: the 8 `TestGameSyncEnrichment` tests FAIL (e.g. `assert '/covers/steam-12345.jpg' == '/proxy/gamesync/covers/steam-12345.jpg'`); all pre-existing tests PASS.

- [ ] **Step 3: Implement the mapping** — replace the item-construction part of `poll()` in `backend/home_player/providers/gamesync.py` and add the module-level helper. Full new file body from the top of the class (imports unchanged):

```python
def _proxy_url(path: str | None) -> str | None:
    """Game-sync serves art relative to its own host; clients resolve images
    against the backend base, so route through the backend image proxy."""
    if not path:
        return None
    if path.startswith(("http://", "https://")):
        return path
    return f"/proxy/gamesync{path}"
```

and inside the `for g in games:` loop, replace the `items.append(Item(...))` call with:

```python
            metadata = {
                "state": state,
                "gpu_profile": g.get("gpu_profile_recommended"),
                "source": g.get("source"),
                "has_backdrop": g.get("backdrop_url") is not None,
            }
            if g.get("description"):
                metadata["description"] = g["description"]
            if g.get("genres"):
                metadata["genres"] = g["genres"]
            if g.get("release_year"):
                metadata["year"] = g["release_year"]
            if g.get("rating") is not None:
                metadata["rating"] = g["rating"]

            cover = _proxy_url(g.get("cover_url"))
            items.append(Item(
                id=full_id,
                title=g["name"],
                subtitle=g.get("source", "").capitalize(),
                type=ItemType.GAME,
                image_url=_proxy_url(g.get("backdrop_url")) or cover,
                poster_url=cover,
                logo_url=_proxy_url(g.get("logo_url")),
                metadata=metadata,
                actions=candidates,
                action=Action(type=candidates[0].type, value=candidates[0].value),
            ))
```

(The provider preserves game-sync's order, which is already recently-installed-first — that satisfies the brief's ordering requirement; do not re-sort.)

- [ ] **Step 4: Run the full provider test file**

Run: `cd backend && uv run pytest tests/providers/test_gamesync.py -q`
Expected: ALL tests PASS (old thin-fixture tests included).

- [ ] **Step 5: Run the whole backend suite**

Run: `cd backend && uv run pytest -q`
Expected: PASS (no other test asserts on gamesync URLs, but verify).

- [ ] **Step 6: Commit**

```bash
git add backend/home_player/providers/gamesync.py backend/tests/providers/test_gamesync.py
git commit -m "feat: gamesync items carry proxied art and enrichment metadata

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

### Task 2: Jellyfin — map Overview into `metadata["description"]`

The overlay will read `metadata["description"]` for every item type (Task 4). Jellyfin already requests `fields="Overview"` in all five query sites but `_map_item` drops it — lift it so movies/episodes get descriptions too and the convention is uniform.

**Files:**
- Modify: `backend/home_player/providers/jellyfin.py` (inside `_map_item`, the `metadata = {}` block around line 437)
- Test: `backend/tests/providers/test_jellyfin.py`

**Interfaces:**
- Consumes: Jellyfin item JSON key `Overview`.
- Produces: `Item.metadata["description"]: str` (absent when Jellyfin has no Overview) — same key Task 1 produces and Task 4 consumes.

- [ ] **Step 1: Write the failing test** — append to `backend/tests/providers/test_jellyfin.py` (module level, matching the existing bare `test_map_item_action_is_playback_negotiation_url` style):

```python
def test_map_item_lifts_overview_into_description():
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "secret"
    raw = {"Id": "abc", "Type": "Movie", "Name": "Dune", "Overview": "Spice must flow."}
    item = p._map_item(raw)
    assert item.metadata["description"] == "Spice must flow."


def test_map_item_omits_description_without_overview():
    p = JellyfinProvider()
    p._user_id = "u"
    p._token = "secret"
    raw = {"Id": "abc", "Type": "Movie", "Name": "Dune"}
    item = p._map_item(raw)
    assert "description" not in item.metadata
```

- [ ] **Step 2: Run to verify failure**

Run: `cd backend && uv run pytest tests/providers/test_jellyfin.py -q -k description`
Expected: 2 FAIL with `KeyError: 'description'` / assertion error.

- [ ] **Step 3: Implement** — in `_map_item` in `backend/home_player/providers/jellyfin.py`, extend the metadata block:

```python
        metadata = {}
        if runtime_min:
            metadata["runtime_minutes"] = runtime_min
        year = raw.get("ProductionYear")
        if year:
            metadata["year"] = year
        overview = raw.get("Overview")
        if overview:
            metadata["description"] = overview
```

- [ ] **Step 4: Run the jellyfin test file, then the whole backend suite**

Run: `cd backend && uv run pytest tests/providers/test_jellyfin.py -q && uv run pytest -q`
Expected: PASS. (If an unrelated test asserts an exact `metadata` dict for a fixture that has an `Overview`, update that fixture's expectation — the key is intentionally new.)

- [ ] **Step 5: Commit**

```bash
git add backend/home_player/providers/jellyfin.py backend/tests/providers/test_jellyfin.py
git commit -m "feat: jellyfin items carry Overview as metadata description

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

### Task 3: Hero eligibility for games

New tier between recently-added (4th) and favorites (5th): the first game in the `games` row that is installed, has a **real** backdrop (`metadata.has_backdrop == true` — `image_url` alone can't be trusted because it falls back to a 600×900 cover, which would letterbox), and has a logo. The games row arrives recently-installed-first from the backend, so "first eligible" = "most recently installed eligible".

**Files:**
- Modify: `web/src/hero.rs`
- Test: `web/tests/hero_test.rs`

**Interfaces:**
- Consumes: `Item.metadata` JSON keys `has_backdrop: bool`, `state: str` and `Item.logo_url` (produced by Task 1); row id `"games"` (produced by the backend gamesync row).
- Produces: unchanged signature `pub fn select_hero(rows: &[Row]) -> Option<Item>`.

- [ ] **Step 1: Write the failing tests** — append to `web/tests/hero_test.rs`:

```rust
const GAME_ELIGIBLE: &str = r#"{"id":"gamesync:steam-1","title":"Elden Ring","type":"game",
  "image_url":"/proxy/gamesync/backdrops/steam-1.jpg","logo_url":"/proxy/gamesync/logos/steam-1.png",
  "metadata":{"state":"installed","has_backdrop":true},
  "action":{"type":"details","value":"gamesync:steam-1"}}"#;

#[wasm_bindgen_test]
fn tier4_recently_added_beats_game() {
    let json = format!(r#"[
      {{"id":"recently-added-movies","title":"R","card_style":"poster","priority":30,"items":[{}]}},
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[{}]}}
    ]"#, ITEM, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "X");
}

#[wasm_bindgen_test]
fn game_with_backdrop_and_logo_beats_favorites() {
    let json = format!(r#"[
      {{"id":"favorites","title":"F","card_style":"landscape-inset","priority":1,"items":[{}]}},
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[{}]}}
    ]"#, ITEM, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "gamesync:steam-1");
}

#[wasm_bindgen_test]
fn game_without_real_backdrop_never_heroes() {
    // has_backdrop:false means image_url is a letterboxing 600x900 cover fallback.
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-cover-only","title":"C","type":"game",
         "image_url":"/proxy/gamesync/covers/c.jpg","logo_url":"/proxy/gamesync/logos/c.png",
         "metadata":{"state":"installed","has_backdrop":false},
         "action":{"type":"details","value":"g-cover-only"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn game_without_logo_never_heroes() {
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-no-logo","title":"N","type":"game",
         "image_url":"/proxy/gamesync/backdrops/n.jpg",
         "metadata":{"state":"installed","has_backdrop":true},
         "action":{"type":"details","value":"g-no-logo"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn uninstalled_game_never_heroes() {
    let json = r#"[
      {"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {"id":"g-uninstalled","title":"U","type":"game",
         "image_url":"/proxy/gamesync/backdrops/u.jpg","logo_url":"/proxy/gamesync/logos/u.png",
         "metadata":{"state":"not_installed","has_backdrop":true},
         "action":{"type":"details","value":"g-uninstalled"}}]}
    ]"#;
    let rows = rows_from(json);
    assert!(select_hero(&rows).is_none());
}

#[wasm_bindgen_test]
fn first_eligible_game_wins_within_row() {
    // Row order is recently-installed-first from the backend; skip ineligible leaders.
    let json = format!(r#"[
      {{"id":"games","title":"G","card_style":"landscape-inset","priority":50,"items":[
        {{"id":"g-cover-only","title":"C","type":"game",
         "image_url":"/proxy/gamesync/covers/c.jpg","logo_url":"/proxy/gamesync/logos/c.png",
         "metadata":{{"state":"installed","has_backdrop":false}},
         "action":{{"type":"details","value":"g-cover-only"}}}},
        {}]}}
    ]"#, GAME_ELIGIBLE);
    let rows = rows_from(&json);
    assert_eq!(select_hero(&rows).unwrap().id, "gamesync:steam-1");
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cd web && cargo test --target wasm32-unknown-unknown --test hero_test`
Expected: the 6 new tests FAIL (`game_with_backdrop_and_logo_beats_favorites` picks `X`, the negative tests see `Some(...)` where `None` expected is NOT the case — precisely: `..._beats_favorites` and `first_eligible_game_wins_within_row` fail; the three `never_heroes` tests pass trivially and `tier4...` passes — that is fine, the two failing tests drive the implementation).

- [ ] **Step 3: Implement** — in `web/src/hero.rs`, insert between the recently-added block and the favorites line:

```rust
    // 5th: recently installed game with real backdrop art and a logo.
    // (Backend orders the games row recently-installed-first; has_backdrop
    // distinguishes a true backdrop from the 600x900 cover fallback that
    // would letterbox the hero.)
    if let Some(r) = row(rows, "games") {
        if let Some(it) = r.items.iter().find(|i| {
            i.logo_url.is_some()
                && i.metadata.get("has_backdrop").and_then(|v| v.as_bool()).unwrap_or(false)
                && i.metadata.get("state").and_then(|v| v.as_str()) == Some("installed")
        }) {
            return Some(it.clone());
        }
    }
    // 6th: favorites.
    first_item(rows, "favorites")
```

(Also update the comment numbering above `first_item(rows, "favorites")` — favorites becomes 6th.)

- [ ] **Step 4: Run hero tests, then the full web suite**

Run: `cd web && cargo test --target wasm32-unknown-unknown --test hero_test && cargo test --target wasm32-unknown-unknown`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add web/src/hero.rs web/tests/hero_test.rs
git commit -m "feat: recently installed games with backdrop+logo are hero-eligible

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

### Task 4: Detail overlay renders game facts

For `ItemType::Game`: description paragraph (any item type gets this — Jellyfin now sends it too), rating and genres and install state as meta lines, a source badge (replacing the redundant subtitle, which for games is just the source again), and no "Play" button when the resolved action is `details` (pressing it was a no-op; games in a browser resolve to details-only).

**Files:**
- Modify: `web/src/components/overlay.rs`
- Modify: `web/styles/app.scss` (overlay styles block)
- Test: `web/tests/overlay_test.rs`

**Interfaces:**
- Consumes: `metadata` keys `description`, `genres`, `rating`, `state`, `source` (Tasks 1–2); `Item.action.action_type` (`crate::model::ActionType`, derives `PartialEq`).
- Produces: `metadata_lines(&Item) -> Vec<String>` (same signature, more lines); DOM: `p.overlay-description`, `span.overlay-badge`, and conditional `[data-testid=overlay-play]`.

- [ ] **Step 1: Write the failing tests** — append to `web/tests/overlay_test.rs`. Unit tests for `metadata_lines` (top section, same style as `formats_year_and_runtime`) and DOM tests (bottom section, reusing `mount_container`/`remove_container`/`make_item`; `make_item` builds an Item with `action: Action { action_type: ActionType::Url, .. }` — the game DOM tests build their own item):

```rust
#[wasm_bindgen_test]
fn formats_rating_genres_and_install_state() {
    let it = item_with(serde_json::json!({
        "rating": 89.5, "genres": ["RPG", "Adventure"], "state": "installed"
    }));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"★ 90%".to_string()));
    assert!(lines.contains(&"RPG · Adventure".to_string()));
    assert!(lines.contains(&"Installed".to_string()));
}

#[wasm_bindgen_test]
fn formats_not_installed_state() {
    let it = item_with(serde_json::json!({"state": "not_installed"}));
    assert!(metadata_lines(&it).contains(&"Not installed".to_string()));
}

fn make_game_item() -> Item {
    Item {
        id: "gamesync:steam-1".into(),
        title: "Elden Ring".into(),
        subtitle: Some("Steam".into()),
        item_type: ItemType::Game,
        image_url: Some("/proxy/gamesync/backdrops/steam-1.jpg".into()),
        poster_url: Some("/proxy/gamesync/covers/steam-1.jpg".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({
            "description": "Rise, Tarnished.",
            "source": "steam",
            "state": "installed",
        }),
        action: Action { action_type: ActionType::Details, value: "gamesync:steam-1".into() },
    }
}

#[wasm_bindgen_test]
fn dom_overlay_renders_description() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ()) />
        }
    });
    let p = container.query_selector("p.overlay-description").unwrap()
        .expect("description paragraph must render");
    assert_eq!(p.text_content().unwrap_or_default(), "Rise, Tarnished.");
    remove_container(&container);
}

#[wasm_bindgen_test]
fn dom_overlay_renders_source_badge_instead_of_subtitle() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ()) />
        }
    });
    let badge = container.query_selector("span.overlay-badge").unwrap()
        .expect("source badge must render for games");
    assert_eq!(badge.text_content().unwrap_or_default(), "STEAM");
    assert!(container.query_selector("p.overlay-subtitle").unwrap().is_none(),
        "subtitle is redundant with the source badge");
    remove_container(&container);
}

#[wasm_bindgen_test]
fn dom_overlay_hides_play_for_details_only_action() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ()) />
        }
    });
    assert!(container.query_selector("[data-testid=overlay-play]").unwrap().is_none(),
        "a details-only item has nothing to play");
    assert!(container.query_selector("[data-testid=overlay-close]").unwrap().is_some());
    remove_container(&container);
}
```

Add whatever is missing from the test file's imports: `use home_player_web::model::{Action, ActionType, Item, ItemType};` (check the existing import line and extend it rather than duplicating).

- [ ] **Step 2: Run to verify failure**

Run: `cd web && cargo test --target wasm32-unknown-unknown --test overlay_test`
Expected: new tests FAIL (missing `p.overlay-description`, `span.overlay-badge`, play button present, missing meta lines). Pre-existing tests PASS.

- [ ] **Step 3: Implement** — replace `web/src/components/overlay.rs` with:

```rust
use crate::config::resolve_image_url;
use crate::model::{ActionType, Item, ItemType};
use leptos::*;

fn install_state_label(state: &str) -> Option<&'static str> {
    match state {
        "installed" => Some("Installed"),
        "installing" => Some("Installing…"),
        "not_installed" => Some("Not installed"),
        "queued" => Some("Queued"),
        "update_available" => Some("Update available"),
        _ => None,
    }
}

/// Human-readable metadata lines for the detail overlay.
pub fn metadata_lines(item: &Item) -> Vec<String> {
    let mut lines = Vec::new();
    let m = &item.metadata;
    if let Some(y) = m.get("year").and_then(|v| v.as_i64()) {
        lines.push(y.to_string());
    }
    if let Some(r) = m.get("runtime_minutes").and_then(|v| v.as_i64()) {
        lines.push(format!("{r} min"));
    }
    if let Some(r) = m.get("rating").and_then(|v| v.as_f64()) {
        lines.push(format!("★ {}%", r.round() as i64));
    }
    if let Some(g) = m.get("genres").and_then(|v| v.as_array()) {
        let names: Vec<&str> = g.iter().filter_map(|v| v.as_str()).collect();
        if !names.is_empty() {
            lines.push(names.join(" · "));
        }
    }
    if let Some(s) = m.get("state").and_then(|v| v.as_str()) {
        if let Some(label) = install_state_label(s) {
            lines.push(label.to_string());
        }
    }
    if let Some(s) = m.get("status").and_then(|v| v.as_str()) {
        lines.push(s.to_string());
    }
    if let Some(a) = m.get("air_date").and_then(|v| v.as_str()) {
        lines.push(a.to_string());
    }
    lines
}

#[component]
pub fn DetailOverlay(
    item: Item,
    base: String,
    on_close: Callback<()>,
    on_play: Callback<()>,
) -> impl IntoView {
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let lines = metadata_lines(&item);
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    // For games the subtitle is just the source again — show it as a badge instead.
    let source_badge = (item.item_type == ItemType::Game)
        .then(|| item.metadata.get("source").and_then(|v| v.as_str()).map(str::to_uppercase))
        .flatten();
    let subtitle = if source_badge.is_some() { None } else { item.subtitle.clone() };
    // A details-only item (e.g. a game in a browser) has nothing to play.
    let show_play = item.action.action_type != ActionType::Details;
    view! {
        <div class="overlay-scrim" data-testid="detail-overlay">
            <div class="overlay-panel">
                {backdrop.map(|s| view! { <img class="overlay-art" src=s /> })}
                <div class="overlay-body">
                    <h1 class="overlay-title">{item.title.clone()}</h1>
                    {source_badge.map(|b| view! { <span class="overlay-badge">{b}</span> })}
                    {subtitle.map(|s| view! { <p class="overlay-subtitle">{s}</p> })}
                    <ul class="overlay-meta">
                        {lines.into_iter().map(|l| view! { <li>{l}</li> }).collect_view()}
                    </ul>
                    {description.map(|d| view! { <p class="overlay-description">{d}</p> })}
                    <div class="overlay-actions">
                        {show_play.then(|| view! {
                            <button class="hero-btn primary" data-testid="overlay-play"
                                on:click=move |_| on_play.call(())>"Play"</button>
                        })}
                        <button class="hero-btn" data-testid="overlay-close"
                            on:click=move |_| on_close.call(())>"Close"</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
```

- [ ] **Step 4: Style the new elements** — in `web/styles/app.scss`, find the `.overlay-*` block and add alongside the existing rules (match the file's existing variables/units; adjust only if the surrounding block uses different conventions):

```scss
.overlay-description {
  max-width: 60ch;
  opacity: 0.85;
  line-height: 1.5;
  display: -webkit-box;
  -webkit-line-clamp: 5;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.overlay-badge {
  display: inline-block;
  padding: 0.15em 0.6em;
  border: 1px solid rgba(255, 255, 255, 0.4);
  border-radius: 4px;
  font-size: 0.75em;
  letter-spacing: 0.08em;
}
```

- [ ] **Step 5: Run overlay tests, then the full web suite**

Run: `cd web && cargo test --target wasm32-unknown-unknown --test overlay_test && cargo test --target wasm32-unknown-unknown`
Expected: PASS. If a pre-existing overlay/lib test asserted the Play button always exists for an item whose action is `details`, re-read it — `make_item` in the existing tests uses a `url` action, so it should be unaffected.

- [ ] **Step 6: Commit**

```bash
git add web/src/components/overlay.rs web/styles/app.scss web/tests/overlay_test.rs
git commit -m "feat: detail overlay renders game description, facts, and source badge

Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>"
```

---

### Task 5: End-to-end live verify (acceptance bar)

Real HTTP end to end against a **local** game-sync-service with fixture data (the gaming VM may be down; dev-machine verification is the acceptance bar, same as the Jellyfin phases). Deliverable: a screenshot of the web UI with a game headlining the hero, plus the game's detail overlay.

**Files:** none committed (scratch config + fixture only). Use the scratchpad directory for all scratch files.

- [ ] **Step 1: Stand up a local game-sync with enriched fixture data.** Read `~/Repos/game-sync-service/README.md` and `tests/` for the Phase F dev-verify recipe (scratch INI conf + fixture `pga.db`). Run it on `127.0.0.1:9766`. If building a real fixture db is slow, shortcut: a ~30-line FastAPI stub in the scratchpad serving the `GAMES_RESPONSE_ENRICHED` payload from Task 1 on `/games` plus real JPEG/PNG bytes at `/covers/steam-12345.jpg`, `/backdrops/steam-12345.jpg`, `/logos/steam-12345.png` is an acceptable stand-in for the *home-player* acceptance test — home-player only sees HTTP. Confirm: `curl -s http://127.0.0.1:9766/games | jq .games[0].backdrop_url` → `"/backdrops/steam-12345.jpg"`.

- [ ] **Step 2: Point a scratch backend config at it.** Copy `~/.config/home-player/config.yaml` to the scratchpad, set `gamesync.url: http://127.0.0.1:9766`, and (to keep the hero deterministic and avoid needing Jellyfin up) optionally comment out other providers. Run: `cd backend && HOME_PLAYER_CONFIG=… uv run home-player-backend` — check `backend/home_player/main.py::build_app` for how a non-default config path is passed (`build_app(config_path=…)`; if there is no env/flag, run via a one-liner: `uv run python -c "import uvicorn; from home_player.main import build_app; from pathlib import Path; uvicorn.run(build_app(Path('<scratch>/config.yaml')), port=9600)"`).

- [ ] **Step 3: Verify the backend surface.** 
  - `curl -s -H 'X-Client-Capabilities: details' http://127.0.0.1:9600/rows | jq '.[] | select(.id=="games").items[0]'` → `image_url` is `/proxy/gamesync/backdrops/…`, metadata has `description`/`genres`/`year`/`rating`/`has_backdrop:true`.
  - `curl -s -o /dev/null -w '%{http_code} %{content_type}\n' http://127.0.0.1:9600/proxy/gamesync/backdrops/steam-12345.jpg` → `200 image/jpeg`. **This is the load-bearing check** — without the proxy rewrite every game image 404s.

- [ ] **Step 4: See it in the browser.** `cd web && trunk serve` (first build ~1 min), open `http://127.0.0.1:8085`. The hero must show the game (backdrop art + logo + Details button; browsers resolve games to details-only, so no Play — correct). Open Details: description, genres/year/rating lines, install state, STEAM badge, no Play button. Screenshot the window with the `screenshot-kde-window` skill and Read the image to confirm both states visually.

- [ ] **Step 5: Wrap up.** Kill the scratch processes. Run both full suites one last time (`cd backend && uv run pytest -q`; `cd web && cargo test --target wasm32-unknown-unknown`). Then use superpowers:finishing-a-development-branch.

---

## Self-review notes

- Brief item 5 (config) verified already-live; brief item 3's "backend orders recently-installed-first" is satisfied by game-sync's own sort (`library.py:27`) + order-preserving provider — asserted implicitly by `first_eligible_game_wins_within_row`.
- Key-name consistency: `has_backdrop`/`state`/`description`/`genres`/`year`/`rating` are produced in Task 1 and consumed with identical names in Tasks 3–4; `year` matches Jellyfin's existing key.
- `metadata_lines` ordering keeps the original year/runtime-first order so existing tests (`formats_year_and_runtime`, `formats_status_and_air_date`, `dom_overlay_renders_metadata_lines`) stay green.
