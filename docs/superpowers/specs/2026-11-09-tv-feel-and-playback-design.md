# TV feel and playback: design

Date: 2026-11-09. Status: awaiting owner approval.

## Why

The app works, but on the TV it still feels subpar next to a commercial streaming
box. The owner listed what gives it away: flicker around the details page, cards
that bounce on hover, clipped glows, juddery film playback, a dull install
indicator, no way to filter to installed games, and retro games without art.
Success is that the owner stops noticing these things on the TV.

Everything here is judged **on the living-room TV**, not in a desktop browser. That
is where the defects were seen, and a local WebKit run reproduced neither the
flicker nor the bounce nor the sharpness problem.

## What is known

The box: HP EliteDesk, i5-9500T, integrated graphics, WebKitGTK 2.54.1 in the Tauri
shell, compositing on, `HOMEPLAYER_MOTION=full`, KWin 6.8 on Wayland. Output is
`DP-1` at 1920x1080@60, no variable refresh. Picture goes box → Philips TV. Sound
goes TV → ARC → Marantz SR6009.

| Finding | Evidence | Confidence |
|---|---|---|
| Each focus change starts a 1.5 s transition of `--a1`/`--a2`/`--glow` on `:root`, restyling the whole page | Local WebKit, 0.7 s of hover: 9–15 frames with it, 25–43 without | Measured |
| The transition starts 160 ms into the card's 180 ms grow (`light_by` timeout in `lib.rs`) | Code | Certain; link to the bounce is a hypothesis |
| Card scale values themselves move monotonically | Sampled every frame | Measured locally |
| Filter chips clip their glow: `.browse-chips` scrolls sideways, so it clips vertically, with 1rem padding against a glow reaching about 6rem | CSS | Certain for chips |
| On open, home fades out in 300 ms while the details background first waits for its backdrop to decode | Local timeline: home at 0 by 0.34 s, background still at 0 | Measured locally; link to flicker is a hypothesis |
| On close, the page unmounts, the card leaves `visibility:hidden`, and home's held animations are cancelled in the same moment | Code | Certain; link to flicker is a hypothesis |
| 24 fps film on a 60 Hz output judders | Forcing 1080p@23.98 by hand during a film: owner reported it better, 1–2 s blank, small steady hiccups remain | Tested on the TV |
| Sound is ahead of the picture on a fresh film | Owner, by eye. HDMI lip sync is already on. TV EDID reports 80 ms video and 80 ms audio latency | Observed |
| All 32 retro games have no poster, backdrop or logo | `/catalogue?source=retro` | Measured. PC classics not checked |
| Web process has the VA decoder and Intel driver loaded, no software decoder | Process maps | Measured after playback ended |

## Goals

1. No visible flicker opening or closing a details page.
2. Cards grow and shrink in one smooth movement, on hover and with the remote.
3. Moving focus stays smooth while the room's colour follows the art.
4. Button glows are never visibly cut off.
5. Installing a game is fun to watch: a rainbow glow travels round the card, one
   full lap meaning 100%.
6. Installed games can be filtered to.
7. Retro and PC-classic games have real art.
8. Films play at a refresh rate matching their frame rate, and the blank that
   costs is hidden inside the existing launch and exit transitions.

## Non-goals

- Variable refresh, 4K output, or HDR.
- Rewriting the launch state machine beyond what goal 8 needs.
- Removing the blank itself. The TV and receiver have to resync.
- Changing game streaming, which stays at its own rates.

## Anti-goals

- Fixing a defect by removing the motion. The transitions stay.
- Bringing back what earlier work removed: see the comments on `.card`, `.rows` and
  `.row-track` in `app.scss` (layers created on demand, full-page frosted sheets,
  `scroll-behavior: smooth`). Those caused vanishing cards and low frame rates.
- Leaving the TV at 24 Hz in any situation after a film, including crashes.
- A rainbow that costs frame rate on the home screen.
- Any video transcoding on the NAS.

## Constraints

- Layout scales with `1rem = 10px` at 1920 wide. Remote and air mouse both work.
- Owner's decision on testing: land the fixes first, then judge them together in a
  testing session at the TV. Several causes here are hypotheses, so each suspected
  cause gets its own commit, making it possible to back one out during the session.
  Where a step below says "re-judge on the TV", build its fix anyway (my call) and
  leave the judging to that session.
- For that session, a temporary test build of the UI may run on the box outside the
  deploy pipeline (owner approved). The box goes back to its normal signed system
  afterwards. Mind that anything built on the box is unsigned and blocks the
  identical nightly path.
