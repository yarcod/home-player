# Player Controls and Subtitles Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the film player's native WebKit controls and grey pills with a glass capsule at the bottom (mockup B3), a combined "Ljud & text" panel, and app-drawn subtitles at ~8 % of the picture height.

**Architecture:** Pure helpers (time formatting, end time, cue text cleanup) in a new `player_fmt` module; `player_keys` gains the panel's column switching; three new components (`SubtitleLayer`, `TrackPanel`, `PlayerCapsule`) are mounted by `PlayerView`, whose session logic stays untouched. The playing item's title reaches `PlayerView` through a new signal set next to `playing`.

**Tech Stack:** Rust, Leptos 0.6 (`create_rw_signal`, `view!`), web-sys, wasm-bindgen-test (Firefox via geckodriver), SCSS, Fluent locales.

**Spec:** `docs/superpowers/specs/2026-11-16-player-controls-design.md` (read it; the mockup is `.superpowers/brainstorm/2677689-1794815047/content/capsule-time.html`, option B3)

## Global Constraints

- Web UI only: no changes under `backend/`, `shell/`, `nix/`.
- All sizes in `rem` (1rem = 10 px at 1920 wide). Capsule: `8rem` from left/right edges, ~`5rem` above bottom, ~`11rem` tall, pill radius. Play/pause round button `6.4rem`. Bar `.8rem` tall. Subtitles `6.6rem` font, line-height ~1.18, max width 80 % of the screen, lowest line `8rem` above the bottom (capsule hidden) / ~`20rem` (capsule shown).
- Capsule glass: the `frosted` mixin plus a background opaque enough to read without blur (mockup: `rgba(24,18,28,.55)` + inset paper hairline + drop shadow). Focus look = the app's existing focused-pill look (paper fill, `--glow` halo).
- No dark full-width gradient over the film. No volume/mute control. No Close button (Back closes).
- `CHROME_IDLE_MS` stays 3000; fade ~0.4 s, opacity only.
- Times: `h:mm:ss` from one hour, `m:ss` below; remaining prefixed with U+2212 `−`. End time `HH:MM` 24 h.
- Every new string in both `locales/en/player.ftl` and `locales/sv/player.ftl`: `player-tracks` = "Audio & subtitles" / "Ljud & text"; `player-ends-at` = "ends { $time }" / "slutar { $time }"; `player-play` = "Play" / "Spela upp"; `player-pause` = "Pause" / "Pausa". Existing `player-audio`, `player-subtitles`, `player-subtitles-off`, `player-burn-in-warning` are the panel's headings/labels.
- Session logic in `player_view.rs` (negotiation, resume, held start, reports, `restart_session`, `on_sub_select`/`on_audio_select` semantics, cleanup) must not change behaviour.
- Tests: `just test-web` from the repo root (needs `GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver`). Tests asserting English text call `i18n::set_language("en")` first.
- Any new file the web build reads must be inside `nix/web.nix`'s fileset (everything under `web/src` and `web/styles` already is).

## Review Focus

1. Re-negotiation (audio switch or bitmap burn-in) mid-film while a text subtitle is on → the app layer must clear, and the chosen text track must come back on the new session's fresh `<track>` elements (they are recreated). Test in Task 3.
2. Back pressed while the panel is open → closes the panel only, never the film; Back with a capsule button focused → drops focus only; the next Back closes. Test in Task 2.
3. A film with no subtitles and a single audio track → no "Ljud & text" pill, and Up/Down still give a focusable play/pause. Test in Task 5.
4. Unknown duration (stream still opening, `duration` NaN/Infinity) → times and "slutar" show nothing rather than "NaN" or "−0:00". Test in Task 1.
5. A cue with WebVTT markup (`<i>`, `<v Name>`, `<c.yellow>`, `&amp;`) → rendered as plain text, italics kept, entities decoded, no raw tags visible. Test in Task 1.

---

### Task 1: Formatting helpers

**Files:**
- Create: `web/src/player_fmt.rs` (register `pub mod player_fmt;` in `web/src/lib.rs`)
- Test: `web/tests/player_fmt_test.rs`

