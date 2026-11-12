# Translations Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every piece of Home Player's own text comes from Fluent files under `locales/`, Swedish by default, switchable in Settings at once, with typos caught at build time.

**Architecture:** `web/build.rs` reads `locales/*/*.ftl`, fails the build on any parse error, and generates one Rust function per English message (`t::settings_title()`), plus the embedded file contents and the language list. `web/src/i18n.rs` holds the current language as a reactive signal and formats through `fluent-bundle`, falling back to English per key. The backend stores the household language and sends keys (`title_key`, error `code`) instead of English where it makes up text.

**Tech Stack:** Leptos 0.6 (CSR, wasm), `fluent-bundle` 0.15 + `fluent-syntax` 0.11 + `unic-langid` 0.9, FastAPI/pydantic backend, wasm-bindgen-test (Firefox via geckodriver), pytest.

**Spec:** `docs/superpowers/specs/2026-11-12-translations-design.md`

## Global Constraints

- Files: `locales/<lang>/<area>.ftl`, `<lang>` a BCP 47 tag (`en`, `sv`). English (`en`) is the source and the fallback.
- Default language when nothing is stored: `sv`.
- Each language names itself in the key `language-name` ("English", "Svenska"); the Language list is built from the `locales/` folders. Adding a language must need no Rust or Python change.
- No literal user-visible text in `web/src` after Task 9 (window title "Home Player" in `index.html` and the shell stay as they are).
- Keys are kebab-case, prefixed by area (`home-`, `browse-`, `details-`, `player-`, `game-`, `settings-`, `common-`, `genre-`, `row-`, `error-`); generated Rust names are the key in snake_case.
- `FluentBundle::set_use_isolating(false)`: no U+2068/U+2069 marks around placeholders on screen.
- Never build sentences from fragments in code; one message per sentence, placeholders inside it.
- Swedish should read like Swedish TV menus ("Fortsätt titta", "Nästa avsnitt", "Nyligen tillagda filmer"). Daniele reads it through on the TV (Task 10).
- Out of scope: metadata from Jellyfin/game-sync/IGDB/Steam, library names, the shell, A–Z sorting.
- Web tests: `cd web && GECKODRIVER=/nix/store/c8g0qgw8rsckpiw82pf367l7p8636yx7-geckodriver-0.37.1/bin/geckodriver CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --target wasm32-unknown-unknown`. Backend: `cd backend && uv run pytest`. Build inside `nix develop`.

## Review Focus

1. A stored language that isn't compiled in (`"de"`, or garbage) → UI uses `sv`, nothing panics. Test in Task 1 (`unknown_language_falls_back_to_default`) and Task 2 (`put_malformed_language_is_rejected`); Task 3's `init` with stored `"de"` keeps `sv` (add `init_ignores_language_without_files`).
2. Backend unreachable at start → UI shows the last language this device saw (localStorage), else `sv`; never an English flash first. Test in Task 3 (`starts_in_remembered_language_without_backend`).
3. A key Swedish lacks → English text on screen, never the raw key. Test in Task 1 (`missing_key_falls_back_to_english`).
4. Plurals: Swedish 1 vs other counts ("1 avsnitt", "2 avsnitt"; "1 minut", "5 minuter"). Test in Task 1 (`swedish_plural_forms`).
5. Switching language with a dialog, the player OSD or the system overlay window open → their text changes at once. Test in Task 3 (`switch_updates_mounted_text`) and the overlay window in Task 3 step 6.

---

### Task 1: Locale files, build-time generation, runtime lookup

**Files:**
- Create: `locales/en/common.ftl`, `locales/sv/common.ftl`, `locales/en/settings.ftl`, `locales/sv/settings.ftl`, `locales/README.md`
- Create: `web/build.rs`, `web/src/i18n.rs`
- Modify: `web/Cargo.toml` (deps `fluent-bundle = "0.15"`, `unic-langid = { version = "0.9", features = ["macros"] }`; build-deps `fluent-syntax = "0.11"`; web-sys feature `Storage`), `web/src/lib.rs` (`pub mod i18n;`)
- Test: `web/tests/i18n_test.rs`

**Interfaces:**
- Produces:
  - `i18n::DEFAULT: &str = "sv"`; `i18n::LANGUAGES: &[(&str, &str)]` (tag, self-name from `language-name`), generated.
  - `i18n::language() -> String` (tracked read), `i18n::set_language(tag: &str) -> bool` (false and no change for a tag not in `LANGUAGES`).
  - `i18n::tr(key: &str, args: Option<&fluent_bundle::FluentArgs>) -> String`: current language, else English, else the key (only reachable for a dynamic key not in English).
  - `i18n::tr_opt(key: &str) -> Option<String>`: `None` when no language has the key (for backend-sent keys).
  - `i18n::missing_keys(tag: &str) -> Vec<String>`, `i18n::stale_keys(tag: &str) -> Vec<String>` (keys in `tag` that English lacks).
  - `i18n::t::<snake_name>(...) -> String`, one per English message, one `impl Into<fluent_bundle::FluentValue<'static>>` parameter per `$variable`, in order of first appearance. Generated into `$OUT_DIR/i18n_generated.rs` and `include!`d.

