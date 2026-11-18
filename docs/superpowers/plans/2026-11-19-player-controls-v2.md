# Player controls v2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** remote control of the film player where what is selected is always visible and Back peels off exactly one visible layer (panel → bar → film), plus the visual fixes Daniele asked for.

**Architecture:** `player_key` stops reading two booleans and reads an explicit `ChromeLayer`, which PlayerView works out from its own state *before* handling the key. PlayerView gains three pieces of state:
- `dismissed`: Back hid the bar, and it stays hidden until the next input, even while paused.
- the seek strip: a short-lived, slim mode of the capsule with an accumulated "+30 s" label.
- a focusable progress bar.

The CSS changes are the rest.

**Tech Stack:** Rust/Leptos 0.6 (wasm) in `web/`, SCSS in `web/styles/app.scss`, wasm-bindgen-test run in Firefox.

**Spec:** `docs/superpowers/specs/2026-11-18-player-controls-v2-design.md`

**Test command (all tasks):** from `web/`:
`GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --target wasm32-unknown-unknown --test <name>`
(Without `--test`, it runs the whole suite.)

## Global Constraints

- Back peels exactly one visible layer: panel → bar (buttons or progress bar) → film. Back with nothing on screen leaves the film, with no confirmation.
- Seek step stays `SEEK_STEP_S` (10 s). The strip hides `SEEK_STRIP_MS = 2000` ms after the last seek.
- The bar never hides on its own while paused. An explicit Back still hides it.
- Pointer (air mouse) behaviour is unchanged: hover shows the bar, clicks work, and a pointer click leaves no focus behind (the bar included).
- ≡ (ContextMenu → `Direction::Menu`) keeps opening the panel from every layer except the panel, where it closes it.
- Subtitle text: `font-size` 4.8rem.
- The delta label uses U+2212 for minus: "+30 s", "−10 s", "+1 min 20 s", "+2 min", "0 s".

## Review Focus

1. **Key order on the real TV:** the layer must be read before this key's own wake. If the capsule's window `keydown` listener still wakes the chrome, a Left from a clean screen shows the full bar instead of the strip. Task 4 removes that listener's wake and tests that a Right from a hidden, playing film shows the strip, not the bar.
2. **Paused, then Back:** the bar must go (dismissed), and the next Back must leave the film. Task 4 tests this through `remote_up_reaches_the_buttons`.
3. **Pointer after Back:** moving the air mouse after a Back must bring the bar back (dismissed cleared). Task 4 tests this.
4. **Seeking against an end:** a strip at the film's start pressed Left shows "0 s", not "−10 s", because the label is the target minus the origin, not the sum of presses. Task 2 (format) and Task 4 (origin) test this.
5. **Closing the panel:** focus must land on "Ljud & text" so the next Back hides the bar. A panel closed while the button is gone (no tracks) must not panic. Task 4 tests the first; `enter_at` falls back to the first control.

---

### Task 1: The key table reads an explicit layer

**Files:**
- Modify: `web/src/player_keys.rs` (the module doc, the `PlayerKey` enum, `player_key`, plus a new `ChromeLayer` and `BAR_SELECTOR`)
- Test: `web/tests/player_keys_test.rs` (replace the four `player_key` tests; keep the seek, scope and gap tests)

**Interfaces:**
- Produces:
  - `pub enum ChromeLayer { Hidden, Strip, Shown, Buttons, Bar, Panel }` (derive Debug, Clone, Copy, PartialEq). `Shown` is the bar visible with no focus in it (paused, hovered or loading).
  - `pub const BAR_SELECTOR: &str = ".player-capsule .capsule-bar";`
  - `pub fn player_key(dir: Direction, layer: ChromeLayer) -> PlayerKey`
  - `PlayerKey` variants:
    - `Seek(f64)`: seek, no strip.
    - `SeekStrip(f64)`: seek and show the strip.
    - `TogglePause`
    - `ToggleAndEnter`: toggle play/pause and focus ⏯.
    - `EnterControls`: focus ⏯.
    - `StepControls(Direction)`
    - `ActivateControl`
    - `EnterBar`
    - `HideChrome`
    - `OpenPanel`
    - `StepMenu(Direction)`
    - `SwitchColumn(Direction)`
    - `ActivateMenu`
    - `CloseMenu`
    - `Close`
    - `Nothing`

    `LeaveControls` is removed.

