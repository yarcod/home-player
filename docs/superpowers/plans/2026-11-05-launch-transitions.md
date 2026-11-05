# Launch Transitions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development (chosen by Daniele, 2026-11-06). Steps use checkbox (`- [ ]`) syntax. The same plan lives in the repo at `docs/superpowers/plans/2026-11-05-launch-transitions.md`. Copy this version over it before execution starts, since it carries the self-review fixes.

## Context

Going into content from Home Player feels abrupt today:
- **Films** start straight from a card.
- **Games** open a small dialogue, then a launch overlay.
- **Android apps** pop up a window with no transition.

Daniele wants one familiar, smooth transition into content, with no Windows-era jank. Loading starts on the press, so the system feels quick.

The approved spec is `docs/superpowers/specs/2026-11-05-launch-transitions-design.md`. Its decisions:
- **Films and episodes:** a full-screen details page first, then a zoom into the same poster.
- **Games:** the page starts getting the gaming PC ready as soon as it opens. Play gives lights down, then a spotlight that holds until the stream is really connected. Back keeps the GPU for 10 minutes, which is the "shortcut".
- **Apps:** an Android-style icon glide and colour flood with a spinner, until the app has drawn.
- **Long press or Info:** opens a menu.
- **Hardware acceleration:** on.

**Goal:** going into a film, episode, game or Android app is one deliberate motion. It starts loading on the press and commits only once the content is really ready.

**Architecture:**
- **Web UI:** a pure transition state machine (`transition.rs`) driven by real readiness events, and a thin wrapper over the Web Animations API (`motion.rs`).
- **Details page:** films, episodes and games share one full-screen page (`details_page.rs`). The game waiting screen becomes a spotlight version of the existing launch overlay.
- **Backend:** keeps a GPU claim for 10 minutes after Back.
- **Shell:** holds the kiosk above new windows until the content is ready, then reveals it. The ready signal comes from:
  - the player, for films
  - Moonlight's existing "stream started", for games
  - a new reply from terranse's root `android-launch` service, for apps

**Tech Stack:** Leptos 0.6 (wasm) with `web_sys` Web Animations, Tauri 2 (Rust), FastAPI + httpx (Python), the NixOS module in terranse, KWin rules.

**Mockup reference:** `.superpowers/brainstorm/2731212-1793913357/content/transition-v3.html`. It is copied into the repo in Task 1.

## Setup (before Task 1)

1. **Commit the spec and plan on master:** `docs: design and plan the launch transitions`. Leave `docs/superpowers/plans/2026-08-18-seerr-requests.md` out, as it isn't from this session.
2. **home-player:** add the worktree `../home-player-wt-transitions` on `feat/launch-transitions`, from master d2b7864.
3. **terranse:** add the worktree `../terranse-wt-android-ready` on `feat/android-ready-signal`, from a fresh `origin/main`. Don't touch the other session's `feat/htpc-install` or `terranse-wt-htpc`, which also edits `nix/roles/android.nix`. Rebase before merging, and keep main's root socket service.
4. **Each implementer gets:**
   - the absolute worktree path
   - its task text
   - Global Constraints, Review Focus, and the Interfaces of the tasks it consumes

   After each commit, check that it is on the feature branch and not on master (memory `sdd-subagent-cwd-gotcha`).
5. **A fresh reviewer** checks each task against the spec and this plan before the next task starts.
6. **A whole-branch review** follows Task 12.

## Global Constraints

- **Loading starts on the press, never at the end of an animation.** The transition commits only on a real readiness event:
  - films: the player's `canplay`, after the start position is applied
  - games: `StreamEvent::Started`
  - apps: the `android-launch` reply
- **One picture all the way:** the image that leaves the card is the image the rush goes into. No crossfade to a different picture mid-motion.
- **Animate only transform, opacity and clip-path.** Decode images (`HtmlImageElement::decode`) before a motion starts.
- **Timings:**

  | Motion | Duration | Easing |
  |---|---|---|
  | Lift | 450 ms | `cubic-bezier(.16,1,.3,1)` |
  | Rush | 550 ms | `cubic-bezier(.55,0,.9,.4)` |
  | Content fade-up | 300 ms | |
  | Lights down | 450 ms | |
  | App colour flood | 520 ms | `cubic-bezier(.7,0,.2,1)` |
- **Timeouts** (each turns the hold into an error with Back): film 45 s, app 30 s, stream `STREAM_START_TIMEOUT_MS = 120_000` as today.
- **Back after a game claim is granted keeps the claim for 600 s** (`CLAIM_GRACE_S = 600`). Back on `pending_confirmation` or `app_running` still cancels.
- **Copy (exact):**
  - "Resume from {h:mm:ss or m:ss}", "Play from the beginning", "Play", "Go to series", "Starting"
  - "Getting the gaming PC ready · about {n} s", "Gaming PC ready", "Gaming PC waking · {n} s"
  - "Back to pick another game. The PC keeps waking."
  - "This game needs a bigger share of the graphics card. The PC restarts, about 90 s."
  - "Mark as watched", "Mark as unwatched", "Remove from Continue Watching", "Cancel waking the gaming PC"
  - "Couldn't open {title}"