- [ ] **Step 1: Write the locale files.** `common.ftl` in both: `language-name`, `common-back`, `common-cancel`, `common-ok`, and `common-episodes-count = { $count -> [one] 1 episode *[other] { $count } episodes }` (sv: avsnitt/avsnitt), `common-minutes-count` (sv: minut/minuter). `settings.ftl`: `settings-title`, `settings-language`, `settings-server`, `settings-version`. `README.md`: how to add a string (English first, then every language) and a language (copy `en/`, translate, rebuild).

- [ ] **Step 2: Write the failing tests** in `web/tests/i18n_test.rs`:

```rust
#[wasm_bindgen_test] fn generated_function_formats_current_language() {
    i18n::set_language("en"); assert_eq!(t::settings_title(), "Settings");
    i18n::set_language("sv"); assert_eq!(t::settings_title(), "Inställningar");
}
#[wasm_bindgen_test] fn swedish_plural_forms() {
    i18n::set_language("sv");
    assert_eq!(t::common_episodes_count(1), "1 avsnitt");
    assert_eq!(t::common_minutes_count(1), "1 minut");
    assert_eq!(t::common_minutes_count(5), "5 minuter");
}
#[wasm_bindgen_test] fn no_isolation_marks() { i18n::set_language("en");
    assert!(!t::common_episodes_count(3).contains('\u{2068}')); }
#[wasm_bindgen_test] fn unknown_language_falls_back_to_default() {
    i18n::set_language("sv"); assert!(!i18n::set_language("de")); assert_eq!(i18n::language(), "sv"); }
#[wasm_bindgen_test] fn missing_key_falls_back_to_english() {
    // `test-only-english` exists only in locales/en/common.ftl, commented as a test fixture
    i18n::set_language("sv"); assert_eq!(i18n::tr("test-only-english", None), "English only"); }
#[wasm_bindgen_test] fn unknown_dynamic_key_is_none() { assert_eq!(i18n::tr_opt("row-nope"), None); }
#[wasm_bindgen_test] fn every_language_is_complete_and_has_no_stale_keys() {
    for (tag, _) in i18n::LANGUAGES { if *tag == "en" { continue }
        assert_eq!(i18n::missing_keys(tag), vec!["test-only-english".to_string()], "{tag}");
        assert!(i18n::stale_keys(tag).is_empty(), "{tag}"); } }
#[wasm_bindgen_test] fn languages_name_themselves() {
    assert!(i18n::LANGUAGES.contains(&("sv", "Svenska")));
    assert!(i18n::LANGUAGES.contains(&("en", "English"))); }
```

(The completeness test applies to every language; a later partial language may relax it for itself, Swedish may not.)

- [ ] **Step 3: Run, expect compile failure** (`i18n` not found).

- [ ] **Step 4: Implement `web/build.rs`**: `cargo:rerun-if-changed=../locales`; walk `../locales/*/`; parse every `.ftl` with `fluent_syntax::parser::parse` and `panic!` with file and error on failure; a duplicate key across one language's files also panics. Emit `LANGUAGES` (sorted by tag; self-name read from `language-name`), `FILES: &[(&str, &[&str])]` holding `include_str!` of each absolute path, and `pub mod t` with one function per English message (terms `-x` and attributes skipped; variables collected from placeables, including inside select expressions).

- [ ] **Step 5: Implement `web/src/i18n.rs`**: one `thread_local!` `RwSignal<String>` created with `create_rw_signal` under no owner, starting from `DEFAULT`; bundles built lazily per language in a `thread_local!` `RefCell<HashMap<String, FluentBundle<FluentResource>>>`, `set_use_isolating(false)`. Generated functions call `tr` with `FluentArgs`, so reading them inside a closure tracks the language.

- [ ] **Step 6: Run the web tests; all pass.** Then `trunk build --release` in `web/` succeeds. Then break a key's syntax in `sv/settings.ftl` (`settings-title = {`), confirm the build fails naming the file, restore.

- [ ] **Step 7: Commit** `feat(web): Fluent translations compiled in, one function per string`.

### Task 2: Backend household language setting