- [ ] **Step 1: Write the failing tests** (replace `left_and_right_seek_the_film`, `select_pauses_and_back_closes`, `up_reaches_the_buttons_and_menu_opens_the_panel`, `on_the_buttons_arrows_walk_them_and_down_leaves`, `an_open_menu_takes_every_key`)

```rust
use home_player_web::player_keys::ChromeLayer::*;

#[wasm_bindgen_test]
fn a_clean_screen_seeks_with_the_strip_and_back_leaves() {
    assert_eq!(player_key(Direction::Left, Hidden), PlayerKey::SeekStrip(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Right, Hidden), PlayerKey::SeekStrip(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Hidden), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Up, Hidden), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Down, Hidden), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Menu, Hidden), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Hidden), PlayerKey::Close);
}

#[wasm_bindgen_test]
fn the_strip_keeps_seeking_and_back_only_hides_it() {
    assert_eq!(player_key(Direction::Right, Strip), PlayerKey::SeekStrip(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Strip), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Up, Strip), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Back, Strip), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn a_bar_with_no_focus_seeks_plainly_and_back_hides_it() {
    assert_eq!(player_key(Direction::Left, Shown), PlayerKey::Seek(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Shown), PlayerKey::ToggleAndEnter);
    assert_eq!(player_key(Direction::Down, Shown), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Back, Shown), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn on_the_buttons_arrows_walk_them_and_down_reaches_the_bar() {
    assert_eq!(player_key(Direction::Left, Buttons), PlayerKey::StepControls(Direction::Left));
    assert_eq!(player_key(Direction::Right, Buttons), PlayerKey::StepControls(Direction::Right));
    assert_eq!(player_key(Direction::Select, Buttons), PlayerKey::ActivateControl);
    assert_eq!(player_key(Direction::Up, Buttons), PlayerKey::Nothing);
    assert_eq!(player_key(Direction::Down, Buttons), PlayerKey::EnterBar);
    assert_eq!(player_key(Direction::Menu, Buttons), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Buttons), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn on_the_bar_arrows_seek_and_up_goes_back_to_the_buttons() {
    assert_eq!(player_key(Direction::Left, Bar), PlayerKey::Seek(-SEEK_STEP_S));
    assert_eq!(player_key(Direction::Right, Bar), PlayerKey::Seek(SEEK_STEP_S));
    assert_eq!(player_key(Direction::Select, Bar), PlayerKey::TogglePause);
    assert_eq!(player_key(Direction::Up, Bar), PlayerKey::EnterControls);
    assert_eq!(player_key(Direction::Down, Bar), PlayerKey::Nothing);
    assert_eq!(player_key(Direction::Menu, Bar), PlayerKey::OpenPanel);
    assert_eq!(player_key(Direction::Back, Bar), PlayerKey::HideChrome);
}

#[wasm_bindgen_test]
fn an_open_panel_takes_every_key() {
    assert_eq!(player_key(Direction::Down, Panel), PlayerKey::StepMenu(Direction::Down));
    assert_eq!(player_key(Direction::Up, Panel), PlayerKey::StepMenu(Direction::Up));
    assert_eq!(player_key(Direction::Left, Panel), PlayerKey::SwitchColumn(Direction::Left));
    assert_eq!(player_key(Direction::Right, Panel), PlayerKey::SwitchColumn(Direction::Right));
    assert_eq!(player_key(Direction::Select, Panel), PlayerKey::ActivateMenu);
    assert_eq!(player_key(Direction::Back, Panel), PlayerKey::CloseMenu);
    assert_eq!(player_key(Direction::Menu, Panel), PlayerKey::CloseMenu);
}
```

Also assert `BAR_SELECTOR == ".player-capsule .capsule-bar"` in `scopes_name_the_capsule_and_panel`. `Info` behaves like `Up` everywhere it is not `Nothing` today: `EnterControls` from Hidden, Strip and Shown. Every key not listed is `Nothing`.

- [ ] **Step 2: Run** `--test player_keys_test`. Expected: compile errors (`ChromeLayer` and `SeekStrip` are not defined).

- [ ] **Step 3: Implement** `ChromeLayer`, the new `PlayerKey`, `player_key(dir, layer)` and `BAR_SELECTOR` in `web/src/player_keys.rs`. Rewrite the module doc to describe the layers and the Back rule.

- [ ] **Step 4: Run** `--test player_keys_test`. Expected: PASS. The crate's other callers (player_view.rs) will not compile until Task 4. That's expected: do not commit a non-compiling crate, so do Task 4's compile fix together with this one (see Task 4, Step 3) or put a temporary adapter in player_view.rs. Preferred: commit Tasks 1 and 4 together if they can't be split cleanly.