- **Reduced motion, or motion level "fades":** every transition becomes a plain opacity fade of the same total length, with the same readiness rules.
- **Never touch the real gaming PC or GPU while testing** (Daniele, 2026-11-05). Backend launch tests use `FakeClient`; the VM spikes never call gpu-manager or stream.
- **Commits:**
  - Conventional, one topic each: `feat|fix(web|backend|shell|nix)`, `docs` or `chore`.
  - Describe what was achieved, not code names.
  - End each message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
  - No merging or pushing without Daniele's OK.

## Review Focus

1. **Back pressed during the rush** (after the commit has started, before content shows): lands cleanly on home or the details page. No player stays mounted and no window is revealed. Test `transition_test::back_during_commit_returns_home_and_unmounts` (Task 2).
2. **Readiness arriving before the lift finishes:** goes straight from lift to rush, with no hold frame. Test `transition_test::ready_before_lift_done_skips_hold` (Task 2).
3. **A live rows update mid-transition:** home doesn't re-render under the motion, and the update applies afterwards. Test `app_state_test::rows_deferred_while_transition_active` (Task 5).
4. **A second game started within the grace period:** the first game's pending release must not delete the new claim on the same VM. Test `test_launch::test_new_start_on_same_vm_cancels_pending_release` (Task 6).
5. **An Android app that isn't installed or never draws:** the client gets a failure line, not a hang, and the UI shows an error with Back. Tests: `app_ready::tests::reply_parsing` (Task 9), and the VM check in Task 10.

---

## Part 0: Spikes

### Task 1: Prove readiness and window layering in the VM

**Files:**
- Create: `docs/superpowers/notes/2026-11-launch-spikes.md`
- Copy: the mockup `transition-v3.html` and its art into `docs/superpowers/specs/assets/launch-transitions/`

These are spikes, not TDD. Record each result in the notes file with its commands and output. Later tasks citing "S1" or "S2" use these results.

**Environment:** the VM harness from memory `android-waydroid-spike.md`, which runs Plasma with Waydroid. **No streaming, and no gpu-manager.**

- [ ] **S1a, the Android "drawn" signal:**
  1. Launch SVT Play (`se.svt.android.svtplay`) and Aurora (`com.aurora.store`) with `am start -W --windowingMode 1 -n <component>`.
  2. Record `Status`, `LaunchState`, `TotalTime` and `WaitTime`.
  3. Meanwhile, poll `waydroid shell -- dumpsys window windows` every 100 ms. Record when the app's window reports `mDrawState=HAS_DRAWN`, or `isReadyForDisplay()=true`.
  4. Decide which signal fires after the first non-blank frame. Prefer `am start -W` if it is late enough.
- [ ] **S1b, the first frame:** capture screenshots every 100 ms from launch (`spectacle -b -n -o`). Record what is drawn first: Android's starting window in the app's colour, black, or content. Decide whether the colour handoff needs a fade.
- [ ] **S1c, icons:** record where Waydroid exports app icons for the kiosk user (expected `~/.local/share/waydroid/data/icons/<package>.png`), their size, and whether the backend's service user can read them.
- [ ] **S2a, kiosk above new windows:** with the shell running, set the main window always on top, using a temporary debug command or KWin scripting over `qdbus`. Then launch an Android app. **Check:**
  - The app opens behind the kiosk, under the `fsplevel 0` and fullscreen rules in `scripts/kde-remote-setup.sh`.
  - Hiding the kiosk reveals the app fullscreen and focused.
  - Remote input still reaches the kiosk while it is on top.
- [ ] **S2b, Moonlight's window:** repeat S2a with `moonlight stream 192.0.2.1 x`, an unreachable test address. Only window placement is checked.
- [ ] **S2c (only if S2a fails):** a KWin script holds new `waydroid.*` or `moonlight` windows at `opacity = 0` until a D-Bus call. Record which approach works.
- [ ] **Gate:** if neither S1 nor S2 gives a usable mechanism, stop and bring the findings to Daniele before Tasks 9–11.
- [ ] **Commit:** `docs: record how launches can tell when an app is ready`

---

## Part A: Web foundations

### Task 2: Transition state machine

**Files:**
- Create: `web/src/transition.rs`
- Modify: `web/src/lib.rs` (`pub mod transition;`)
- Test: `web/tests/transition_test.rs`

**Produces:**

```rust
pub enum Kind { Film, Game, App }
pub enum Phase { Idle, Lifting, Holding, Committing, Content, Failed(String) }
pub enum Event { Pressed(Kind), LiftDone, Ready, CommitDone, Back, Timeout, Failed(String) }
pub enum Effect { StartLoad, StartLift, ShowWaiting, StartCommit, RevealContent, AbortLoad, ReturnHome, ShowError(String) }
pub struct Transition { pub kind: Kind, pub phase: Phase, ready: bool, lifted: bool }
impl Transition { pub fn idle() -> Self; pub fn step(&mut self, ev: Event) -> Vec<Effect>; }
pub fn timeout_ms(kind: Kind) -> u32; // Film 45_000, App 30_000, Game 120_000
```