**Interfaces:**
- Produces:
  - `pub fn format_clock(secs: f64) -> Option<String>` — `None` for non-finite or negative input.
  - `pub fn format_remaining(position: f64, duration: f64) -> Option<String>` — `"−1:25:31"`; `None` if duration unknown (non-finite or ≤ 0).
  - `pub fn ends_at(minutes_of_day: f64, remaining_s: f64) -> Option<String>` — `"HH:MM"`, wraps past midnight; `None` if remaining not finite.
  - `pub fn now_minutes_of_day() -> f64` — local time from `js_sys::Date`.
  - `#[derive(Debug, Clone, PartialEq)] pub struct CueSpan { pub text: String, pub italic: bool }`
  - `pub fn cue_lines(raw: &str) -> Vec<Vec<CueSpan>>` — one inner Vec per line.

- [ ] **Step 1: Write the failing tests** (`wasm_bindgen_test`, `run_in_browser`, as in `tests/player_keys_test.rs`)

```rust
assert_eq!(format_clock(5560.0).as_deref(), Some("1:32:40"));
assert_eq!(format_clock(245.0).as_deref(), Some("4:05"));
assert_eq!(format_clock(7.4).as_deref(), Some("0:07"));
assert_eq!(format_clock(f64::NAN), None);
assert_eq!(format_remaining(5560.0, 10691.0).as_deref(), Some("\u{2212}1:25:31"));
assert_eq!(format_remaining(10.0, f64::INFINITY), None);
assert_eq!(format_remaining(10.0, f64::NAN), None);
assert_eq!(ends_at(20.0 * 60.0 + 49.0, 5131.0).as_deref(), Some("22:14"));
assert_eq!(ends_at(23.0 * 60.0 + 30.0, 3600.0).as_deref(), Some("00:30"));
assert_eq!(ends_at(600.0, f64::NAN), None);
assert_eq!(cue_lines("Hello\nworld"), vec![vec![span("Hello", false)], vec![span("world", false)]]);
assert_eq!(cue_lines("<i>Run</i>, Frodo"), vec![vec![span("Run", true), span(", Frodo", false)]]);
assert_eq!(cue_lines("<v Gandalf>Fly, you fools &amp; go"), vec![vec![span("Fly, you fools & go", false)]]);
assert_eq!(cue_lines("<c.yellow>Gold</c> <b>bold</b>"), vec![vec![span("Gold bold", false)]]);
```
(`span` is a test-local helper building `CueSpan`; adjacent non-italic spans merge.)

- [ ] **Step 2: Run, expect compile failure** — `just test-web -- player_fmt` (or the full `just test-web`).
- [ ] **Step 3: Implement** in `web/src/player_fmt.rs`. Remaining rounds the remaining seconds *up* to whole seconds (so it never shows −0:00 while playing); elapsed rounds down. Decode `&amp; &lt; &gt; &nbsp; &quot; &#39;`; drop every tag except `<i>`/`</i>`.
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** — `feat(web): format player times and clean subtitle cue text`

### Task 2: Remote keys for the capsule and the panel

**Files:**
- Modify: `web/src/player_keys.rs`
- Test: `web/tests/player_keys_test.rs` (update existing cases using `OpenSubtitles`)

**Interfaces:**
- Produces: `PlayerKey::OpenSubtitles` renamed `PlayerKey::OpenPanel`; new `PlayerKey::SwitchColumn(Direction)`. `player_key(dir, menu_open, on_controls)` signature unchanged. New consts `pub const CONTROLS_SCOPE: &str = ".player-capsule";` (replaces `.player-controls-top`) and `pub const PANEL_SCOPE: &str = ".track-panel";`, `pub const AUDIO_COLUMN: &str = ".track-panel .track-col-audio";`, `pub const SUBS_COLUMN: &str = ".track-panel .track-col-subs";` (`MENU_SCOPE` removed; update its users).

- [ ] **Step 1: Write the failing tests**