- Install progress already arrives live per card over the WebSocket
  (`install_view` in `cards.rs`). A row must not rebuild on progress.
- `Level::Fades` (reduced motion) must stay honest for anything new.
- The bridge is a fixed surface with a test counting its methods. A new method
  updates that test and the capability vocabulary.
- game-sync deploys: wheels of the same version silently don't upgrade, so bump it.
- HTPC deploys go through the nightly and signed-store pipeline. See the project
  notes before deploying.

## The work, in order

### 1. Colour follows the art without restyling the page

Stop animating the registered colour properties on `:root`. The room should still
appear to fade between colours, done by cross-fading stacked layers on opacity
alone, with the custom properties themselves changing at once. Wait for focus to
settle before relighting, so passing over cards costs nothing.

Large tints that read `--a1` (the `.rows::before` sheet, hero gradient) would snap
visibly if left alone, so they join the cross-fade or get another treatment. The
builder chooses.

Done when: frame rate while moving focus across a row on the TV matches a run with
the transition disabled, and the room still visibly fades.

### 2. The bounce

Step 1 may cure this, since the stall lands in the middle of the grow. The next
suspect is the focus ring's `box-shadow` appearing in the same frame as the
transform, which changes the layer's bounds. Move the ring to a
permanently present layer shown by opacity. Keep the existing rule that neighbouring
cards are never repainted by focus.

Done when: the owner sees one smooth movement each way.

### 3. Details page flicker

Opening: the background must be fully opaque before home goes away. Home's fade is
driven by the background's arrival, not started independently. No layer is torn down
while it's the visible thing.

Closing: the card must already be painted before the flying poster is removed. Keep
the card's layer alive while it is covered (`opacity:0` rather than
`visibility:hidden` is the first candidate), and unmount the page a painted frame
later. Home's held animations are released only once nothing depends on them.

A screenshot loop is too slow to catch this (0.7 s per shot). The builder needs a way
to see single frames on the TV, or relies on the owner, ideally with a slow-motion
phone clip.

Done when: repeated open and close on the TV shows no flash, with art cached and
with a cold backdrop.

### 4. Clipped glows

Give `.browse-chips` enough vertical room for the glow, taken back with negative
margin as `.row-track` does. Audit every scroller containing focusable glowing
controls, including `.series-seasons`, `.overlay-panel`, `.subtitle-options` and
`.audio-options`.

Done when: no focused control in any list shows a cut edge on the TV.

### 5. Installed filter

`GET /catalogue` gains an installed filter that combines with `source` and is
reflected in `total` and `letters`. Installed means state `installed` or
`update_available` (my call).