- [ ] **Step 1: Write the failing tests.** These are plain `#[wasm_bindgen_test]`s.
  - `pressed_starts_load_and_lift_together`: `Pressed(Film)` → `[StartLoad, StartLift]`, phase `Lifting`.
  - `ready_before_lift_done_skips_hold`: Pressed, Ready, LiftDone → the last step returns `[StartCommit]`, phase `Committing`.
  - `lift_done_before_ready_holds`: Pressed, LiftDone → `[ShowWaiting]`, phase `Holding`. Then Ready → `[StartCommit]`.
  - `commit_done_reveals`: CommitDone → `[RevealContent]`, phase `Content`.
  - `back_while_holding_aborts`: Back while `Holding` → `[AbortLoad, ReturnHome]`, phase `Idle`.
  - `back_during_commit_returns_home_and_unmounts`: Back while `Committing` → `[AbortLoad, ReturnHome]`, phase `Idle`.
  - `timeout_while_holding_shows_error`: Timeout → `[ShowError(_)]`, phase `Failed`.
  - `ready_while_idle_is_ignored`: Ready while `Idle` → `[]`.
  - `timeouts_per_kind`: Film 45 000, App 30 000, Game 120 000.
- [ ] **Step 2: Run the tests and confirm they fail.** Run: `cd web && nix develop ..#default -c cargo test --target wasm32-unknown-unknown --test transition_test` (with `GECKODRIVER` from nix). Expected: a compile error.
- [ ] **Step 3: Implement `step` as one `match (phase, event)`.** Any pair not listed returns `[]` and leaves the phase unchanged.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit:** `feat(web): decide launch transitions from real readiness, not timers`

### Task 3: Motion helpers

**Files:**
- Create: `web/src/motion.rs`
- Modify: `web/Cargo.toml`, adding the `web-sys` features `Animation`, `KeyframeAnimationOptions`, `KeyframeEffect`, `MediaQueryList`, `DomRect` and `HtmlImageElement`
- Test: `web/tests/motion_test.rs`

**Produces:**

```rust
pub enum Level { Full, Fades }
pub fn level() -> Level; // Fades if (prefers-reduced-motion: reduce) or window.__HOMEPLAYER_MOTION__ == "fades"
pub struct Rect { pub left: f64, pub top: f64, pub width: f64, pub height: f64 }
pub fn rect_of(el: &web_sys::Element) -> Rect;
pub async fn animate(el: &web_sys::Element, keyframes: &[&[(&str, &str)]], ms: u32, easing: &str) -> bool; // false if cancelled
pub async fn decoded(src: &str) -> bool;
pub const LIFT_MS: u32 = 450; pub const RUSH_MS: u32 = 550; pub const FADE_UP_MS: u32 = 300;
pub const LIGHTS_MS: u32 = 450; pub const FLOOD_MS: u32 = 520;
pub const EASE_OUT: &str = "cubic-bezier(.16,1,.3,1)"; pub const EASE_IN: &str = "cubic-bezier(.55,0,.9,.4)";
pub const EASE_INOUT: &str = "cubic-bezier(.7,0,.2,1)";
```

- [ ] **Step 1: Write the failing tests:**
  - `animate_resolves_true_when_finished`: a 10 ms opacity animation resolves `true`.
  - `animate_resolves_false_when_cancelled`: cancelling it through `el.get_animations()` resolves `false`.
  - `level_is_fades_when_flag_set`: with the flag `"fades"` → `Fades`; with the flag deleted → `Full`.
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement.** Use `animate_with_keyframe_animation_options` with `fill: "forwards"`, and await `anim.finished()`. An `Err` returns `false`.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit:** `feat(web): animate with the compositor and honour reduced motion`

---

## Part B: Films and episodes

### Task 4: The player can load held, say when it's ready, and start from zero

**Files:**
- Modify: `web/src/components/player_view.rs` (props l.26, `on_loadedmetadata` l.167, `on_playing` l.180, markup l.391)
- Modify: `web/src/player.rs` (`attach_source` l.185)
- Test: `web/tests/player_view_test.rs`

**Produces** these optional `PlayerView` props. Without them, behaviour is unchanged.
- `held: Option<Signal<bool>>`: while true, the video loads to the start position without playing or showing. Autoplay is off, and `.player-scrim` gets the class `held` (opacity 0, pointer-events none). When it turns false, call `video.play()`.
- `on_ready: Option<Callback<()>>`: fires once, on the first `canplay` after the start position is applied.
- `from_start: bool` (default false): ignores `resume_ticks` and any resume override, and starts at 0.

- [ ] **Step 1: Write the failing tests.** Use the existing mount helper and stub source.
  - `held_player_is_hidden_and_paused`
  - `on_ready_fires_once_after_canplay`: `canplay` dispatched twice → the callback count is 1.
  - `releasing_hold_plays`
  - `from_start_ignores_resume`: with `resume_ticks` of 600 s and `from_start` → the start position is 0.
- [ ] **Step 2: Run the tests and confirm they fail:** `… --test player_view_test`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and confirm they pass**, along with the existing `player_view_test` and `player_test`.
- [ ] **Step 5: Commit:** `feat(web): let a film load out of sight and say when it can start`