**Files:**
- Create: `backend/home_player/settings_store.py`
- Modify: `backend/home_player/main.py` (`create_app(..., settings_store: SettingsStore | None = None)`, default path `Path.home() / ".config" / "home-player" / "settings.json"`, like `GpuProfileStore`)
- Test: `backend/tests/test_settings.py`

**Interfaces:**
- Produces: `SettingsStore(path: Path)` with `.language() -> str` (`"sv"` when unset or file unreadable) and `.set_language(tag: str) -> None` (atomic write as in `gpu_profiles.py`). `GET /settings` → `{"language": "sv"}`. `PUT /settings` body `{"language": "<tag>"}` → 204, then broadcasts `{"type": "settings_updated", "language": "<tag>"}` on `/ws`. Accepted tags: any well-formed language tag (`^[a-z]{2,3}(-[A-Z]{2})?$`), so the backend needs no copy of `locales/` and a new language needs no backend change; anything else → 422. The UI ignores a tag it has no files for (Task 1 `set_language` returns false).

- [ ] **Step 1: Write failing tests**: `test_language_defaults_to_swedish`, `test_put_language_persists_and_survives_new_store`, `test_put_language_broadcasts_settings_updated` (use the existing ws test pattern in `test_main.py`), `test_put_malformed_language_is_rejected` (`"swedish"`, `""`, `"../x"` → 422, stored value unchanged), `test_corrupt_settings_file_reads_as_default`.
- [ ] **Step 2: Run** `uv run pytest tests/test_settings.py`, expect failures.
- [ ] **Step 3: Implement** the store and the two routes.
- [ ] **Step 4: Run the whole backend suite; all pass.**
- [ ] **Step 5: Commit** `feat(backend): household language setting, Swedish by default`.

### Task 3: The UI follows the setting; Language list in Settings

**Files:**
- Modify: `web/src/i18n.rs` (init), `web/src/api.rs` (`fetch_settings`, `put_language`), `web/src/live.rs` (`parse_settings_updated`), `web/src/main.rs` (init before each `mount_to_body`), `web/src/components/settings.rs`, `web/styles/app.scss` if the list needs styles
- Test: `web/tests/i18n_live_test.rs`, `web/tests/settings_test.rs` (create or extend)

**Interfaces:**
- Consumes: Task 1 `set_language`, `LANGUAGES`, `t::*`; Task 2 `GET/PUT /settings`, `settings_updated`.
- Produces: `i18n::init(base: &str)`: sets the language from `localStorage["homeplayer.language"]` synchronously (else `DEFAULT`), then fetches `/settings` and applies it; `set_language` also writes localStorage and sets `document.documentElement.lang`. `live::parse_settings_updated(text: &str) -> Option<String>`; the existing `/ws` handler applies it. `api::put_language(base: &str, tag: &str) -> Result<(), String>`.

- [ ] **Step 1: Write failing tests**: `starts_in_remembered_language_without_backend` (localStorage `en`, backend URL unreachable → `language() == "en"` right after `init`); `html_lang_follows_language`; `parse_settings_updated_reads_language` / ignores other types; `switch_updates_mounted_text` (mount `SettingsScreen`, switch `sv`→`en`, heading text changes without remount); `settings_lists_every_language_by_its_own_name` (entries "English" and "Svenska", current one marked `aria-checked="true"`); choosing an entry calls `put_language` (inject via the existing test seam pattern in `settings.rs` callers, or assert the request with the API mocking used in `api_test.rs`).
- [ ] **Step 2: Run, expect failures.**
- [ ] **Step 3: Implement.** Settings: the Language row shows the current language's self-name and opens a focusable list (D-pad navigable like `filter_menu.rs`); choosing one calls `set_language` at once and `put_language` in the background. Remove "Swedish is coming"; the genres note becomes `settings-language-note`.
- [ ] **Step 4: Run the web suite; all pass.**
- [ ] **Step 5: Check the system overlay window**: run the shell locally (`nix develop -c ./shell/src-tauri/target/debug/home-player-shell`) with backend + `trunk serve`, change language in Settings, open the system overlay; its text is in the new language.
- [ ] **Step 6: Commit** `feat: choose the language in Settings, every screen follows at once`.

### Task 4: Backend sends keys for text it makes up

