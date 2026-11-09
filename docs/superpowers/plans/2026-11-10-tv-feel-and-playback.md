# TV Feel and Playback Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the flicker, bounce and clipped glows on the TV, add a filter menu, install ring and retro art with hero highlights, and match the TV's refresh rate to each film.

**Architecture:** Three parts that each stand alone. Part A is web CSS and motion. Part B adds a reusable filter menu, the install ring, libretro box art in game-sync, and hero changes. Part C carries a film's frame rate from Jellyfin through `/play` to the launcher, which asks the Tauri shell to switch the KWin mode under the launch's black.

**Tech Stack:** Rust/Leptos (wasm), SCSS, Tauri 2 shell, FastAPI backend, Python game-sync-service, `kscreen-doctor`.

**Spec:** `docs/superpowers/specs/2026-11-09-tv-feel-and-playback-design.md`. Read it first; its "Why", anti-goals and "done when" lines apply to every task.

**Branches:** `feat/tv-feel` in home-player (worktree), `feat/libretro-art` in `~/Repos/game-sync-service`. Commit only to those. Don't push, merge or deploy.

**Test commands** (run from the repo or worktree root):
- Web: `cd web && GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --target wasm32-unknown-unknown --test <name>` (stylesheet assertions use `include_str!("../styles/app.scss")`, as `web/tests/cards_test.rs` does)
- Backend: `cd backend && uv run pytest <path> -v`
- Shell: `cd shell && nix develop .. --command cargo test -p home-player-shell-core`, and `cargo test -p home-player-shell` for `src-tauri` (confirm package names in `shell/Cargo.toml`)
- game-sync: `uv run pytest <path> -v`

## Global Constraints