### Task 5: Full-screen details page and the film flow

**Files:**
- Create: `web/src/components/details_page.rs`
- Modify:
  - `web/src/components/mod.rs`
  - `web/src/components/series.rs` (`SeriesScreen` l.420, `opening_season` l.336)
  - `web/src/lib.rs`:
    - `activate_item` l.231
    - hero `on_play` l.1148
    - `on_rows` l.464
    - back handler l.508, and input Back l.798
    - view
  - `web/styles/app.scss`
- Test: `web/tests/details_page_test.rs`, `web/tests/app_state_test.rs`, `web/tests/series_test.rs`

**Consumes:** `Transition` (Task 2), `motion` (Task 3), the new `PlayerView` props (Task 4).

**Produces:**

```rust
pub enum PlayFrom { Resume, Start }
#[component] pub fn DetailsPage(item: Item, base: String, from: Option<motion::Rect>,
    on_play: Callback<PlayFrom>, on_close: Callback<()>,
    #[prop(optional)] on_series: Option<Callback<(String, Option<i32>)>>) -> impl IntoView;
pub fn resume_label(progress: Option<f64>, runtime_minutes: Option<u64>) -> Option<String>;
pub const DETAILS_SCOPE: &str = ".details-page";
// series.rs: SeriesScreen gains #[prop(optional)] initial_season: Option<i32>
pub fn opening_season(detail: &SeriesDetail, wanted: Option<i32>) -> usize; // wanted wins when it exists, else next-up
// lib.rs state
details: RwSignal<Option<(Item, Option<motion::Rect>)>>
transition: RwSignal<transition::Transition>
```

**Layout (from the mockup):**
- **Poster slot:** left 16.4rem, top 26rem, width 30rem, portrait 2:3. Episodes use a 16:9 slot 48rem wide.
- **Backdrop:** the right 78% of the screen, masked towards the left and bottom, opacity .75.
- **Text column:** left 52rem (70rem for episodes), top 26rem.
- **Waiting:** the poster is centred at 64% of the screen height, with "Starting" 2.6rem below it.
- **Rush:** scale to `max(W/w, H/h) * 1.7` with brightness going to 0, over black.

**Episodes:**
- The slot shows `poster_url` (the still), with the series logo from `logo_url`.
- The title line reads `S{season} · E{episode} · {title}`.
- Go to series calls `on_series((series_id, season))`, which opens `SeriesScreen` with `initial_season`.

- [ ] **Step 1: Write the failing tests:**
  - `film_page_shows_resume_and_start`: progress 0.42 and runtime 104 → "Resume from 43:41" and "Play from the beginning". Resume has `data-nav="resume"` and is focused.
  - `film_without_progress_shows_play_only`: only "Play".
  - `episode_page_shows_still_and_go_to_series`: the slot shows `poster_url`, and Go to series calls `on_series(("abc", Some(2)))`.
  - `resume_label_formats`: `(Some(0.5), Some(120))` → "Resume from 1:00:00"; `(Some(0.0), _)` → None; `(None, _)` → None.
  - `series_test::opening_season_prefers_wanted`: `Some(3)` → index 2; `Some(9)` → next-up.
  - `app_state_test::select_on_film_opens_details_not_player`
  - `app_state_test::rows_deferred_while_transition_active`: rows don't change while `Holding`, and the deferred rows apply once on `Idle`.
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement `DetailsPage`.**
  - On mount with `from`: decode the image, then move the flyer from `from` to the slot over `LIFT_MS` with `EASE_OUT`.
  - The page fades in over 380 ms, starting 80 ms later. Home fades out over 300 ms.
  - With `Level::Fades`, cross-fade only.
- [ ] **Step 4: Wire `lib.rs`.**
  - **Select on a Movie or Episode** opens `details` with the card's rect. The DetailOverlay stays for Upcoming items and for app details.
  - **Play(from):**
    1. Step `Pressed(Film)`.
    2. StartLoad mounts `PlayerView { held: true, on_ready: Ready, from_start }`.
    3. StartLift moves the flyer to the waiting spot and fades the page.
    4. Holding shows "Starting" and starts the `timeout_ms(Film)` timer.
    5. StartCommit runs the rush, then CommitDone.
    6. RevealContent unholds the player and fades it up over `FADE_UP_MS`.
  - **Back:**
    - While holding or committing: abort and return home.
    - On the page: reverse the flyer to the card's current rect, then close.
  - **Hero Play:** the same as Play(Resume) from the hero art's rect, skipping the page.
  - **Defer rows:** keep the newest rows in `pending_rows` while the phase isn't `Idle` or `Content`.
- [ ] **Step 5: Run the tests and confirm they pass**, along with the whole suite (`nix develop -c just test-web`). Update the existing tests that expected Select to play at once (`app_state_test`, `dispatch_test`).
- [ ] **Step 6: Check by eye.**
  - Run `trunk serve` on :8085 with the backend on :9600, in headless Firefox (memory `web-e2e-harness.md`).
  - Wrap `fetch` to drop `/report`, so real resume points don't move.
  - Take frames at 0.2, 0.6 and 1.4 s, and confirm the same poster stays on screen throughout.