- [ ] **Step 5: Commit** `feat(web): the player's keys follow the layer on screen`

### Task 2: Seek delta label text

**Files:**
- Modify: `web/src/player_fmt.rs`
- Test: `web/tests/player_fmt_test.rs`

**Interfaces:**
- Produces: `pub fn format_seek_delta(delta: f64) -> String`. Rounds to whole seconds and puts a sign on anything non-zero.

- [ ] **Step 1: Write the failing test** `seek_delta_reads_as_a_signed_change`:

```rust
assert_eq!(format_seek_delta(10.0), "+10 s");
assert_eq!(format_seek_delta(-10.0), "\u{2212}10 s");
assert_eq!(format_seek_delta(30.0), "+30 s");
assert_eq!(format_seek_delta(80.0), "+1 min 20 s");
assert_eq!(format_seek_delta(120.0), "+2 min");
assert_eq!(format_seek_delta(-125.4), "\u{2212}2 min 5 s");
assert_eq!(format_seek_delta(0.0), "0 s");
assert_eq!(format_seek_delta(0.4), "0 s");
```

- [ ] **Step 2: Run** `--test player_fmt_test`. Expected: FAIL (not defined).
- [ ] **Step 3: Implement** `format_seek_delta` in `web/src/player_fmt.rs`.
- [ ] **Step 4: Run** `--test player_fmt_test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(web): a seek's accumulated change as text`

### Task 3: Capsule: focusable bar and strip mode

**Files:**
- Modify: `web/src/components/player_capsule.rs`
- Test: `web/tests/player_capsule_test.rs` (`mount_capsule` gains the two new props)

**Interfaces:**
- Consumes: `BAR_SELECTOR` (Task 1).
- Produces two new `PlayerCapsule` props:
  - `#[prop(optional, into)] strip: Signal<bool>`. When true, the capsule root gets class `capsule-strip`.
  - `#[prop(optional, into)] seek_label: Signal<Option<String>>`. When Some, the capsule renders `<span class="capsule-delta" data-testid="capsule-delta">` inside `.capsule-bar` with `style:left` equal to the head's position.

  The bar div gets `tabindex="-1"` and `data-testid="capsule-bar"`. It gets **no** `data-nav`, so `dom_nav` stepping between buttons skips it. A pointer click on the bar (detail > 0) blurs it after seeking, like the buttons do.

- [ ] **Step 1: Write the failing tests**
  - `capsule_strip_mode_and_delta_label`: mount with `strip = true` and `seek_label = Some("+30 s")`. Assert the root has class `capsule-strip` and `text(".capsule-delta") == "+30 s"`. Then mount with defaults: no `capsule-strip` and no `.capsule-delta`.
  - `the_bar_is_focusable_but_not_a_button_stop`: the bar has attribute `tabindex="-1"` and no `data-nav`. `dom_nav::step(CONTROLS_SCOPE, Right)` from ⏯ lands on `.capsule-tracks`, not the bar.
  - `pointer_click_on_the_bar_leaves_no_focus`: focus the bar, dispatch a `click` with `detail: 1` (same trick as `pointer_click_leaves_no_focus_so_right_still_seeks`), and assert the document's active element is no longer the bar.
- [ ] **Step 2: Run** `--test player_capsule_test`. Expected: FAIL.
- [ ] **Step 3: Implement** the props, attributes and blur in `player_capsule.rs`.
- [ ] **Step 4: Run** `--test player_capsule_test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(web): the capsule's bar takes focus and has a slim seek mode`

### Task 4: PlayerView: layers, dismissal, strip, panel return

**Files:**
- Modify: `web/src/components/player_view.rs`
- Test: `web/tests/player_view_test.rs` and `web/tests/player_capsule_test.rs`

**Interfaces:**
- Consumes: `ChromeLayer`, `player_key`, `PlayerKey`, `BAR_SELECTOR` (Task 1); `format_seek_delta` (Task 2); the capsule's `strip`/`seek_label` props (Task 3).
- Produces:
  - `pub const SEEK_STRIP_MS: u32 = 2_000;`
  - `chrome_hidden` takes a fifth argument: `pub fn chrome_hidden(playing: bool, idle: bool, menu_open: bool, busy: bool, dismissed: bool) -> bool`, computed as `(dismissed || (playing && idle)) && !menu_open && !busy`.