- Everything is judged on the TV in a later session. Each suspected cause gets its own commit so it can be backed out.
- Only transform and opacity may animate per frame on the home screen. Keep every card's permanent layer (`will-change: transform` on `.card`), no `scroll-behavior: smooth`, no full-page frosted sheets.
- `Level::Fades` (reduced motion) must have an honest behaviour for anything new.
- Layout scale: `1rem = 10px` at 1920 wide. Remote and pointer must both work.
- Install progress must never rebuild a row.
- No video transcoding on the NAS.
- The TV is never left away from 60 Hz after a film, on any exit path.
- game-sync: bump the version in `pyproject.toml` with any change (same-version wheels don't upgrade).

## Review Focus

- A filter combination matching nothing: the empty list must still let the remote reach the filter chip and clear it (Task 6).
- Back or Home pressed during the refresh settle wait: the TV ends at 60 Hz and lands home (Task 12).
- The shell restarts while the TV is at 24 Hz: it comes back at 60 Hz (Task 11).
- `kscreen-doctor` missing or failing, or the TV lacking the mode: the film still plays, unswitched (Task 11).
- A ROM with no libretro match, or the art host down: the title tile shows and the scan continues (Task 9).

---

## Part A: Feel

### Task 1: Room colour cross-fades on opacity alone

**Files:**
- Modify: `web/styles/app.scss` (`:root` transition at line 26, the reduced-motion `:root` rule, `.room`, `.rows::before`, `.hero::before`)
- Modify: `web/src/art.rs` (`apply`)
- Modify: `web/src/lib.rs` (the `.room` element; the `wait` value in the relight timer near line 1416)
- Test: `web/tests/art_test.rs`

**Interfaces:**
- Produces: `.room > .room-layer` (exactly two), one with class `in`; `pub const RELIGHT_SETTLE_MS: u32 = 400` in `web/src/art.rs`.

- [ ] **Step 1: Write the failing tests**

```rust
#[wasm_bindgen_test]
fn root_colours_do_not_transition() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(!SCSS.contains("transition: --a1"), "per-frame restyle of the whole page");
}

#[wasm_bindgen_test]
async fn relighting_swaps_the_room_layer_and_sets_colours_at_once() {
    // Mount <div class="room"><div class="room-layer in"></div><div class="room-layer"></div></div>,
    // call art::light_by(None, "A".into()), await a tick, then light_by(None, "B".into()).
    // Assert: exactly one .room-layer.in; it isn't the first layer;
    // its inline --a1 equals palette_from_name("B").base;
    // document.documentElement inline --a1 equals the same value.
}
```

- [ ] **Step 2: Run `--test art_test`, expect both to fail**

- [ ] **Step 3: Implement**

`.room` holds two children. `.room-layer { position: absolute; inset: 0; @include room-fill; opacity: 0; transition: opacity 1.5s ease; will-change: opacity; }`, `.in { opacity: 1; }`, with `.2s linear` under reduced motion. In `apply`, set root properties as now, then set `--a1`/`--a2` inline on the layer without `.in` and swap the class. Do nothing further if the layers are absent.

Replace the `--a1` tints in `.rows::before` and `.hero::before` with black tints of similar darkness, so they no longer depend on the room's colour and can't snap. Non-hero focus waits `RELIGHT_SETTLE_MS` instead of 160.

Check `series.rs:161`'s `light_by`: `.series-screen` paints `room-fill` itself and would now snap. If it relights on every focus move, make that call only fire when the screen opens.

- [ ] **Step 4: Run `--test art_test`, expect PASS. Then the full web suite.**

- [ ] **Step 5: Commit** `fix(web): fade the room with opacity instead of restyling the page`

### Task 2: Focus ring no longer changes the card's bounds

**Files:**
- Modify: `web/styles/app.scss` (`.card`, `.card.focused`)
- Test: `web/tests/cards_test.rs`

- [ ] **Step 1: Write the failing test**

```rust
/// The ring appearing in the same frame as the grow changed the layer's bounds.
/// Same geometry at rest, only its colours change on focus.
#[wasm_bindgen_test]
fn the_ring_is_always_there_and_only_changes_colour() {
    let at_rest = card_rule();
    assert!(at_rest.contains("box-shadow: 0 0 0 .3rem transparent, 0 0 0 .8rem transparent, 0 1rem 3.2rem .2rem transparent"), "got: {at_rest}");
}
```

- [ ] **Step 2: Run `--test cards_test`, expect FAIL**
- [ ] **Step 3: Add that `box-shadow` to `.card`.** Leave `.card.focused`'s shadow as it is and don't add `box-shadow` to the transition; the ring still comes on at once. Check `arrival-halo` still works.
- [ ] **Step 4: Run `--test cards_test`, expect PASS, including `every_card_keeps_its_own_layer` and the transform-only test**
- [ ] **Step 5: Commit** `fix(web): keep the focus ring's geometry on every card`

### Task 3: Details page open and close without flicker

**Files:**
- Modify: `web/src/components/details_page.rs` (`DetailsPage` opening at lines 317–375, `closer` at 379–432, `request_close`, `on_cleanup`)
- Modify: `web/src/motion.rs`
- Modify: `web/src/lib.rs` (hidden-card effect near 967, `close_details` near 1224)
- Modify: `web/styles/app.scss` (`.details-ground`)
- Test: `web/tests/app_launch_test.rs`, or a new `web/tests/details_motion_test.rs`

**Interfaces:**
- Produces: `pub async fn motion::painted()` resolving after two `requestAnimationFrame`s; `pub fn details_page::request_close(to: Option<Rect>, card: Option<web_sys::HtmlElement>) -> bool`.

Make one commit per sub-step (3, 5, 7).

- [ ] **Step 1: Write the failing opening test.** Mount `DetailsPage` with a home layer present. Sample every animation frame for 1.2 s and assert: whenever `.details-ground` computed opacity is below `0.999`, each home layer's opacity is `1`.

- [ ] **Step 2: Run, expect FAIL**

- [ ] **Step 3: Home waits for the ground.** Move `fade_home("0", …)` out of the poster's task to run after the ground's animation has finished. Add `will-change: opacity` to `.details-ground` and stop removing its inline style and cancelling its finished animation; `closer` and `fade_for_launch` already read computed opacity and cancel. Commit `fix(web): keep home up until the details page covers it`.

- [ ] **Step 4: Write the failing card test.** After opening from a card, the card's inline `visibility` is empty and its inline `opacity` is `0`. After closing, the card's `opacity` is cleared at least one animation frame before `.details-page` leaves the DOM.

- [ ] **Step 5: Keep the card painted.** The effect near `lib.rs:967` hides with `opacity:0` rather than `visibility:hidden`. `request_close` gains `card`; when the poster has landed, `closer` clears the card's opacity, awaits `motion::painted()`, then calls `on_close`. `close_details` passes the element from `card_on_screen`. Update other callers. Commit `fix(web): paint the card before the poster leaves it`.

- [ ] **Step 6: Write the failing cleanup test.** After a normal close, each home layer still reports its finished animation via `getAnimations()`. After a page unmounted without closing (set the details signal to `None`), there are none and opacity is `1`.

- [ ] **Step 7: Release home only when needed.** `on_cleanup` cancels home's animations only if `closing` is false. Check `fade_home` and `ReturnHome` still start cleanly from a held animation. Commit `fix(web): leave home's layers alone on a normal close`.

- [ ] **Step 8: Run the full web suite, expect PASS**

### Task 4: Glows are never cut off

**Files:**
- Modify: `web/styles/app.scss`
- Test: `web/tests/browse_test.rs`

- [ ] **Step 1: Write the failing test**

```rust
#[wasm_bindgen_test]
fn scrollers_of_glowing_controls_leave_room_for_the_glow() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(SCSS.contains("@mixin glow-room"));
    for selector in [".browse-chips {", ".series-seasons {", ".subtitle-options, .audio-options {"] {
        let rule = SCSS.split(selector).nth(1).expect(selector).split('}').next().unwrap();
        assert!(rule.contains("@include glow-room"), "{selector}");
    }
}
```

- [ ] **Step 2: Run `--test browse_test`, expect FAIL**
- [ ] **Step 3: Add `@mixin glow-room`:** `padding-block: 7rem; margin-block: -6rem;` for `.browse-chips`; for the two vertical scrollers also `padding-inline: 7rem; margin-inline: -6rem`. The numbers replace the existing padding and margin in those rules; keep elements in their resting positions. Check `.overlay-panel`'s 5rem padding covers the `.hero-btn` glow; reduce the glow's spread there if not. Make sure the enlarged areas don't intercept pointer events on what's beneath (`pointer-events` as needed).
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Commit** `fix(web): give focused controls room for their glow`

---

## Part B: Games

### Task 5: Installed filter on the catalogue

**Files:**
- Modify: `backend/home_player/main.py` (`get_catalogue`)
- Test: `backend/tests/test_catalogue.py`

**Interfaces:**
- Produces: `GET /catalogue?installed=true`, combining with `source`; `total` and `letters` reflect it.

- [ ] **Step 1: Write the failing tests**

```python
def test_installed_keeps_installed_and_updatable(client):
    # items: A installed, B update_available, C not_installed, D installing
    body = client.get("/catalogue", params={"installed": "true"}).json()
    assert {i["title"] for i in body["items"]} == {"A", "B"}
    assert body["total"] == 2