- [ ] **Step 7: Commit:** `feat(web): open films and episodes on a full-screen page and go in through the poster`

---

## Part C: Games

### Task 6: Backend keeps the claim after Back

**Files:**
- Modify: `backend/home_player/launch.py` (`_Session` l.42, `LaunchManager` l.52, `_emit` l.79, `start` l.91, `cancel` l.130)
- Modify: `backend/home_player/main.py` (routes near l.556)
- Test: `backend/tests/test_launch.py`, `backend/tests/test_launch_endpoints.py`

**Produces:**
- `CLAIM_GRACE_S = 600.0`, and `LaunchManager.__init__(…, grace: float = CLAIM_GRACE_S)`.
- `async def leave(self, item_id) -> bool`:
  - If the claim was granted, or the phase is past `pending_confirmation`: keep the claim, schedule `delete_claim(vm)` after `grace`, and return True.
  - Otherwise, behave like `cancel` and return False.
- `start` cancels any scheduled release for the same vm.
- `cancel` cancels a scheduled release and deletes the claim straight away, even when the session is already `ready`.
- `_emit` adds `"profile"` and `"release_at"` (epoch seconds or null).
- `POST /games/{item_id}/launch/leave` returns 204 if the claim is kept, 404 if there's no session, and 200 `{"released": true}` if it fell back to cancelling.
- The releases are kept in `self._releases: dict[str, asyncio.Task]`, and `aclose` cancels them.

- [ ] **Step 1: Write the failing tests** (`FakeClient`, `collector`, `poll_until`, `DOC_READY`):
  - `test_leave_after_ready_keeps_claim_then_releases`: with `grace=0.05`.
  - `test_leave_while_pending_confirmation_cancels`
  - `test_new_start_on_same_vm_cancels_pending_release`
  - `test_cancel_after_ready_releases_now`
  - `test_emit_carries_profile_and_release_at`: `profile == "Q-8C"`.
  - `test_leave_route`: 204 and 404.
- [ ] **Step 2: Run the tests and confirm they fail:** `cd backend && uv run pytest tests/test_launch.py tests/test_launch_endpoints.py -q`
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and confirm they pass**, along with the full `uv run pytest -q`.
- [ ] **Step 5: Commit:** `feat(backend): keep the gaming PC ready for a while after backing out of a game`

### Task 7: The game page claims on open, shows the PC's state, and the pill

**Files:**
- Modify:
  - `web/src/components/details_page.rs`: add the `game` prop and the game variant
  - `web/src/api.rs`
  - `web/src/lib.rs`
  - `web/src/launch_flow.rs`
  - `web/src/model.rs`: `LaunchSession` gains `profile: Option<String>` and `release_at: Option<f64>`, both `serde(default)`
- Create: `web/src/components/pc_pill.rs`
- Test: `web/tests/details_page_test.rs`, `web/tests/launch_flow_test.rs`, `web/tests/games_flow_test.rs`

**Consumes:** `DetailsPage` (Task 5), and the backend's `leave`, `profile` and `release_at` (Task 6).

**Produces:**

```rust
pub struct GameExtras { pub session: Signal<Option<LaunchSession>>, pub warm_profile: Signal<Option<String>>,
    pub on_install: Callback<()>, pub on_cancel_install: Callback<String>, pub on_source: Option<Callback<String>>,
    pub on_profile: Callback<String> }
// DetailsPage gains #[prop(optional)] game: Option<GameExtras>
pub fn pc_status_line(session: Option<&LaunchSession>, now_s: f64, waking_since_s: Option<f64>) -> Option<String>;
pub fn profile_mismatch(item_profile: &str, warm: Option<&str>) -> bool;
pub async fn launch_leave(base: &str, item_id: &str) -> Result<(), String>;
pub fn classify_launch_msg(active: Option<&str>, msg: &LaunchSession, play_pressed: bool) -> LaunchMsgAction;
#[component] pub fn PcPill(session: Signal<Option<LaunchSession>>) -> impl IntoView;
```

**Countdown:** remaining = `max(0, 90 - (now - waking_since))`, where `waking_since` is the first `waking_vm` message. Other phases show no number.

- [ ] **Step 1: Write the failing tests:**
  - `pc_status_line_waking`: 20 s into waking → "Getting the gaming PC ready · about 70 s".
  - `pc_status_line_ready`: "Gaming PC ready".
  - `profile_mismatch_cases`: `("Q-24C", Some("Q-8C"))` → true; equal → false; `None` → false.
  - `classify_ready_waits_for_play`: before Play → `Show`; after Play → `Dispatch`.
  - `game_page_shows_mismatch_text`: the exact copy.
  - `games_flow_test::back_from_game_page_calls_leave_and_shows_pill`
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement.**
  - **Opening a game page** calls `start_launch(.., show_overlay: false)`.
  - **The GPU picker** saves the choice with `put_gpu_profile`, then re-claims with `launch_game(base, id, Some(profile), false)`.
  - **Play** sets `play_pressed`. If the session is already `ready`, it dispatches the held action.
  - **`pending_confirmation` or `app_running`** shows the existing prompt buttons on the page.
  - **Back** calls `launch_leave`, and the pill shows on home.