```rust
// panel open
assert_eq!(player_key(Direction::Up, true, false), PlayerKey::StepMenu(Direction::Up));
assert_eq!(player_key(Direction::Down, true, false), PlayerKey::StepMenu(Direction::Down));
assert_eq!(player_key(Direction::Left, true, false), PlayerKey::SwitchColumn(Direction::Left));
assert_eq!(player_key(Direction::Right, true, false), PlayerKey::SwitchColumn(Direction::Right));
assert_eq!(player_key(Direction::Select, true, false), PlayerKey::ActivateMenu);
assert_eq!(player_key(Direction::Back, true, false), PlayerKey::CloseMenu);
assert_eq!(player_key(Direction::Menu, true, false), PlayerKey::CloseMenu);
// capsule button focused
assert_eq!(player_key(Direction::Back, false, true), PlayerKey::LeaveControls);
assert_eq!(player_key(Direction::Menu, false, true), PlayerKey::OpenPanel);
// nothing focused (capsule up or down): unchanged
assert_eq!(player_key(Direction::Left, false, false), PlayerKey::Seek(-SEEK_STEP_S));
assert_eq!(player_key(Direction::Select, false, false), PlayerKey::TogglePause);
assert_eq!(player_key(Direction::Menu, false, false), PlayerKey::OpenPanel);
assert_eq!(player_key(Direction::Back, false, false), PlayerKey::Close);
```

- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** Update the module doc comment to describe the capsule and panel. Fix the compile in `player_view.rs` minimally (rename the match arm; `SwitchColumn` may be `{}` until Task 4).
- [ ] **Step 4: Run, expect PASS** (whole `just test-web` still green).
- [ ] **Step 5: Commit** — `feat(web): remote keys for the player capsule and track panel`

### Task 3: App-drawn subtitles

**Files:**
- Create: `web/src/components/subtitle_layer.rs` (register in `components/mod.rs`)
- Modify: `web/src/player.rs` (`apply_text_modes`), `web/src/components/player_view.rs` (mount the layer, clear on restart), `web/styles/app.scss` (remove `.player-video::cue` rule, add `.subtitle-layer`)
- Test: `web/tests/subtitle_layer_test.rs`, `web/tests/player_view_test.rs`

**Interfaces:**
- Consumes: `player_fmt::{cue_lines, CueSpan}` (Task 1).
- Produces: `#[component] pub fn SubtitleLayer(lines: Signal<Vec<Vec<CueSpan>>>, raised: Signal<bool>) -> impl IntoView` rendering `<div class="subtitle-layer" class:raised=…>` with one `<div class="subtitle-line">` per line and `<i>` for italic spans; nothing when empty. `pub fn apply_text_modes(video, active)` now sets the active track `TextTrackMode::Hidden` (others `Disabled`) and returns `Option<web_sys::TextTrack>` for the active one.

- [ ] **Step 1: Write the failing tests**
  - `subtitle_layer_renders_lines_and_italics`: mount with `lines = [[("Run",true),(", Frodo",false)],[("now",false)]]` → two `.subtitle-line` elements; the first contains an `<i>` with text "Run".
  - `subtitle_layer_raised_class_follows_signal`: `raised` true → element has class `raised`.
  - `player_view_never_shows_native_cues`: mount `PlayerView` with a `<track>` source (data URL VTT `WEBVTT\n\n00:00.000 --> 00:10.000\nHello`), select it via `apply_text_modes`, assert the track's `mode()` is `TextTrackMode::Hidden`.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** In `PlayerView`: a `cue_text: RwSignal<Vec<Vec<CueSpan>>>`; after every `apply_text_modes` call, attach a `cuechange` listener (via `Closure`, stored so it is dropped/replaced) to the returned track that reads `active_cues()`, joins each `VttCue.text()` with `\n`, and sets `cue_text` from `cue_lines`. Clear `cue_text` in `on_sub_select` and at the start of `restart_session`. CSS per Global Constraints and the spec's Subtitles section (stacked `text-shadow` outline from the mockup; system sans 600, not Gothic; `bottom: 8rem`, `.raised` → `bottom: 20rem`, `transition: bottom .4s ease`; `pointer-events: none`; z-index above video, below capsule).
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** — `feat(web): draw subtitles in the app, large and outlined`

### Task 4: The "Ljud & text" panel

**Files:**
- Create: `web/src/components/track_panel.rs` (register in `components/mod.rs`)
- Delete: `web/src/components/subtitle_menu.rs`, `web/src/components/audio_menu.rs`, `web/tests/subtitle_menu_test.rs`, `web/tests/audio_menu_test.rs` — move `subtitle_label`, `audio_label`, `audio_switchable` and their test cases into `track_panel.rs` / `web/tests/track_panel_test.rs`.
- Modify: `web/src/components/player_view.rs` (one `panel_open` signal replaces `menu_open` + `audio_menu_open`; `SwitchColumn` handling), `web/styles/app.scss` (remove `.subtitle-panel/.audio-panel/.subtitle-options/.audio-options` rules no longer used; add `.track-panel`)
- Test: `web/tests/track_panel_test.rs`