def test_installed_combines_with_source(client):
    # one installed steam, one installed epic
    body = client.get("/catalogue", params={"installed": "true", "source": "epic"}).json()
    assert [i["title"] for i in body["items"]] == ["Epic One"]
```

- [ ] **Step 2: Run, expect FAIL**
- [ ] **Step 3: Add `installed: bool = False`, filtering on `metadata["state"] in {"installed", "update_available"}` before sorting.**
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Commit** `feat(backend): filter the catalogue to installed games`

### Task 6: Reusable filter menu, used on the games list

**Files:**
- Create: `web/src/components/filter_menu.rs`
- Modify: `web/src/components/mod.rs`, `web/src/components/browse.rs`, `web/src/api.rs` (`fetch_catalogue`, `catalogue_url`), `web/src/lib.rs` (input near 1732 and Back handling near 1264 and 1646), `web/styles/app.scss`
- Test: `web/tests/browse_test.rs`, `web/tests/api_test.rs`

**Interfaces:**
- Consumes: `installed=true` from Task 5.
- Produces, in `filter_menu.rs`:

```rust
#[derive(Clone, Debug, PartialEq)]
pub struct FilterOption { pub value: String, pub label: String }
#[derive(Clone, Debug, PartialEq)]
pub enum FilterKind { Toggle, OneOf }
#[derive(Clone, Debug, PartialEq)]
pub struct FilterGroup { pub key: String, pub kind: FilterKind, pub options: Vec<FilterOption> }
pub type FilterState = std::collections::BTreeMap<String, String>;