- [ ] **Step 4: Run the tests and confirm they pass**, along with the full web suite.
- [ ] **Step 5: Commit:** `feat(web): start getting the gaming PC ready as soon as a game's page opens`

### Task 8: Spotlight launch screen and lights down

**Files:**
- Modify:
  - `web/src/components/launch_overlay.rs`: keep every phase branch and `data-nav`
  - `web/src/lib.rs`
  - `web/styles/app.scss`
  - `shell/src-tauri/src/stream.rs`: `LIVE` turns true on `Started`, not at spawn
- Test: `web/tests/launch_overlay_test.rs`, and a unit test in `stream.rs`

**Consumes:**
- `Transition` with `Kind::Game` (Task 2)
- `StreamEvent::Started`, already wired at `lib.rs` l.412
- `pc_status_line` (Task 7)

**Produces:**
- `LaunchOverlay` gains `#[prop(optional)] poster: Option<String>`.
- In the shell, `stream::is_live()` is false between spawn and the first started line.

**Layout:**
- The poster sits at left 34rem, top 24rem, 40×60rem, with the glow `0 0 14em #fff9ec26`.
- The text sits at left 80rem.
- The hint "Back to pick another game. The PC keeps waking." shows only during `waking_vm`.

- [ ] **Step 1: Write the failing tests:**
  - `spotlight_shows_poster_and_waking_hint`
  - `no_hint_after_waking`
  - shell `stream::tests::not_live_until_started`, with the fake child `sh -c 'sleep 0.2; echo "Received first video packet"; sleep 0.2'`
- [ ] **Step 2: Run the tests and confirm they fail.**
  - Web: `… --test launch_overlay_test`
  - Shell: `cd shell/src-tauri && nix develop ../..#default -c cargo test stream`. Build `web/dist` first if it's missing.
- [ ] **Step 3: Implement.**
  - **Lights down:** everything except the flyer fades to 0 over `LIGHTS_MS`, leaving black.
  - **The flyer** glides to the spotlight rect over 520 ms with `EASE_INOUT`.
  - **On `Started`:** Ready → rush to 1.7× the screen with brightness 0 → CommitDone → the reveal from Task 9.
- [ ] **Step 4: Run the tests and confirm they pass**, along with the web suite and both shell crates.
- [ ] **Step 5: Commit, as two commits:**
  - `fix(shell): keep the remote working until the game stream is actually up`
  - `feat(web): wait for a game in the spotlight and go in when the stream starts`

---

## Part D: Apps and the shell

### Task 9: The shell holds the kiosk in front, reveals content, and reports app readiness

**Files:**
- Modify:
  - `shell/src-tauri/src/commands.rs`
  - `shell/src-tauri/src/lib.rs` (register near l.117)
  - `shell/src-tauri/src/bridge/os_launcher.rs` (`exec` l.83)
  - `shell/src-tauri/src/bridge/bridge.js`
  - `web/src/bridge.rs`
  - `shell/src-tauri/src/windows.rs`: `go_home` also clears always-on-top
- Create: `shell/core/src/bridge/app_ready.rs`, `web/src/app_events.rs`
- Test: `app_ready::tests` in `app_ready.rs`, and `web/tests/bridge_test.rs`

**Produces:**

```rust
// shell core (app_ready.rs)
pub enum AppEvent { Ready, Failed(String) }
pub fn parse_reply(stdout: &str, exit: Option<i32>) -> AppEvent;
pub fn app_js_call(ev: &AppEvent) -> String; // window.__HOMEPLAYER_APP__ && window.__HOMEPLAYER_APP__({"event":"ready"}|{"event":"failed","reason":"…"})
// tauri
#[tauri::command] fn bridge_hold_front(app: AppHandle, hold: bool) -> Result<(), String>; // main.set_always_on_top(hold)
#[tauri::command] fn bridge_reveal(app: AppHandle) -> Result<(), String>;                // set_always_on_top(false), then main.hide()
// web
pub async fn hold_front(hold: bool); pub async fn reveal();
pub fn register_app_events(f: impl Fn(AppEvent) + 'static);
```

The S2 result decides how this works. If S2a failed, the same commands drive the S2c KWin script over D-Bus.

- [ ] **Step 1: Write the failing tests:**
  - `app_ready::tests::reply_parsing`:
    - `("ready\n", Some(0))` → Ready
    - `("failed not-installed\n", Some(1))` → `Failed("not-installed")`
    - `("", Some(1))` and `("", None)` → `Failed("no reply")`
  - `app_ready::tests::app_js_call_shapes`
  - `bridge_test::app_event_parsed`
- [ ] **Step 2: Run the tests and confirm they fail:** `cd shell/core && cargo test app_ready`, and `… --test bridge_test`.
- [ ] **Step 3: Implement.**
  - `exec` of `android-launch` pipes stdout, and a thread waits for the program to exit.
  - It evaluates `app_js_call(parse_reply(..))` on the main window, the way `stream.rs` does.
  - Other programs are unchanged.
- [ ] **Step 4: Run the tests and confirm they pass**, across both shell crates and web.
- [ ] **Step 5: Commit:** `feat(shell): hold the kiosk in front until an app or stream is ready, then reveal it`

