# Game exit place, controller test panel, Swedish keyboard — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Quitting a game lands where it was launched from; the launch screen's pad check-in becomes a live "your controller works" panel for pads, keyboards and mice; the gaming PC gets a US/Swedish layout on Meta+Space.

**Architecture:** (1) the in-game menu brings the homescreen forward instead of sending it Home. (2) The shell's evdev readers classify each device and report every control press/release (and stick/mouse motion) to the web as `__HOMEPLAYER_PAD__` events; the web keeps per-device state and draws an outline per device with the live control lit. (3) sway's keyboard input config in terranse, plus Moonlight capturing system keys.

**Tech Stack:** Rust (Tauri shell, `shell/core` pure logic), Leptos/wasm web, SCSS, Fluent locales, Ansible/Jinja (terranse).

**Spec:** `docs/superpowers/specs/2026-11-21-game-exit-pads-keyboard-design.md`

## Global Constraints

- The air-mouse remote **ZhenYe Tech BLE Remote, USB 1915:1001** (all three of its nodes) is never shown in the panel.
- Presses keep steering the UI exactly as today; the panel only watches.
- No events go to the page while a stream is live (`stream::is_live()`), as today for `Pressed`.
- All user-facing strings in both `locales/en` and `locales/sv` (Swedish is the household default).
- Remote/overlay **Home** key still goes to the homescreen start; only the menu's quit/"Home Player" keep place.
- Tests: shell `cd shell && cargo test`; web `GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver just test-web` (or a single `--test <name>`).

## Facts found on the live HTPC (2026-11-21)

- Pads seen: `Microsoft X-Box 360 pad` 045e:028e on USB (`usb-…-4/input0`, P1 every boot — a 2.4 GHz receiver in X-input mode, present even with its pad off) and `8BitDo SN30 Pro+` over Bluetooth (P2, comes and goes). **This is the "irregular second controller".** Hence *my call, deviating from the spec*: every device — pads too — appears in the panel only once it has sent input during this launch. A receiver with no pad on never shows.
- Keyboards/mice present: `Logitech USB Receiver Keyboard` 046d:c545, `Logitech G305` 046d:4074, `Logitech G502` 046d:407f, plus non-keyboards (Power/Sleep Button, Video Bus, HP WMI hotkeys, PCBeep, ALSA jacks, DP-1 CEC, Plantronics BT600 headset) that must not count.

## Review Focus

1. A device that sends input then disconnects mid-launch → its tile stays (dimmed) rather than vanishing and reflowing; reconnecting relights it. (Task 4 test `a_device_that_leaves_stays_dimmed`.)
2. A resting stick drifting a little → no flicker: deadzone 0.2 at the shell. (Task 2 test `stick_inside_deadzone_is_centred`.)
3. A held button while the launch ends and the next one starts → the next launch starts with nothing lit and no devices shown. (Task 4 test `new_launch_forgets_devices_and_held`.)
4. Non-keyboard key devices (Power Button, Video Bus, headset with KEY_VOLUMEUP) → never a keyboard. (Task 2 test `buttons_and_headsets_are_not_keyboards`.)
5. Mouse motion flooding `window.eval` → coalesced to ≤ 20 events/s per device at the shell. (Task 3, checked live in Task 6.)

---

### Task 1: The in-game menu keeps the homescreen's place