pub const MENU_SCOPE: &str = ".filter-menu";
pub fn choose(state: &FilterState, group: &FilterGroup, value: &str) -> FilterState;
pub fn chip_label(groups: &[FilterGroup], state: &FilterState) -> String;
pub fn is_open() -> bool;
pub fn close();
pub fn press(dir: Direction);
#[component] pub fn FilterMenu(groups: Signal<Vec<FilterGroup>>, state: RwSignal<FilterState>) -> impl IntoView;
```

The component knows nothing about games. `state` changing is how a screen learns of a choice.

- [ ] **Step 1: Write the failing pure tests**

```rust
// Toggle group: choosing sets it, choosing again clears it.
// OneOf group: choosing "" (All) removes the key.
assert_eq!(chip_label(&groups, &FilterState::new()), "Filters");
assert_eq!(chip_label(&groups, &installed_steam), "Installed · Steam");
assert_eq!(catalogue_url("http://b", Some("epic"), None, true, 60, 0).contains("installed=true"), true);
assert_eq!(catalogue_url("http://b", None, None, false, 60, 0).contains("installed"), false);
```

- [ ] **Step 2: Run, expect FAIL**

- [ ] **Step 3: Implement the pure parts and `fetch_catalogue(base, caps, source, q, installed: bool, limit, offset)`.** Update its callers.

- [ ] **Step 4: Write the failing DOM tests.** Mount `BrowseScreen` for games:
  - no `[data-testid=browse-chips]`; a `.filter-chip` sits in `.browse-header`.
  - the chip's last child is the dropdown arrow.
  - library mode (`library_kind = Some`) still has `browse-chips` and no `.filter-chip`.
  - selecting Installed updates the label and refetches with `installed=true`, and the menu stays open.
  - `browse::bar_press(Direction::Right)` from the store button lands on the chip.
  - **with a filter matching nothing:** `enter_bar()` reaches the chip and the menu can clear the filter.
  - `filter_menu::press(Direction::Back)` closes the menu, focus returns to the chip, and the list stays open.

- [ ] **Step 5: Run, expect FAIL**

- [ ] **Step 6: Build the component and wire it.**
  - Chip: `<button class="filter-chip" data-nav="filters">` with the label, then an SVG arrow, styled like `.browse-chip`. Right-aligned at the end of `.browse-header`; the store button keeps `margin-left:auto` only when the chip isn't there to take it.
  - Menu: positioned under the chip inside `.browse-screen`, so no scroller clips it. A transparent scrim closes it on click.
  - Options are `data-nav` buttons; `.active` marks chosen ones. `press` steps with Up and Down, Select activates, Back closes.
  - `BrowseScreen`: games build groups `[Toggle "installed" [Installed], OneOf "source" (SOURCES)]`. `state["source"]` feeds the existing `source` signal, seeded from `initial_source` so the store flare still works; a change reloads with reset. Render `.browse-chips` only for library and requests as now.
  - `enter_bar`: for games, enter `STORE_SCOPE` at `.filter-chip`. `bar_press`: add `Left | Right if in_store => dom_nav::step(STORE_SCOPE, dir)`.
  - `lib.rs`: check `filter_menu::is_open()` before bar and Back handling, in every path a press reaches the browse screen, and hand it to `press`.

- [ ] **Step 7: Run `--test browse_test` and the full web suite, expect PASS**
- [ ] **Step 8: Commit** `feat(web): move the games filters into a dropdown chip`

### Task 7: Rainbow install ring

**Files:**
- Modify: `web/src/components/cards.rs` (`install_view`), `web/styles/app.scss`
- Test: `web/tests/cards_test.rs`

**Interfaces:**
- Produces in `cards.rs`:

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingPhase { Queued, Filling(f64), Spinning, Verifying }
pub fn ring_phase(job: &InstallJob) -> Option<RingPhase>;
```

- [ ] **Step 1: Write the failing tests**

```rust
// queued → Queued; downloading 42 → Filling(0.42); downloading no percent → Spinning;
// verifying 10 → Verifying (never a smaller Filling);
// failed, cancelled, interrupted, done → None.
// DOM: a card with a downloading job at 42% has .install-ring with style containing "--p:42";
// no .progress element; .install-badge still shows "Installing 42%".
// DOM: when the job goes downloading → done in the mounted card, .install-ring.bloom appears.
// DOM: a card mounted with a job already done has no .install-ring.
```

- [ ] **Step 2: Run `--test cards_test`, expect FAIL**