### Task 10 (terranse): `android-launch` answers when the app has drawn

**Worktree:** `../terranse-wt-android-ready`

**Files:** `nix/roles/android.nix`:
- the handler (l.18–65) and client (l.67–73)
- `android-launch@` (l.143): `StandardOutput=socket`, `StandardError=journal`
- the backend's read access to the icons, from S1c

**Protocol:**
- The client sends one line: a package name, or `home`.
- The handler answers one line:
  - `ready`, once the S1a signal has fired
  - `failed not-installed`, `failed boot-timeout` or `failed draw-timeout` (after 25 s)
  - `ok`, for `home`
- The handler runs `trap '' PIPE`, so it keeps going even if the caller hangs up.
- The client reads the reply with `socat -t 30`, prints it, and exits 0 on `ready` or `ok`, and 1 otherwise.
- Package validation stays exactly as it is.

- [ ] **Step 1: Implement.**
- [ ] **Step 2: Evaluate:** `nix flake check --no-build`, and `nix eval .#nixosConfigurations.htpc.config.system.build.toplevel.drvPath`. Both must succeed without errors.
- [ ] **Step 3: Check in the VM**, built from both worktrees:
  - SVT Play prints `ready` after its window has drawn.
  - `com.example.missing` prints `failed not-installed` and exits 1.
  - A call from another user gets permission denied.
  - A caller that hangs up at once still gets the app opened.
- [ ] **Step 4: Commit:** `feat(nix): tell the kiosk when an Android app has actually appeared`

### Task 11: App icons and the colour flood

**Files:**
- Modify:
  - `backend/home_player/providers/waydroid.py`: `_item` l.36 sets `poster_url = f"/waydroid-icon/{package}"` when the icon exists
  - `backend/home_player/main.py`: `GET /waydroid-icon/{package}`
  - `web/src/lib.rs`
  - `web/styles/app.scss`
- Create: `web/src/components/app_launch.rs`
- Test: `backend/tests/test_waydroid.py`, `web/tests/app_launch_test.rs`

**Backend:**
- The provider config gains `icon_dir`, defaulting to the S1c path.
- The route serves `{icon_dir}/{package}.png`, after checking the name against `_PACKAGE`. It returns 404 on a mismatch or a missing file.

**Web:**

```rust
pub fn app_colour(rgba: &[u8]) -> Option<(u8, u8, u8)>; // via art::palette_from_pixels; None if no clear colour
#[component] pub fn AppLaunch(item: Item, from: motion::Rect, colour: String, on_back: Callback<()>) -> impl IntoView;
```

**Motion:**
- **Icon:** glides to an 18rem square centred 4rem above the middle, over `FLOOD_MS` with `EASE_INOUT`.
- **Colour:** its clip-path grows from the card's `inset()`, with 1.8rem rounded corners, to `inset(0)`.
- **Spinner:** fades in 6rem below the icon after 200 ms if the app isn't ready.
- **Press:** calls `hold_front(true)`.
- **`AppEvent::Ready`:** calls `reveal()`.
- **`Failed`, or `timeout_ms(App)`:** shows "Couldn't open {title}" with Back.
- **Back:** calls `hold_front(false)`, then goes home along the existing `go_home` path.
- **Fallback colour:** home's `--a1`.

- [ ] **Step 1: Write the failing tests:**
  - `test_waydroid_icon_route`: 200 `image/png`; `../etc` → 404; a missing icon → 404.
  - `test_item_has_icon_when_present`: with an icon, `poster_url` is set; without one, it's None.
  - `app_colour_picks_dominant`: 90% `#1d4d33` → `Some((29,77,51))`; all transparent → None.
  - `app_launch_failed_shows_error`: "Couldn't open SVT Play", and Back with `data-nav="back"`.
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests and confirm they pass**, along with the full backend and web suites.
- [ ] **Step 5: Check end to end in the VM.**
  - With the remote, select SVT Play, then Aurora.
  - Frames should show the icon glide, the colour flood and the spinner, then the app, with no black frame.
  - Back returns home.
- [ ] **Step 6: Commit, as two commits:**
  - `feat(backend): show Android apps with their own icons`
  - `feat(web): open Android apps the way Android does, from the icon`

---

## Part E: The item menu

### Task 12: Long press and Info open the menu

**Files:**
- Modify:
  - `web/src/input.rs`
  - `web/src/lib.rs` (Info, at l.963 and l.938, opens `context_item` instead of `open_details`)
  - `web/src/components/context_menu.rs`
  - `web/src/api.rs`
  - `backend/home_player/providers/jellyfin.py` (beside `report_playback` l.467)
  - `backend/home_player/main.py`
- Test: `web/tests/input_test.rs`, `web/tests/remote_menus_test.rs`, `backend/tests/test_jellyfin.py`, `backend/tests/test_items_endpoints.py` (create)

**Web:**