**The control (owner's decision).** On the games list, filters move out of the row
of chips into one right-aligned chip with a dropdown arrow at its end, which opens a
menu of filters. This leaves the top of the screen free for other things. The menu
holds Installed and the stores (All, Steam, Epic, PC classics, Retro); Installed
combines with the chosen store. The chip's label shows what's active, so a filtered
list never looks like the whole library (my call).

Build it as a reusable component that takes its filters as data, so other views can
adopt it later, but **use it only on the games list for now**. The owner wants to see
whether it works out. Movies and TV keep their genre chips unchanged.

It must work fully with the remote: reaching the chip, opening, moving through the
menu, choosing, and Back closing the menu without leaving the list. Mind the
clipped-glow rule in step 4, and that a menu must not be cut off by a scrolling
parent.

### 6. Install ring

Applies to every card showing an install: home rows and the games list.

- A rainbow glow travels clockwise round the card's rounded edge from top centre.
  Filled length is the percent; a full lap is 100%. The owner pointed at salt.md for
  the colours. That effect isn't visible in the page's source, so this is my reading:
  a full-spectrum sweep with a soft glow. The owner should react to the first
  version.
- It may never run backwards. Verifying reports its own percent, so during
  `verifying` the ring stays full and pulses while the badge shows the number.
- `queued`: faint full outline, no colour travel.
- Running with no percent: a short arc circling, so it never looks idle.
- `failed`, `cancelled`, `interrupted`: no ring, existing badge.
- On completion: one bloom of the full ring, then gone (my call).
- It replaces the install progress bar. The badge with the number stays.
- `.card` clips with `overflow:hidden` and the focus ring sits outside it, so this
  draws inside the card's edge or on a non-clipped wrapper. It must stay legible next
  to the focus ring.
- `Level::Fades`: the arc at its current length, no travel, no bloom.

Done when: with an install running, focus movement on the TV measures the same as
without one.

### 7. Retro and PC-classic art

**Retro: real box art, uniform (owner's decision).** Covers come from the libretro
box-art collection (libretro-thumbnails, `Named_Boxarts` per system), which needs no
key and is named after ROM releases. This is new work in game-sync, matching on the
ROM's own file name rather than the cleaned title. Retro games don't take SteamGridDB
heroes or logos, so the shelf stays consistent. Stubborn titles use `overrides.toml`
or get listed for the owner.

**PC classics and everything else: SteamGridDB.** In `pipeline.py` all art comes from
SteamGridDB; IGDB gives text and ratings only. The owner will register the key and
store it in 1Password as "SteamGridDB". Then the gaming role is re-run and match
quality checked. This part waits on that key and must not hold up the rest.

**Cards.** Box art is portrait, so a landscape card shows the whole cover on a tinted
ground rather than cropping it. The plain title tile stays as the fallback.

**Hero (owner's decision).** The hero should highlight new additions and recently
played items, retro games included. Today a game needs a logo and a backdrop to
qualify (`web/src/hero.rs`), which box-art-only retro games will never have. So:

- Recently played games and newly added games join the hero's candidates. Retro uses
  the existing last-played record and `installed_at` or a first-seen date for "new"
  (the builder confirms what's reliable).
- A retro game in the hero shows its box art large on a ground tinted from the art,
  with its title as text, rather than a stretched cover as a full-screen wall (my
  call on the look).

Done when: nearly all retro titles have real box art, a recently played retro game
appears in the hero, PC classics follow once the key is in, and misses are listed
for the owner.

### 8. Film refresh matching

**Learning the rate.** `/play` returns the video stream's real frame rate, from the
`MediaStreams` entry of type Video in `PlaybackInfo`.

**Choosing the mode** (1080p modes available on this TV: 23.98, 24, 25, 29.97, 30,
50, 59.94, 60). Exact match where it exists: 23.976 → 23.98, 24 → 24. For 25 and
29.97/30 use the even multiple, 50 and 59.94/60 (my call). Anything unknown or
already fitting stays at 60. The 23.98 and 24 distinction matters: the wrong one
causes a skip about every 42 s, a likely source of the steady hiccups in the test.

**Switching.** A new bridge capability, present only where the shell can do it. The
shell is the session user and can drive KWin output configuration directly.

**Hiding it.**
- Entering: the launch already rushes to black. Hold on black, switch, wait until
  the TV and receiver have settled, then start the film and fade up. Sound must not
  start before the receiver is back, or the opening is lost.
- Leaving: fade to black, restore 60 Hz, wait, then fade home up.
- The settle time needs measuring. The test showed 1–2 s of blank, and the switch
  command returns before the TV is back.

**Always getting back to 60.** Every exit path restores it: Back, end of film,
playback error, launch failure and abort. The shell forces 60 Hz at startup as crash
protection, since KWin keeps the mode across restarts.

**Sleep with a film open** (my call). The mode is left alone going to sleep, as the
shell can't see sleep coming and doesn't need to. On wake, using the shell's existing
wake detection: if a film is still open, stay at its rate; if not, restore 60 Hz.

**Off switch.** A shell setting, default on (my call).

**A/V sync.** Sound is currently early and the owner is testing a fixed 80 ms delay
at the receiver. The TV may delay the picture differently at 24 and 60 Hz. Measure
sync at each rate. If they differ enough to notice, stop and bring it back to the
owner rather than inventing per-mode compensation.

**Measuring hiccups.** Log dropped and displayed frames from
`getVideoPlaybackQuality()` during playback, so remaining hiccups are numbers.

Done when: a 24p film on the TV shows no regular judder, the switch is only ever
seen as part of the black in the transition, and the TV is at 60 Hz after every
exit path.

## Image sharpness: test before code

Locally, cards came out softer than a high-quality downscale of the same art (0.57
to 0.59 of its fine detail). The UI is 1080p and the TV reports 4K modes, so the TV
may be upscaling with its own sharpening. The owner tries a PC or Game picture mode
or lower sharpness first. Note that the picture mode also affects motion smoothing,
judder and A/V sync, so it should be settled before tuning sync. No code work unless
this points back at the app.

## Left to the builder

How each cross-fade and ring is built, how to get frame timings off the TV, the
settle-wait mechanism, the bridge method's name and shape, and how to split this
into branches. Steps 1–4 are independent of 5–7, and 8 stands alone.