- [ ] **Step 3: Implement.** One element `<div class="install-ring">` per card, its class and `--p` set in place from the installs signal. Keep the previous phase in a `StoredValue`, and only bloom on a move from `Filling` or `Verifying` to done.

CSS, inside the card's edge because `.card` clips:
- `.install-ring { position: absolute; inset: 0; z-index: 1; pointer-events: none; mask: conic-gradient(#000 calc(var(--p) * 1%), transparent 0); }`, so a full lap starts at top centre and runs clockwise. `--p` is registered with `@property`.
- `::before`: full-spectrum `conic-gradient` background, cut to a .6rem band with the padding-box/`mask-composite` technique, using both `-webkit-mask-composite: source-out` and `mask-composite: exclude`.
- `::after`: the same band, `filter: blur(1rem)`, for the glow.
- `.queued`: faint full outline, no colour. `.verifying`: `--p:100`, opacity pulse. `.spinning`: a short arc with its start angle moved by `@property` in `steps(60)`. `.bloom`: full ring, opacity to 0 once, `forwards`.
- With `motion::level() == Fades`: add `.still`: no pulse, spin or bloom.

No continuous animation in the `Filling` state. It repaints only when the percent changes.

- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Commit** `feat(web): show installs as a rainbow lap around the card`

### Task 8: Box art on landscape cards

**Files:**
- Modify: `web/src/components/cards.rs` (`CardArt`, `LandscapeInsetCard`), `web/styles/app.scss`
- Test: `web/tests/cards_test.rs`

**Interfaces:**
- Produces: `pub fn is_box_art_only(item: &Item) -> bool` in `web/src/hero.rs`: game with `metadata.has_backdrop` false and a `poster_url`.

- [ ] **Step 1: Failing tests:** a landscape-inset card for a box-art-only game has `.card-art.boxart`; a game with a backdrop doesn't; `.card-art.boxart`'s rule contains `object-fit: contain`.
- [ ] **Step 2: Run, expect FAIL**
- [ ] **Step 3: Add `#[prop(optional)] contain: bool` to `CardArt`, set for box-art-only items in landscape styles.** The card's background is the tinted tile gradient. Title tile remains the fallback.
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Commit** `feat(web): show a whole cover on landscape cards`

### Task 9: Libretro box art in game-sync (repo: game-sync-service)

**Files:**
- Create: `src/game_sync_service/libretro_art.py`, `tests/test_libretro_art.py`
- Modify: `src/game_sync_service/pipeline.py`, its construction in `main.py`, `tests/test_pipeline.py`, `pyproject.toml` (version `0.5.0`)

**Interfaces:**

```python
# libretro_art.py
LIBRETRO_SYSTEMS: dict[str, str]  # rom dir name -> thumbnail system
def candidates(platform: str, rom_stem: str, clean_name: str) -> list[str]  # file names, best first
class LibretroArt:
    async def fetch_cover(self, game: Game, dest: Path) -> bool
```

System names: `nes` Nintendo - Nintendo Entertainment System; `snes` Nintendo - Super Nintendo Entertainment System; `n64` Nintendo - Nintendo 64; `genesis`, `megadrive` Sega - Mega Drive - Genesis; `mastersystem` Sega - Master System - Mark III; `gamegear` Sega - Game Gear; `gb` Nintendo - Game Boy; `gbc` Nintendo - Game Boy Color; `gba` Nintendo - Game Boy Advance; `nds` Nintendo - Nintendo DS; `psx` Sony - PlayStation; `ps2` Sony - PlayStation 2; `psp` Sony - PlayStation Portable; `gamecube`, `gc` Nintendo - GameCube; `wii` Nintendo - Wii.

URL: `https://thumbnails.libretro.com/{system}/Named_Boxarts/{name}.png`, URL-encoded. In names the characters `&*/:\`<>?\|"` become `_`.

- [ ] **Step 1: Write the failing tests**