**Files:**
- Modify: `backend/home_player/models.py` (`Row.title_key: str | None = None`), `backend/home_player/cache.py:34,82` (carry `title_key` when merging), providers `jellyfin.py:565,583,600,614,637`, `gamesync.py:175`, `desktop.py:52`, `waydroid.py:44`, `favorites.py:42`, `radarr.py:121`, `sonarr.py:157`, `jellyseerr.py:173,177`, `main.py:518,800` (already coded; check every `HTTPException` the UI shows has a `code`)
- Modify: `web/src/model.rs` (`Row.title_key: Option<String>` with `#[serde(default)]`), add `i18n::row_title(row: &Row) -> String`, `i18n::genre(name: &str) -> String`, `i18n::error(code: Option<&str>, message: &str) -> String`; use them where row titles, genres (`overlay.rs:41`, filter/library genre chips) and backend errors are shown
- Add keys: `locales/*/home.ftl` `row-continue-watching`, `row-up-next`, `row-recently-added-movies`, `row-recently-added-episodes`, `row-games`, `row-apps`, `row-favorites`, `row-upcoming-movies`, `row-upcoming-episodes`; `locales/*/common.ftl` `genre-<slug>` for every English name in `genres.py` `_VARIANTS` plus the genres Jellyfin sends unmapped in the live library, and `error-close-failed`
- Test: `backend/tests/test_row_title_keys.py`, `web/tests/i18n_test.rs`

**Interfaces:**
- Produces: `title_key` = `"row-" + row.id` for the fixed rows; genre rows `"genre-" + slug(genre)` where `slug` lowercases and turns spaces and `&` runs into `-` (`"Science Fiction"` → `genre-science-fiction`). Web: `row_title` returns `tr_opt(key)` else `title`; `genre` uses the same slug, else the name as given; `error` uses `error-<code with _ → ->` else `message`.

- [ ] **Step 1: Failing tests**: backend `test_fixed_rows_carry_title_keys` (each provider listed above), `test_genre_row_key_is_slug`, `test_merged_row_keeps_title_key`. Web: `row_title_translates_known_key`, `row_title_keeps_title_without_key`, `row_title_keeps_title_for_unknown_key`, `genre_translates_and_passes_unknown_through` (`"Animation"` → "Animerat" in sv; `"Anime"` → "Anime"), `error_uses_code_then_message`.
- [ ] **Step 2: Run, expect failures.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run both suites; all pass.**
- [ ] **Step 5: Commit** `feat: rows, genres and errors the backend names are translated in the UI`.

### Tasks 5–9: Move every web string to keys, one area per task

Each task: add English and Swedish messages to that area's file in both languages, replace every literal in the listed files (visible text, `aria-label`, `title`, placeholder, toast and error text) with `t::*` calls read inside closures so they follow the language, and keep tests passing. Tests that assert English text either call `i18n::set_language("en")` at the start of the test or compare against the `t::*` function; add one Swedish assertion per area (e.g. the area's main button). Run the web suite, then commit `feat(web): <area> speaks Swedish`.

- **Task 5 — home** (`home.ftl`): `components/rail.rs`, `hero.rs` and `components/hero.rs`, `components/row.rs`, `components/cards.rs`, `components/update_notice.rs`, `freshness.rs`, `sections.rs`, `components/home_assistant.rs`, `components/volume_bar.rs`, `lib.rs` (the App's own text). In `cards.rs:159` replace the hand-built date with `js_sys::Intl::DateTimeFormat` for `i18n::language()` (`i18n::format_date(d: &js_sys::Date) -> String`, test `format_date_follows_language`: 2026-11-12 → contains "nov" in sv, "Nov" in en).
- **Task 6 — browse** (`browse.ftl`): `components/browse.rs`, `components/alpha_rail.rs`, `components/filter_menu.rs`, `components/context_menu.rs`.
- **Task 7 — details** (`details.ftl`): `components/details_page.rs`, `components/series.rs`, `components/overlay.rs`.
- **Task 8 — player** (`player.ftl`): `components/player_view.rs`, `player.rs`, `player_keys.rs`, `components/audio_menu.rs`, `components/subtitle_menu.rs`, `reporter.rs`.
- **Task 9 — games** (`games.ftl`): `components/launch_overlay.rs`, `components/app_launch.rs`, `components/pc_pill.rs`, `launch_flow.rs`, `launcher.rs`, `components/system_overlay.rs`, `pads.rs`, `attention.rs`, `game_state.rs`, `stream_events.rs`. Last step of this task: `grep -rnE '"[A-ZÅÄÖ][a-zåäö]+[ .!?]' web/src --include=*.rs | grep -v 'test\|eprintln\|log::\|//'` returns only non-UI strings (CSS classes, event names, keys); list any that remain in the commit message.

### Task 10: Swedish on the TV

- [ ] **Step 1:** Run the backend, web and shell suites; all pass.
- [ ] **Step 2:** Deploy (`just deploy-all` from `~/Repos/terranse-wt-remote-wake` with `~/Repos/terranse/.venv` active) only when Daniele says the TV is free.
- [ ] **Step 3:** Daniele reads through each screen in Swedish; fix wording in `locales/sv/*.ftl` and commit `fix(locales): Swedish wording from the TV read-through`.