```rust
pub const LONG_PRESS_MS: u32 = 500;
pub enum Press { Short, Long }
pub fn classify_press(held_ms: u32) -> Press;
// Select fires on keyup when Short; Menu fires when 500 ms elapse with the key still down (that keyup is then ignored)
// ContextMenu gains on_watched: Option<Callback<bool>>, on_remove_resume: Option<Callback<()>>, on_cancel_waking: Option<Callback<()>>
pub async fn set_played(base: &str, item_id: &str, played: bool) -> Result<(), String>; // POST|DELETE /items/{id}/played
pub async fn reset_resume(base: &str, item_id: &str) -> Result<(), String>;             // POST /items/{id}/resume/reset
```

**Backend:**
- `JellyfinProvider.set_played(id, played)` sends a POST to `/UserItems/{id}/UserData?userId=…` with `{"Played": played}`.
- `reset_position(id)` sends the same POST with `{"PlaybackPositionTicks": 0}`.
- Both then refresh, as `POST /refresh` does.
- The routes take the full id `jellyfin:{type}:{id}` and return 204, or 404 for other providers.

**Menu entries:**
- "Mark as watched" or "Mark as unwatched", for movies, episodes and series.
- "Remove from Continue Watching", when the item is in that row or `progress > 0`.
- "Cancel waking the gaming PC", while the pill is showing.
- The menu closes after an action. The air mouse's right click still opens it.

- [ ] **Step 1: Write the failing tests:**
  - `classify_press_threshold`: 499 → Short, 500 → Long.
  - `long_select_opens_menu_not_select`
  - `info_opens_menu`
  - `menu_shows_watched_entries`
  - `test_set_played_posts_user_data`
  - `test_reset_position_posts_zero`
  - `test_played_routes`: POST and DELETE → 204, a `waydroid:` id → 404.
- [ ] **Step 2: Run the tests and confirm they fail.**
- [ ] **Step 3: Implement.** Holding an arrow must still repeat. Whether the real remote sends repeats for a held Select is checked in Task 13.
- [ ] **Step 4: Run the tests and confirm they pass**, along with the full web and backend suites.
- [ ] **Step 5: Commit, as two commits:**
  - `feat(backend): let the TV mark things watched and clear a resume point`
  - `feat(web): hold Select or press Info for a card's menu`

---

## Part F: Hardware acceleration and the real box

### Task 13: WebKit compositing on, with a fades fallback

**Files:**
- Modify:
  - `nix/shell.nix` l.122: drop `WEBKIT_DISABLE_COMPOSITING_MODE`, and add `--set-default HOMEPLAYER_MOTION "full"`
  - `systemd/home-player-shell.service` l.13
  - `nix/modules/home-manager.nix` l.49
  - `shell/src-tauri/src/bridge/inject.rs`
- Test: the `inject.rs` unit test

**Produces:**
- `HOMEPLAYER_MOTION` (`full` or `fades`) is injected as `window.__HOMEPLAYER_MOTION__`.
- The documented fallback is `WEBKIT_DISABLE_COMPOSITING_MODE=1` plus `HOMEPLAYER_MOTION=fades`.

- [ ] **Step 1: Write the failing test** `inject::tests::motion_flag_injected`.
- [ ] **Step 2: Run it, implement, and confirm it passes:** `cd shell/src-tauri && nix develop ../..#default -c cargo test inject`
- [ ] **Step 3: Commit:** `feat(nix): draw the TV interface with the graphics card`
- [ ] **Step 4: Whole-branch review** by a fresh reviewer, then fix what it finds.
- [ ] **Step 5: Check on the real HTPC, with Daniele.** Don't start a game stream. Check:
  - a film, by remote and by air mouse
  - an episode, then Go to series
  - SVT Play and Aurora
  - the game page and spotlight, only if Daniele allows a GPU claim that day

  Watch for stutter, black windows, and WebKit errors in `journalctl --user -u home-player-shell`. If it's unstable, apply the fallback and record why next to the setting.
- [ ] **Step 6: Merge, after Daniele's OK.**
  1. Merge home-player and push.
  2. In terranse: rebase onto `origin/main`, run `nix flake update home-player`, check, merge and push.

## Verification

- **Web:** `nix develop -c just test-web`, with `GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver`.
- **Backend:** `cd backend && uv run pytest -q`
- **Shell:** `cargo test` in `shell/core`, and in `shell/src-tauri` inside `nix develop`.
- **terranse:** `nix flake check --no-build`
- **The Review Focus tests:** all five named tests must exist and pass.
- **By eye:**
  - headless Firefox frames, for films (Task 5)
  - the VM, for apps (Task 11)
  - the real HTPC (Task 13)

## Spec coverage

| Spec section | Task |
|---|---|
| Films and episodes, details first, Play into the poster, Hero Play | 4, 5 |
| Episode still and Go to series | 5 |
| Games: claim on open, status line, GPU re-claim, mismatch, Back keeps the claim, pill | 6, 7 |
| Spotlight, real phases, prompts on the page | 7, 8 |
| Apps: icon, colour flood, spinner, readiness, fallback colour | 1, 9, 10, 11 |
| Item menu | 12 |
| Readiness signals and window layering | 1, 4, 8, 9, 10 |
| Smoothness: acceleration, cheap properties, decode first, deferred rows, reduced motion | 3, 5, 13 |
