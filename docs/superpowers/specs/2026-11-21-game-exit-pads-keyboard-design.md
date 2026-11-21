# Game exit place, controller test panel, Swedish keyboard — design

Three small, independent changes from TV use (2026-11-21).

## 1. Quitting a game returns to where you were

**Why:** games are always closed through the in-game menu, which lands on the
homescreen's start instead of the row or library the game was opened from.

**Today:** the menu's "Quit game" (`web/src/components/system_overlay.rs`,
`end_stream_and_go_home`) ends the stream then calls `bridge::go_home`, which
makes the shell send the page a Home press → `go_home()` in `lib.rs` →
`choose_section(Section::Home)`. The game's details page itself already closes
when the stream is revealed (as for films) — that stays.

**Design:**
- "Quit game" → home, and "Home Player" (leave the game running), use
  `bridge::bring_front` instead of `go_home`: the homescreen comes forward as
  it is — same section, library, filters, sort and focused card.
- The remote's / overlay's own Home key still goes home.
- Quit-to-store-library (`open_store`) is unchanged.
- Verify filters/sort/focus actually survive a launch + quit (nothing else
  must reset browse state); fix whatever does if not.

## 2. Loading screen: a controller test, not a check-in

**Why:** the check-in is confusing — a slot lights once on the first press and
never again, a second pad appears irregularly, and "press to join" is false
(pads reach the game regardless). What's wanted is "is my controller found and
working".

**Approach (chosen: A):** the shell, which already reads pads from evdev, says
more; the web draws it. Rejected: the browser Gamepad API (unreliable in
WebKitGTK, cannot tell the air mouse from a keyboard).

**Design:**
- Shell (`shell/src-tauri/src/input/gamepad.rs`, `shell/core/src/input/pads.rs`):
  - `connected` carries per device: slot/id, kind (`xbox` | `playstation` |
    `nintendo` | `generic` pad, `keyboard`, `mouse`), from evdev name +
    vendor/product IDs.
  - `pressed` carries the device and the control: for pads a named button
    (south/east/west/north, d-pad dirs, L/R shoulders + triggers, sticks
    clicked, start/select/home) and stick movement; for keyboards a region
    (letters, numbers, F-keys, arrows/nav, modifiers, space/enter); for mice
    button + motion. Releases too, so a held button shows held.
  - Keyboards and mice are read alongside pads; the air-mouse remote
    (its evdev name, see the HTPC journal / `htpc-hardware-and-netboot`) is
    excluded — it is for the homescreen only. A keyboard/mouse only appears
    once it has been used during this launch.
  - Same presses keep steering the UI as today; this is watch-only.
- Web (`web/src/pads.rs`, `components/launch_overlay.rs`):
  - Per device a larger generic outline icon of its kind; the pressed control
    lights live (fades shortly after release). Pad label P1/P2… kept.
  - Text says controllers are found/working; no "press to join".
  - Old ready/waiting state goes.
- Investigate the phantom second pad while here: log name/uniq/phys per node;
  if one physical pad yields two ids, merge them.
- Builder's call: icon drawings, exact button names, fade timing,
  vendor-ID table extent.

## 3. Swedish keyboard on the gaming PC

**Why:** only US layout today; Swedish wanted, switchable with Meta+Space.

**Design (terranse, `ansible/roles/gaming/templates/sway-headless.conf.j2`):**
`input type:keyboard { xkb_layout us,se; xkb_options grp:win_space_toggle }`.
Verify on the live VM that gamescope (nested in sway) passes the layout to
games/Big Picture, and that Moonlight on the HTPC forwards Meta+Space rather
than KWin catching it. If either fails, report back before working around it.

## Non-goals
- Reopening the game's details page after quitting.
- Controller remapping or per-player assignment.