Behaviour to implement in the `keys` effect:
1. **Work out the layer first**, from the state before this key: `panel_open` gives `Panel`; the active element matching `BAR_SELECTOR` gives `Bar`; `dom_nav::has_focus(CONTROLS_SCOPE)` gives `Buttons`; `capsule_up` (read untracked) gives `Shown`; `strip` gives `Strip`; otherwise `Hidden`.
2. **Then** call `wake()` for every result except `HideChrome`, and handle the result:
   - `SeekStrip(by)`: on the first press of a strip, record `strip_origin = position` and set `strip`. Compute `target = seek_target(...)` and seek there. Set `seek_delta = target - strip_origin` and `dismissed = true` (only the strip shows). Restart the `SEEK_STRIP_MS` timer; when it ends, `strip = false`.
   - `Seek(by)`: seek, `dismissed = false`.
   - `ToggleAndEnter`: `toggle_pause()`, then `enter_at(CONTROLS_SCOPE, ".capsule-play")`.
   - `EnterControls`: `enter_at(CONTROLS_SCOPE, ".capsule-play")`.
   - `EnterBar`: focus the element matching `BAR_SELECTOR`.
   - `HideChrome`: blur the active element if it's inside the capsule. Set `on_controls = false`, `strip = false` (clear its timer), `dismissed = true`.
   - `CloseMenu`: `panel_open = false`, then after render `enter_at(CONTROLS_SCOPE, ".capsule-tracks")` and `on_controls = true`.
   - Every result except `SeekStrip` and `HideChrome` sets `dismissed = false` and `strip = false`.
   - `on_controls` is `has_focus(CONTROLS_SCOPE) || bar focused` after handling.
3. **Remove the `wake()` from the window `keydown` listener.** Every remote key reaches the effect, and that listener fires out of order with the app's input handler. The pointer listener keeps its `wake()` and also clears `dismissed`. The `play_pause` effect (media keys) calls `wake()` and clears `dismissed`.
4. **Capsule props:** `strip = Signal::derive(strip && hide_chrome())` and `seek_label = strip.then(|| format_seek_delta(seek_delta))`.

- [ ] **Step 1: Write the failing tests** (in `player_view_test.rs` unless noted):
  - Update `chrome_*` unit tests to the five-argument `chrome_hidden`. Add `chrome_hides_when_dismissed_even_paused`: `chrome_hidden(false, false, false, false, true) == true`, and `chrome_hidden(false, false, true, false, true) == false` (an open menu wins).
  - Update `remote_up_reaches_the_buttons`. After Up and Select as now: the first Back leaves `closed == 0`, no focus in the capsule, and the scrim has `player-idle` ("Back hides the bar"). The second Back gives `closed == 1`.
  - `select_on_a_clean_screen_pauses_and_focuses_play`: stall negotiation, fire `playing`, wait `CHROME_IDLE_MS + 300` (scrim `player-idle`), then press Select. Expect the video spy's `pause` called once and the active element `.capsule-play`.
  - `down_from_the_buttons_focuses_the_bar_and_arrows_seek`: Up, then Down; the active element matches `BAR_SELECTOR`. Right moves `.capsule-elapsed` to `0:10` with the focus still on the bar. Up puts focus back on `.capsule-play`.
  - `right_on_a_clean_screen_shows_the_strip_not_the_bar` (Review Focus 1): stall, fire `playing`, wait until idle, press Right twice. Expect `.player-capsule` to have `capsule-strip` and `.capsule-delta` to read `+20 s`. Wait `SEEK_STRIP_MS + 300` and expect no `capsule-strip`, scrim `player-idle`.
  - `strip_at_the_start_reads_zero` (Review Focus 4): same setup at position 0, press Left. Expect `.capsule-delta == "0 s"`.
  - `pointer_after_back_brings_the_bar_back` (Review Focus 3): Up, Back (scrim `player-idle`), then dispatch a `mousemove` with new coordinates on window. Expect no `player-idle`.
  - `closing_the_panel_returns_focus_to_ljud_och_text` (Review Focus 5): stub `window.fetch` with `js_sys::eval` so the `/play` response is JSON `{"url":"http://127.0.0.1:1/v.mp4","play_method":"direct","subtitles":[{"index":3,"language":"swe","title":null,"codec":"subrip","is_text":true,"url":null}],"audio_tracks":[]}`. Check the field names against `api::PlayResponse` and fill any required ones. Press Menu (panel open), then Back. Expect the panel gone and the active element `.capsule-tracks`. A third Back hides the bar and leaves `closed == 0`.
  - `held_start_never_flashes_the_capsule`: replace its raw `keydown` dispatch with `press(keys, Direction::Up)` (mount it with a `keys` signal), and keep the assertion that input brings the capsule up.