**Interfaces:**
- Consumes: `AUDIO_COLUMN`, `SUBS_COLUMN`, `PANEL_SCOPE`, `PlayerKey::SwitchColumn` (Task 2).
- Produces: `#[component] pub fn TrackPanel(audio: Vec<AudioTrack>, active_audio: Option<i64>, subtitles: Vec<SubtitleTrack>, active_sub: Option<i64>, on_audio: Callback<i64>, on_sub: Callback<Option<i64>>) -> impl IntoView`. Root `<div class="track-panel" data-testid="track-panel">`; columns `<div class="track-col-audio">` (only if `audio_switchable`) and `<div class="track-col-subs">` (only if subtitles non-empty), each with an `<h2>` heading and `data-nav` pill buttons (`data-testid="audio-option-{idx}"`, `"subtitle-off"`, `"subtitle-option-{idx}"`), active one `class:active` + `data-primary`. Bitmap tracks keep the burn-in warning span.

- [ ] **Step 1: Write the failing tests**
  - `panel_shows_both_columns`: 2 audio + 1 text subtitle → both `.track-col-audio` and `.track-col-subs`, headings "Audio"/"Subtitles" (language `en`).
  - `panel_hides_audio_column_with_one_track`: 1 audio + 1 subtitle → no `.track-col-audio`.
  - `panel_selecting_subtitle_calls_back_and_stays_open`: click `subtitle-option-3` → `on_sub` got `Some(3)`; panel still in the DOM (owner decides closing; PlayerView keeps it open).
  - The moved label/switchable tests.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** In `PlayerView`: `OpenPanel` opens it (only if a column would show) and after render `dom_nav::enter(SUBS_COLUMN or AUDIO_COLUMN, "player-panel")` (subtitles first if present); `StepMenu(d)` → `dom_nav::step` within whichever column has focus; `SwitchColumn(d)` → `dom_nav::enter` the other column if it exists; `ActivateMenu` → `dom_nav::activate(PANEL_SCOPE)` and keep the panel open; `CloseMenu` → close. `on_sub_select`/`on_audio_select` keep their logic but no longer close anything. Panel placed above the capsule's right end (`right: 8rem; bottom: 18rem`), existing `overlay-panel` glass look; film stays visible.
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** — `feat(web): one Ljud & text panel for audio and subtitles`

### Task 5: The capsule

**Files:**
- Create: `web/src/components/player_capsule.rs` (register in `components/mod.rs`)
- Modify: `web/src/components/player_view.rs` (drop the `controls` attribute and `.player-controls-top` markup; mount the capsule; time signals; `raised` for the subtitle layer = capsule visible; hover keeps chrome), `web/styles/app.scss` (remove `.player-controls-top`, `.player-close/.player-subtitles/.player-audio` rules incl. their entries in the shared focus/hover selectors; add `.player-capsule` and children), `locales/en/player.ftl`, `locales/sv/player.ftl`
- Test: `web/tests/player_capsule_test.rs`, `web/tests/player_view_test.rs` (replace close-button tests with capsule tests)

**Interfaces:**
- Consumes: `player_fmt::{format_clock, format_remaining, ends_at, now_minutes_of_day}` (Task 1); `CONTROLS_SCOPE` (Task 2).
- Produces: `#[component] pub fn PlayerCapsule(title: Signal<Option<String>>, subtitle: Signal<Option<String>>, position: Signal<f64>, duration: Signal<f64>, buffered: Signal<f64>, paused: Signal<bool>, show_tracks: Signal<bool>, on_toggle: Callback<()>, on_seek_to: Callback<f64>, on_tracks: Callback<()>, on_hover: Callback<bool>) -> impl IntoView`. Markup: root `.player-capsule` (`data-testid="player-capsule"`); `button.capsule-play` (`data-nav="play"`, `data-primary`, `aria-label` = `t::player_pause()`/`t::player_play()`); `.capsule-elapsed`; `.capsule-mid` with `.capsule-title` (+ `.capsule-subtitle`) and `.capsule-ends` (`t::player_ends_at(..)`), then `.capsule-bar` (`.capsule-buffered`, `.capsule-fill`, `.capsule-head`; width from position/duration); `.capsule-remaining`; `button.capsule-tracks` (`data-nav="tracks"`, `data-testid="player-tracks"`, only when `show_tracks`). Click on `.capsule-bar` → `on_seek_to(fraction * duration)` from the click's offsetX/width. `mouseenter`/`mouseleave` → `on_hover`.