```python
def test_candidates_prefer_the_rom_file_then_regions():
    names = candidates("n64", "F-Zero X (USA)", "F-Zero X")
    assert names[0] == "F-Zero X (USA).png"
    assert "F-Zero X (Europe).png" in names

def test_reserved_characters_become_underscores():
    assert candidates("snes", "Q*bert: 3 (USA)", "Q*bert: 3")[0] == "Q_bert_ 3 (USA).png"

async def test_tries_next_candidate_after_404(httpx_mock_or_stub, tmp_path): ...
async def test_all_misses_returns_false_and_writes_nothing(...): ...
async def test_host_down_returns_false(...): ...  # no exception escapes

# test_pipeline.py
async def test_retro_gets_box_art_with_no_keys_configured(store, tmp_path): ...
    # igdb=None, sgdb=None, libretro stub writes the file; enrichment.has_cover is True
async def test_retro_never_takes_sgdb_hero_or_logo(store, tmp_path): ...
    # sgdb mock: best_hero, best_logo, best_grid not awaited for source="retroarch"
async def test_port_games_still_use_sgdb(store, tmp_path): ...
```

- [ ] **Step 2: Run, expect FAIL**
- [ ] **Step 3: Implement.** `enrich_library` returns early only when all three clients are absent. In `_enrich_one`, `source == "retroarch"` uses `LibretroArt` for the cover (if it doesn't exist yet) and skips the SteamGridDB block. Bytes are saved as served; browsers sniff the format. `status` is `"done"` also when a cover exists. Log each game with no match at INFO as `no libretro art for <id>`, which is the list of misses the spec asks for. Hand-written matches via `overrides.toml` are out of scope unless the session shows the list is long.
- [ ] **Step 4: Run the full suite, expect PASS**
- [ ] **Step 5: Commit** `feat: fetch real box art for retro games from libretro`

### Task 10: Recent and new games reach the hero

**Files:**
- game-sync: `store.py`, `library.py` (`_mark_showcase`), `models.py` (`serialize_game`), `api.py` as needed; tests `test_store.py`, `test_library.py`
- home-player: `backend/home_player/providers/gamesync.py`, `backend/tests/providers/test_gamesync.py`; `web/src/hero.rs`, `web/src/components/hero.rs`, `web/src/lib.rs` (where `<Wall>` gets its art), `web/styles/app.scss`; `web/tests/` hero tests

**Interfaces:**
- Consumes: `is_box_art_only` (Task 8).
- Produces: `MetadataStore.note_seen(ids: Iterable[str], now: float) -> dict[str, float]`; game JSON fields `last_played: float | None`, `first_seen: float | None`; item metadata `last_played`, `added_at`; `pub const RECENT_DAYS: f64 = 30.0` and `pub fn select_slides_at(rows: &[Row], now_secs: f64) -> Vec<Item>` in `hero.rs`, with `select_slides` calling it with the clock; `pub fn wall_art(item: &Item, base: &str) -> Option<String>`.

- [ ] **Step 1: Write the failing game-sync tests**

```python
def test_first_ever_sighting_is_a_baseline_not_new(store):
    assert store.note_seen(["a", "b"], 1000.0) == {"a": 0.0, "b": 0.0}

def test_later_sighting_records_when(store):
    store.note_seen(["a"], 1000.0)
    assert store.note_seen(["a", "c"], 2000.0) == {"a": 0.0, "c": 2000.0}

def test_newly_added_rom_gets_a_homescreen_card(...): ...
    # first_seen within 30 days -> game.showcase True, passed via pins union in _mark_showcase
```

- [ ] **Step 2: Run, expect FAIL. Implement; `first_seen` of 0 serialises as null. Bump version with Task 9's if not yet released. Run, expect PASS. Commit** `feat: report when games were first seen and last played`

- [ ] **Step 3: Write the failing home-player tests**

```rust
// select_slides_at: an installed retro game played 2 days ago, with no logo or backdrop, is a slide.
// One added 3 days ago is a slide. One played 60 days ago is not.
// A not_installed game added yesterday is not.
// Most recent comes first within the new list.
// wall_art is None for a box-art-only item, Some(image) otherwise.
// HeroBanner for a box-art-only item renders img.hero-boxart and the title as text.
```

```python
def test_recency_reaches_item_metadata(): ...
    # last_played and first_seen map to metadata last_played and added_at; absent when null
```

- [ ] **Step 4: Run, expect FAIL**
- [ ] **Step 5: Implement.** `select_slides_at` adds a `recent_games` list to the turn-taking, after `recent`: rows with id `games`, state `installed`, either timestamp within `RECENT_DAYS`, newest first. `.hero-boxart`: portrait, right of centre, 60vh tall, rounded, drop shadow. The room's existing lighting is the tinted ground.
- [ ] **Step 6: Run, expect PASS. Commit** `feat: highlight new and recently played games in the hero`

---

## Part C: Film refresh matching

### Task 11: Shell can set the refresh rate

**Files:**
- Create: `shell/core/src/display.rs`
- Modify: `shell/core/src/lib.rs`, `shell/src-tauri/src/commands.rs`, `shell/src-tauri/src/lib.rs` (handler list, startup, `resume::watch` callback), `shell/src-tauri/src/bridge/bridge.js`, `shell/src-tauri/src/bridge/inject.rs` (test count becomes twelve, add `setRefresh`), `nix/shell.nix` (kscreen on the wrapper's PATH)

**Interfaces:**

```rust
// shell/core/src/display.rs
#[derive(Clone, Debug, PartialEq)]
pub struct Mode { pub id: String, pub width: u32, pub height: u32, pub hz: f64 }
pub struct Output { pub name: String, pub modes: Vec<Mode>, pub current: Option<String> }
pub fn parse_outputs(kscreen_doctor_output: &str) -> Vec<Output>; // strips ANSI colour
pub fn target_hz(fps: f64) -> Option<f64>;
pub fn pick_mode(modes: &[Mode], width: u32, height: u32, hz: f64) -> Option<&Mode>;
```

Command: `bridge_set_refresh(fps: Option<f64>) -> Result<(), String>`; JS `setRefresh(fps)`. `None` means back to 1920x1080@60. Constant `SETTLE_MS: u64 = 2500`.

- [ ] **Step 1: Write the failing tests**

```rust
// Fixture: the real output from the HTPC:
// "Modes:  1:1920x1080@60.00*!  ... 18:1920x1080@24.00  20:1920x1080@23.98" with ANSI codes.
assert_eq!(target_hz(23.976), Some(23.98));
assert_eq!(target_hz(24.0), Some(24.0));
assert_eq!(target_hz(25.0), Some(50.0));
assert_eq!(target_hz(29.97), Some(59.94));
assert_eq!(target_hz(30.0), None);   // 60 already fits
assert_eq!(target_hz(50.0), Some(50.0));
assert_eq!(target_hz(59.94), Some(59.94));
assert_eq!(target_hz(60.0), None);
assert_eq!(target_hz(17.3), None);
// parse_outputs: name "DP-1", current mode id "1", 20 modes.
// pick_mode finds id "20" for 23.98 and id "18" for 24.0, not 3840x2160.
// pick_mode returns None for a rate the TV lacks.
```

- [ ] **Step 2: Run, expect FAIL**
- [ ] **Step 3: Implement `display.rs`**
- [ ] **Step 4: Implement the command.** Run `kscreen-doctor -o`, take the enabled output, pick the mode, and skip if already current (no settle wait). Otherwise apply `output.<name>.mode.<id>`, sleep `SETTLE_MS`. Track `FILM_RATE_ACTIVE`. Any failure (tool missing, no mode) logs and returns `Ok`, so a film always plays. `HOMEPLAYER_REFRESH_MATCH=off` makes it a no-op. Run off the UI thread, `#[tauri::command(async)]`.
- [ ] **Step 5: Force 60 Hz at startup** in a thread with no settle wait. In the resume callback, restore 60 Hz unless `FILM_RATE_ACTIVE`.
- [ ] **Step 6: Run shell tests, expect PASS.** Commit `feat(shell): set the TV's refresh rate for a film`

### Task 12: Backend reports the frame rate, launcher switches under black

**Files:**
- Modify: `backend/home_player/providers/jellyfin.py` (`_tracks` dict near 437), `backend/tests/providers/test_jellyfin.py`
- Modify: `web/src/api.rs` (`PlayResolution.frame_rate: Option<f64>` with `#[serde(default)]`), `web/src/bridge.rs`, `web/src/components/player_view.rs`, `web/src/launcher.rs` (`RevealContent`, `player_closed`), `web/src/lib.rs` (2334–2339)
- Test: `web/tests/app_launch_test.rs`

**Interfaces:**
- Consumes: `setRefresh` (Task 11).
- Produces: `frame_rate` in the `/play` JSON; `pub fn bridge::can_set_refresh() -> bool`; `pub async fn bridge::set_refresh(fps: Option<f64>)`, which never fails; `PlayerView` prop `on_frame_rate: Option<Callback<Option<f64>>>`, called before `on_ready`.

- [ ] **Step 1: Failing backend tests:** `_video_frame_rate` returns `RealFrameRate` of the `Video` stream, falls back to `AverageFrameRate`, and returns None with neither. Both the direct and HLS responses include `frame_rate`.
- [ ] **Step 2: Implement, run, expect PASS. Commit** `feat(backend): report a film's frame rate`

- [ ] **Step 3: Write the failing launcher tests**, with a stub `window.__HOMEPLAYER_BRIDGE__.setRefresh` recording calls and resolving on demand:
  - Film at 23.976: at `RevealContent`, `setRefresh(23.976)` is called, `.launch-black` stays at opacity 1 and `held` stays true until it resolves. Then the film is unheld and black fades.
  - `frame_rate: None`: no `setRefresh` call, reveal as before.
  - No bridge method: reveal as before.
  - `player_closed` after a matched film: black reaches 1, then `setRefresh(null)`, then home, then black fades.
  - `player_closed` after an unmatched film: no call.
  - **Back during the settle wait:** after it resolves, `setRefresh(null)` is called and the app is home with the player unmounted.

- [ ] **Step 4: Run, expect FAIL**
- [ ] **Step 5: Implement.** Launcher stores the rate from `on_frame_rate` and `matched: StoredValue<bool>`. The film arm of `RevealContent` becomes a `spawn_local`: await `set_refresh(Some(fps))` when `can_set_refresh` and a rate exists, check `run` is unchanged, then do what it does now. `player_closed`, when matched: animate `.launch-black` to 1 over `FADE_UP_MS`, await `set_refresh(None)`, run its existing path, fade black out. Confirm the film's natural end, playback errors and `Direction::Home` all go through `player_closed`, and route any that don't.
- [ ] **Step 6: Run the full web suite, expect PASS. Commit** `feat(web): switch the TV's refresh under the launch's black`

### Task 13: Measure playback hiccups

**Files:**
- Modify: `web/Cargo.toml` (web-sys feature `VideoPlaybackQuality`), `web/src/player.rs`, `web/src/components/player_view.rs`
- Modify: `backend/home_player/main.py`
- Test: `web/tests/` (player test), `backend/tests/test_activity.py`

**Interfaces:**
- Produces: `pub fn dropped_since(previous: (u32, u32), now: (u32, u32)) -> (u32, u32)` in `player.rs`, returning (dropped, displayed) deltas; `POST /system/playback-stats` with `{"dropped": int, "displayed": int}`, 204, logged at INFO.

- [ ] **Step 1: Failing tests:** deltas compute; a counter reset (now below previous) reports `now` rather than underflowing; the endpoint logs both numbers and returns 204.
- [ ] **Step 2: Run, expect FAIL**
- [ ] **Step 3: Implement.** Every 30 s while playing, post the deltas. Failures are ignored. Stop on unmount.
- [ ] **Step 4: Run, expect PASS. Commit** `feat: log dropped frames during playback`

---

## The testing session (not automated)

After the tasks, prepare a checklist for the owner, and a temporary test build of the UI on the box (owner approved, outside the deploy pipeline, removed afterwards; anything built on the box is unsigned and blocks the identical nightly path, so don't leave it as the system). Ask before touching the TV. To judge, one item at a time:

1. Focus movement smoothness, and the room still fading.
2. Bounce gone on hover and remote. If not, back out Task 1 or 2's commit to see which mattered.
3. Details open and close, cold and cached.
4. Glows in every list.
5. Filter menu by remote.
6. Install ring during a real install, and focus smoothness during it.
7. Box art and hero highlights.
8. A 23.976 film and a 24.000 film: judder, hiccup numbers in the backend log, the blank hidden in black, 60 Hz after each exit path.
9. A/V sync at 24 and 60 Hz. If they differ noticeably, stop and bring it to the owner.
10. Picture mode: PC or Game versus current, for sharpness, judder and sync. Settle this before tuning sync.

PC-classic art needs no task here. Once the owner has stored the SteamGridDB key in 1Password, re-run the gaming role in terranse and check match quality; the existing pipeline does the rest. Deploying game-sync and the rest is a separate, explicitly requested step.