- [ ] **Step 2: Run** `--test player_view_test` and `--test player_capsule_test`. Expected: compile errors, then FAIL.
- [ ] **Step 3: Implement** the above in `player_view.rs`.
- [ ] **Step 4: Run** the whole suite (Test command without `--test`). Expected: every binary reports `0 failed`.
- [ ] **Step 5: Commit** `feat(web): Back peels one layer; seek strip; bar reachable with Down`

### Task 5: The look: bar, strip, panel glass, chosen track, subtitle size

**Files:**
- Modify: `web/src/components/track_panel.rs` (a check mark in every option)
- Modify: `web/styles/app.scss` (rules near `.player-capsule`, `.capsule-*`, `.track-panel`, `.track-option.active`, `.subtitle-layer`)
- Test: `web/tests/track_panel_test.rs`

**Interfaces:**
- Produces: every `.track-option` button contains `<span class="track-check" aria-hidden="true">` (an SVG check, 2.4rem) before its label. CSS shows it only for `.track-option.active`.

- [ ] **Step 1: Write the failing test** `the_chosen_track_has_a_check_mark`: mount the panel with `active_sub = Some(3)`. Assert `has(".track-option.active .track-check")`, and that `subtitle-off` (not active) contains a `.track-check` too, because the element is always present and CSS hides it.
- [ ] **Step 2: Run** `--test track_panel_test`. Expected: FAIL.
- [ ] **Step 3: Implement** the span, then the SCSS:
  - `.capsule-fill`: `background: color-mix(in oklab, var(--paper) 70%, transparent); box-shadow: none`. `.capsule-head`: 1.4rem, `margin: -.7rem 0 0 -.7rem`, no halo.
  - `.capsule-bar:focus`: `outline: none; height: 1.4rem`. On focus, the fill is `var(--paper)` and the head is 2.8rem (`margin: -1.4rem 0 0 -1.4rem`) with `box-shadow: 0 0 0 .5rem #f3b14d, 0 0 3rem var(--glow)`. The amber is the palette's existing warning colour, and buttons never use it.
  - `.player-idle .player-capsule.capsule-strip`: `opacity: .85; visibility: visible`. Inside `.capsule-strip`, hide `.capsule-play`, `.capsule-tracks` and `.capsule-row` (`display: none`). Set `height: 6rem` and `background: rgba(24,18,28,.55)`.
  - `.capsule-delta`: absolute, `bottom: 2.2rem`, `transform: translateX(-50%)`, `font-size: 2.6rem; font-weight: 600`, white-space nowrap, with the subtitle text-shadow.
  - `.track-panel`: `background: rgba(24,18,28,.75); @include frosted(2.6rem); box-shadow: inset 0 0 0 .2rem color-mix(in oklab, var(--paper) 18%, transparent), 0 2rem 6rem #0008; border: none`. This overrides `.overlay-panel`'s near-opaque sheet.
  - `.track-option.active`: `font-weight: 700`, keeping the inset ring. `.track-check`: hidden (`visibility: hidden`), and visible for `.track-option.active .track-check`.
  - `.subtitle-layer` font-size: `4.8rem`.
- [ ] **Step 4: Run** `--test track_panel_test`, then the whole suite. Expected: `0 failed` everywhere. Then `trunk build` succeeds.
- [ ] **Step 5: Commit** `style(web): quieter bar, clear focus, panel glass, chosen track, smaller subtitles`

### Task 6: Ship and check on the TV

- [ ] **Step 1:** `git push nixhost master` from the home-player repo.
- [ ] **Step 2:** In `~/Repos/terranse-wt-remote-wake` (on `main`, clean), run `./scripts/deploy.sh htpc` in the background (full bump). It ends with `==> done`.
- [ ] **Step 3:** Verify `git show nixhost/nightly/htpc:flake.lock` locks home-player at the pushed HEAD, and `readlink /run/current-system` on the box carries the new date.
- [ ] **Step 4:** Ask Daniele to try, on a film: Right from a clean screen (strip with +10 s), OK (paused, ⏯ focused), Right to Ljud & text, OK, choose a subtitle (check mark), Back (focus on Ljud & text), Back (bar gone), Back (film closes). Also Down to the bar (amber ring) and Left/Right seek there.