- [ ] **Step 1: Write the failing tests**
  - `capsule_shows_times_and_title`: position 5560, duration 10691, title "Fellowship" → `.capsule-elapsed` "1:32:40", `.capsule-remaining` "−1:25:31", `.capsule-title` "Fellowship", `.capsule-ends` text starts with "ends " (en).
  - `capsule_without_tracks_has_no_tracks_button_but_play_is_focusable`: `show_tracks` false → no `[data-testid=player-tracks]`; `dom_nav::enter(CONTROLS_SCOPE, "player-controls")` focuses `.capsule-play`.
  - `capsule_unknown_duration_shows_no_numbers`: duration NaN → `.capsule-remaining` and `.capsule-ends` empty, no "NaN" anywhere in the capsule's text.
  - `capsule_bar_click_seeks`: dispatch a click at the bar's horizontal middle → `on_seek_to` ≈ duration/2 (±2 %).
  - `player_view_has_no_native_controls`: mounted `PlayerView`'s `<video>` lacks the `controls` attribute, and the capsule is present.
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** `PlayerView` feeds the capsule from `timeupdate`/`durationchange`/`progress`/`play`/`pause` events (position updates immediately on a seek key, before `seeked`); a 1 s interval refreshes "slutar" while the capsule is visible. `on_hover(true)` keeps `chrome_hidden` false while the pointer is over the capsule. A click on the film area (the scrim, not the capsule) only wakes the chrome. Add the four strings from Global Constraints to both locale files. `PlayerView` gains props `#[prop(optional, into)] title: MaybeSignal<Option<String>>` and `#[prop(optional, into)] subtitle: MaybeSignal<Option<String>>` (Task 6 wires them).
- [ ] **Step 4: Run, expect PASS** (full `just test-web`).
- [ ] **Step 5: Commit** — `feat(web): a glass capsule replaces the native player controls`

### Task 6: The title reaches the player

**Files:**
- Modify: `web/src/lib.rs` (a `now_playing: RwSignal<Option<(String, Option<String>)>>` next to `playing`, set with the item's `title`/`subtitle` wherever `playing` is set and an `Item` is at hand, cleared where `playing` is cleared; pass to `PlayerView`), `web/src/launcher.rs` (same for `play_film`'s path, which owns its own `playing` sets)
- Test: `web/tests/app_launch_test.rs` or the closest existing app-level test file that mounts the app and plays a film

**Interfaces:**
- Consumes: `PlayerView`'s `title`/`subtitle` props (Task 5).

- [ ] **Step 1: Write the failing test** `playing_a_film_shows_its_title_in_the_capsule`: drive the existing test path that plays a film item titled "Test Film" (follow how `app_launch_test.rs` triggers playback) → `.capsule-title` text is "Test Film".
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement.** Call sites with no `Item` (if any) pass `None`; the capsule then shows only the end time on that row.
- [ ] **Step 4: Run, expect PASS** (full `just test-web`).
- [ ] **Step 5: Commit** — `feat(web): the player shows what is playing`

### Task 7: Build and look at it on the TV (controller)

- [ ] `nix build .#web .#shell` from the repo root succeeds (catches fileset omissions).
- [ ] Merge to master, push to nixhost, deploy with `just deploy-all` from `~/Repos/terranse-wt-remote-wake` (`source ~/Repos/terranse/.venv/bin/activate`), after `nix flake lock --update-input home-player` there.
- [ ] On the TV: play a film with text subtitles; Spectacle screenshots (`spectacle -b -n -f`, as vuxna, `WAYLAND_DISPLAY=wayland-1`) with the capsule up and down; confirm subtitles render via the app layer in WebKitGTK (the spec's `Hidden`-track check — if no cues appear, apply the spec's fallback: keep `Showing` and make `::cue` transparent).