**Files:**
- Modify: `web/src/components/system_overlay.rs` (`end_stream_and_go_home`, its callers for "Quit game → Home Player" and the menu's "Home Player" button)
- Test: `web/tests/overlay_test.rs` (or `remote_menus_test.rs`, whichever already drives the Game overlay's buttons)

**Interfaces:**
- Consumes: `bridge::end_stream()`, `bridge::bring_front()` (exists, `web/src/bridge.rs:128`).
- Produces: `async fn end_stream_and_come_back()` replacing `end_stream_and_go_home`.

- [ ] **Step 1: Write failing test** `quitting_a_game_brings_the_homescreen_back_as_it_was`: with a stub bridge object on `window.__HOMEPLAYER_BRIDGE__`-equivalent (follow the stub pattern in `web/tests/bridge_test.rs`) recording calls, open the Game overlay, choose Quit game → home; assert the recorded calls contain `endStream` then `bringFront` and **not** `goHome`. Same for the menu's "Home Player" button: `endStream`, `bringFront`, no `goHome`. Overlay's own Home key still records `goHome`.
- [ ] **Step 2: Run it, expect FAIL** (records `goHome`).
- [ ] **Step 3: Implement** — rename to `end_stream_and_come_back`, call `bridge::bring_front().await` instead of `go_home`. Update doc comments (they say "to the homescreen"; now "back to the homescreen as it was left").
- [ ] **Step 4: Check the page side keeps state.** Read the `StreamEvent::Ended` handler and `Launcher::stream_ended`/`lights_up` (`web/src/lib.rs` ~1185, `launcher.rs` ~495): confirm nothing calls `choose_section`, clears `browse_*`, `library_kind`, filter/sort signals or `focus`. Add a test in `web/tests/games_flow_test.rs` `a_game_ending_keeps_the_library_and_its_filters` if a harness for stream events exists there; otherwise note it for Task 6 live check.
- [ ] **Step 5: Run web tests for the touched files, expect PASS.**
- [ ] **Step 6: Commit** `fix(web): quitting a game brings back the view it was started from`

### Task 2: Shell core — device kinds, controls, and the new pad events

**Files:**
- Modify: `shell/core/src/input/pads.rs` (keep `PadSlots`; replace `is_press`/`PadEvent`)
- Test: same file's `mod tests`

**Interfaces (Produces):**
```rust
pub enum Family { Pad, Keyboard, Mouse }                 // json: "pad" | "keyboard" | "mouse"
pub enum DeviceType { Xbox, PlayStation, Nintendo, Generic, Keyboard, Mouse } // json lowercase
pub struct Device { pub family: Family, pub slot: u8, pub kind: DeviceType }  // id = "<family>:<slot>"
pub enum Control {
    Button { name: &'static str, down: bool },          // pad buttons, key regions, mouse buttons
    Stick { name: &'static str, x: f32, y: f32 },       // "lstick" | "rstick", -1..1, y down positive
    Motion { dx: i32, dy: i32 },                        // mouse, coalesced
}
pub enum PadEvent { Connected(Vec<Device>), Input { family: Family, slot: u8, control: Control } }
pub fn pad_type(vendor: u16, product: u16, name: &str) -> DeviceType;
pub fn pad_button(code: u16) -> Option<&'static str>;
pub fn hat(axis_code: u16, value: i32) -> [(&'static str, bool); 2]; // e.g. HAT0X -1 → [("left",true),("right",false)]
pub fn key_region(code: u16) -> Option<&'static str>;
pub fn mouse_button(code: u16) -> Option<&'static str>;
pub fn stick(value: i32, min: i32, max: i32) -> f32;    // normalised, 0.0 inside deadzone 0.2
pub fn is_homescreen_remote(vendor: u16, product: u16) -> bool; // 1915:1001
pub fn is_keyboard(keys: &[u16]) -> bool;               // has KEY_A..KEY_Z and KEY_SPACE
pub fn is_mouse(keys: &[u16], rel: &[u16]) -> bool;      // BTN_LEFT + REL_X + REL_Y
impl PadEvent { pub fn to_json(&self) -> String }       // pad_js_call unchanged
```
JSON (exact):
- `{"kind":"connected","devices":[{"id":"pad:1","type":"xbox"},{"id":"keyboard:1","type":"keyboard"}]}`
- `{"kind":"input","id":"pad:1","control":"south","down":true}`
- `{"kind":"input","id":"pad:1","control":"lstick","x":0.42,"y":-1}` (2 decimals)
- `{"kind":"input","id":"mouse:1","control":"motion","dx":3,"dy":-1}`

Values:
- `pad_type`: vendor 045e → Xbox; 054c → PlayStation; 057e → Nintendo; 2dc8 (8BitDo) → Nintendo; else by name containing "xbox"/"x-box" → Xbox, "dualsense"/"dualshock"/"playstation" → PlayStation, "pro controller"/"joy-con" → Nintendo; else Generic.
- `pad_button` names: `south east west north` (by physical position — confirm BTN_NORTH 0x133/BTN_WEST 0x134 against `mapping.rs` and the live 8BitDo/X-input pads in Task 6), `l1 r1 l2 r2 l3 r3 select start home` for 0x136 0x137 0x138 0x139 0x13d 0x13e 0x13a 0x13b 0x13c. Hats → `up down left right`.
- `key_region`: `letters` (KEY_Q..P, A..L, Z..M rows), `numbers` (KEY_1..KEY_0, minus/equal, keypad digits), `function` (F1–F12, Esc), `navigation` (arrows, Home End PgUp PgDn Insert Delete), `modifiers` (L/R Shift Ctrl Alt Meta, CapsLock, Tab), `space`, `enter` (Enter, KP Enter, Backspace); anything else `None`.
- `mouse_button`: `left right middle side` (BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE/BTN_EXTRA).
- Triggers reported as ABS_Z/ABS_RZ (xpad) are `l2`/`r2` down when past half their range — handled in Task 3 using `stick`'s normalisation.

- [ ] **Step 1: Failing tests:** `vendors_name_the_pad` (045e:028e→Xbox, 2dc8:6002 "8BitDo SN30 Pro+"→Nintendo, 054c:0ce6→PlayStation, 1234:5678 "Generic"→Generic); `buttons_are_named_by_place` (0x130→south, 0x13c→home, 0x2ff→None); `hat_pushes_one_way_and_lets_go_both` (HAT0X −1 → left down, right up; 0 → both up); `keys_fall_in_regions` (KEY_A 30→letters, KEY_2 3→numbers, KEY_F5 63→function, KEY_UP 103→navigation, KEY_LEFTMETA 125→modifiers, KEY_SPACE 57→space, KEY_VOLUMEUP 115→None); `buttons_and_headsets_are_not_keyboards` (only KEY_POWER → false; KEY_VOLUMEUP+KEY_MUTE → false; A–Z+space → true); `stick_inside_deadzone_is_centred` (stick(1000,-32768,32767)==0.0; stick(32767,…)==1.0; stick(-32768,…)==-1.0); `the_homescreen_remote_is_known` (1915:1001 true, 046d:c545 false); `events_serialise_exactly` (the four JSON lines above).
- [ ] **Step 2: Run `cd shell && cargo test -p home-player-shell-core pads`, expect FAIL.**
- [ ] **Step 3: Implement** in `pads.rs`; drop `is_press` and the old `Pressed`/slots-only `Connected`.
- [ ] **Step 4: Run, expect PASS** (fix callers' compile errors in Task 3, or leave a temporary compile in the tauri crate broken only if Task 3 follows in the same branch before any push).
- [ ] **Step 5: Commit** `feat(shell): name each pad, key and button the TV sees`

### Task 3: Shell — read keyboards and mice too, and send every control

**Files:**
- Modify: `shell/src-tauri/src/input/gamepad.rs` (reader), `shell/src-tauri/src/lib.rs:69` (`PadWebSink`), `shell/src-tauri/src/commands.rs` (`bridge_gamepads` → returns devices)
- Test: `gamepad.rs` `mod tests` for pure helpers

**Interfaces:**
- Consumes: Task 2's functions and `PadSlots` (one instance per `Family`).
- Produces: `bridge_gamepads() -> Vec<DeviceJson>` serialising as the `devices` array above (`{"id","type"}`); web Task 4 calls it via `bridge::gamepads()`.

- [ ] **Step 1:** Device classification at open: skip `is_homescreen_remote`; pad if `is_gamepad` (BTN_SOUTH); else keyboard if `is_keyboard`; else mouse if `is_mouse`; else skip. Keyboards/mice keyed by the same `pad_id` (uniq/phys/node). Log one line per device: `input: reading {node} ({name}, {vendor:04x}:{product:04x}, uniq={uniq}, phys={phys}) as {family}:{slot}`.
- [ ] **Step 2:** Per event: pad EV_KEY value 0/1 → `Button` via `pad_button` (repeat 2 ignored); hat → two `Button`s from `hat`; ABS_X/Y → `lstick`, ABS_RX/RY → `rstick` normalised with the device's absinfo, sent only when a coordinate changes by ≥ 0.1 or returns to 0, and at most every 50 ms per stick (always send the return to centre); ABS_Z/ABS_RZ → `l2`/`r2` down/up crossing 0.5. Keyboard EV_KEY 0/1 → `Button` with `key_region` name. Mouse EV_KEY → `mouse_button`; EV_REL X/Y summed and flushed as one `Motion` at most every 50 ms. Directional `sink.emit` for pads unchanged.
- [ ] **Step 3:** `PadWebSink::emit` drops every `Input` while `stream::is_live()` (was: `Pressed`).
- [ ] **Step 4: Tests** for any pure throttle/coalesce helper you extract (e.g. `Coalesce::push(dx,dy,now) -> Option<(i32,i32)>`: `motion_is_flushed_at_most_every_50ms`, `a_stick_back_at_centre_is_always_sent`). Run `cd shell && cargo test`, expect PASS; `cargo clippy` clean.
- [ ] **Step 5: Commit** `feat(shell): watch keyboards and mice for the launch screen, never the remote`

### Task 4: Web — device state

**Files:**
- Modify: `web/src/pads.rs`, `web/src/bridge.rs` (`gamepads()` returns `Option<Vec<DeviceInfo>>`), `web/src/lib.rs:1120-1133` (registration/new-launch effect)
- Test: `web/tests/pads_test.rs` (rewrite)

**Interfaces (Produces):**
```rust
pub struct DeviceInfo { pub id: String, pub kind: String }   // kind = json "type"
pub enum PadEvent { Connected(Vec<DeviceInfo>), Button { id: String, control: String, down: bool },
                    Stick { id: String, control: String, x: f64, y: f64 }, Motion { id: String, dx: i32, dy: i32 } }
pub fn parse_pad_event(evt: &JsValue) -> Option<PadEvent>;
pub struct Pads { /* private */ }
impl Pads {
    pub fn apply(&mut self, e: PadEvent);
    pub fn new_launch(&mut self);
    pub fn shown(&self) -> Vec<Shown>;        // devices used this launch, in first-use order
}
pub struct Shown { pub id: String, pub kind: String, pub label: Option<u8> /* pad number for pads */, pub present: bool,
                   pub held: Vec<String>, pub sticks: [(f64,f64);2], pub cursor: (f64,f64) }
```
Rules: a device is `shown` from its first Button/Stick(non-zero)/Motion this launch; `present` false once it is missing from a later `Connected` (stays shown, dimmed); `cursor` accumulates motion scaled ×0.02 and clamped to −1..1, drifting back is not needed; `label` = slot number from `pad:<n>`.

- [ ] **Step 1: Failing tests:** `parses_each_event_kind` (the four JSON shapes from Task 2); `nothing_is_shown_until_used` (Connected with pad:1 + keyboard:1 → shown empty; Button pad:1 south down → one shown, held ["south"]); `release_unlights` (down then up → held empty, still shown); `a_device_that_leaves_stays_dimmed` (used, then Connected([]) → present false; Connected again with it → present true); `new_launch_forgets_devices_and_held`; `a_stick_at_rest_does_not_show_a_device` (Stick 0,0 only → nothing shown); `motion_moves_the_cursor_within_bounds`.
- [ ] **Step 2: Run** `just test-web` filtered to `--test pads_test`, expect FAIL.
- [ ] **Step 3: Implement**, update `bridge::gamepads()` parsing of `{id,type}` objects, keep `register_pads` signature.
- [ ] **Step 4: Run, expect PASS.**
- [ ] **Step 5: Commit** `feat(web): follow every control on the devices used while a game starts`

### Task 5: Web — the controller test panel

**Files:**
- Modify: `web/src/components/launch_overlay.rs` (`check_in_view` → `device_panel_view`), `web/styles/app.scss:601-611` (+ reduced-motion line ~739), `locales/en/games.ftl`, `locales/sv/games.ftl`
- Test: `web/tests/launch_overlay_test.rs`

**Interfaces:** Consumes `Pads::shown()`. testids: `device-panel`, each tile `device` with `data-kind`, `data-present`, and every control element `data-control="<name>"` with `data-held="true|false"`.

Copy (exact):
- en: `games-pads-label = Controllers`, `games-pad-name = P{ $slot }`, `games-devices-hint = Press a button to test your controller`, `games-device-keyboard = Keyboard`, `games-device-mouse = Mouse`
- sv: `games-pads-label = Handkontroller`, `games-pad-name = Spelare { $slot }`, `games-devices-hint = Tryck på en knapp för att testa din kontroll`, `games-device-keyboard = Tangentbord`, `games-device-mouse = Mus`
- Remove `games-pad-ready`, `games-pad-join-hint`, `games-pad-label` if unused.

- [ ] **Step 1: Failing tests:** `the_hint_shows_until_a_device_is_used`; `a_pad_tile_lights_the_held_button` (feed Button pad:1 south down → tile `data-kind="xbox"`, `[data-control=south][data-held=true]`); `a_keyboard_tile_lights_its_region` (`[data-control=letters]`); `a_mouse_tile_has_a_moving_dot` (style transform changes after Motion); `a_departed_device_is_dimmed` (`data-present="false"`).
- [ ] **Step 2: Run, expect FAIL.**
- [ ] **Step 3: Implement** inline SVG outlines (~12rem tall, TV distance), one per kind: pad (shared body; face-button glyphs per kind: Xbox A/B/X/Y, PlayStation shapes, Nintendo B/A/Y/X by place, generic dots), keyboard (row blocks per region), mouse (two buttons, wheel, side, dot). Held = filled `var(--paper)`; release fades over ~250 ms via CSS transition; sticks translate their cap by x/y. Pad label under the tile. Keep panel where `check_in_view` sat (only while `on_track`).
- [ ] **Step 4: Run web tests, expect PASS; `cargo clippy --target wasm32-unknown-unknown` clean.**
- [ ] **Step 5: Commit** `feat(web): the launch screen shows each controller and what is pressed on it`

### Task 6: Swedish layout on the gaming PC, and live checks

**Files:**
- Modify (terranse, branch `feat/gaming-swedish-keyboard`): `ansible/roles/gaming/templates/sway-headless.conf.j2`
- Modify (home-player): `shell/src-tauri/src/bridge/os_launcher.rs` `build_moonlight_args` (+ its test at ~192)

- [ ] **Step 1:** sway template: add
  ```
  input type:keyboard {
      xkb_layout us,se
      xkb_options grp:win_space_toggle
  }
  ```
  with a comment why (Swedish wanted; Meta+Space switches; Sunshine's uinput keyboard is a sway keyboard).
- [ ] **Step 2:** Moonlight: append `--capture-system-keys`, `always` so Meta+Space reaches the stream instead of KWin; update the test's expected argv. Commit `feat(shell): let Meta shortcuts through to the game`.
- [ ] **Step 3:** Apply the gaming role to VM 111 only when no stream is live (check Sunshine/`gaming/stream` first — see memory `epic-denuvo-ovt-container`), via the repo's usual gaming-role invocation from the main checkout (not a worktree: worktree runs match no hosts). Then on the VM: `swaymsg -t get_inputs` shows `xkb_layout_names` [English (US), Swedish] on the Sunshine keyboard. If gamescope does not pass the layout to its clients, stop and report.
- [ ] **Step 4:** Merge both home-player branches' work to master, push (nightly nixhost deploy picks it up). Push the terranse branch and merge it. Record the TV checks for the user: quit from a filtered library returns to it; panel lights both pads, Logitech keyboard/mouse; air mouse never appears; Meta+Space switches layout in a game.
- [ ] **Step 5:** Commit terranse `feat(gaming): US and Swedish keyboard, Meta+Space to switch`.
