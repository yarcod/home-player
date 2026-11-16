# Player controls and subtitles — design

2026-11-16. Approved by Daniele in chat ("Looks right, go ahead and write the design").
Mockups: `.superpowers/brainstorm/2677689-1794815047/content/capsule-time.html` (option B3).

## Why

Every screen of Home Player has its own look (paper, glass, a warm glow on focus, the
Gothic font) except the film player. It still shows WebKit's built-in `<video>` controls,
three grey pills in the top-right corner (Ljud, Undertexter, Stäng) and subtitles styled
only by `.player-video::cue { font-size: 1.2em }`. Daniele: "it looks terrible, outdated,
and it was way too small". The subtitles are the worst part: from the sofa they are close
to unreadable.

Success: the player looks like it belongs to the rest of the app, keeps the film in view,
and subtitles are comfortable to read from the sofa without anyone touching a setting.

## Goals

1. **A slim glass capsule at the bottom** replaces the native controls and the top-right
   pills (mockup B3). The picture stays visible; nothing darkens the film.
2. **Time left is always readable** when the capsule is up.
3. **Big, well-drawn subtitles**, rendered by the app rather than by WebKit.
4. **One "Ljud & text" panel** for audio and subtitle choice, replacing the two separate
   menus.
5. Everything driven by the remote (arrows, OK, Back, ≡) exactly as well as by the air
   mouse pointer.

## Non-goals (this round)

- Scrubbing thumbnails (Jellyfin trickplay). Worth doing later; not needed to fix the look.
- Rendering bitmap (PGS/VobSub) or ASS subtitles in the client (libbitsub, JASSUB).
  Bitmap subtitles keep today's server burn-in path. ASS/SRT that Jellyfin delivers as
  WebVTT get the new text renderer like any other text track.
- A subtitle size/style setting. One good default first; a setting can follow if the
  household asks.
- Changes to the backend, the shell, negotiation, reporting, resume or refresh-rate
  matching. This is a web UI change only.
- Android/phone layouts. The player keeps working there, but the design targets the TV.

## Anti-goals (would make this a failure even if it "works")

- Controls that cover the film: no full-width dark gradient, no centred overlay.
- Subtitles that hide behind the capsule or jump around while it fades.
- A second focus system (a player library with its own keyboard handling) fighting
  `dom_nav`.
- Any regression in what already works: resume, burn-in restart, audio switch keeping
  position, held start under the launch transition, progress reports, Back closing the
  film.

## The capsule (decided: B3)

One frosted capsule, `8rem` in from the left and right edges and about `5rem` above the
bottom, full pill radius, about `11rem` tall. Same glass recipe as the rest of the app
(`frosted` mixin, a faint paper hairline inside, a soft drop shadow), opaque enough to read
without blur because the TV's webview may run without compositing. Left to right:

1. **Play/pause** — a round button (`6.4rem`). Focused it looks like every focused pill in
   the app: paper fill, dark icon, the `--glow` halo.
2. **Elapsed time** — e.g. `1:32:40`, tabular figures, dimmed paper.
3. **Middle column**, taking the remaining width:
   - top line: the **title** on the left (single line, ellipsis); for an episode, the
     series name and episode line as the app already words them elsewhere. On the right,
     small and dimmed: **"slutar 22:14"** — the wall-clock time the film ends at the
     current position and normal speed.
   - below: the **progress bar**, thin (`.8rem`), paper fill with the `--glow` shadow,
     a lighter band for what is buffered, and a round playhead.
4. **Remaining time** — e.g. `−1:25:31`.
5. **"Ljud & text"** pill with a small captions icon. Hidden when there is neither a
   switchable audio track nor any subtitle track.

There is no Close button: Back closes (see behaviour). The mockup's sizes are the
reference; everything is in `rem`, which the app already scales to the TV.

Times: `h:mm:ss` from one hour up, `m:ss` below. The end time uses the household language
setting's clock format (24 h for `sv`).

## Behaviour

- **Showing.** Any remote key or pointer movement shows the capsule. It is also up
  whenever the film is paused, loading, or the panel is open.
- **Hiding.** After `CHROME_IDLE_MS` (3 s) with no input while playing, the capsule fades
  out (opacity, about 0.4 s) and the pointer hides, as today.
- **Keys while the capsule is down** (film only, nothing focused), unchanged from today
  except for the second line: Left/Right seek ±10 s and show the capsule; OK toggles
  pause and shows the capsule; Up/Down show the capsule with focus on play/pause;
  ≡ opens the panel at the subtitle column; Back closes the film.
- **Keys while the capsule is up and nothing in it is focused** (e.g. right after a seek
  showed it): the same as while it is down — Left/Right seek, OK toggles pause, Back closes.
  Only Up/Down/Info take focus, and they put it on play/pause. *(Claude's call.)*
- **Keys while a capsule button is focused:** Left/Right walk play/pause → "Ljud & text"
  (the bar is not a focus stop). OK activates. Down or Back drops focus (the capsule stays
  until idle); a second Back closes the film.

  *Builder's latitude:* if walking the capsule feels wrong in practice, the alternative is
  a focusable bar (Left/Right seek while it is focused). Pick whichever is simpler on top
  of `player_keys` and `dom_nav`; the rule that must hold is "Left/Right with nothing
  focused seek, and Back never needs more than two presses to leave the film".
- **Seeking** moves the playhead and both times immediately (optimistic), before the
  `seeked` event.
- **Pointer (air mouse)** *(Claude's calls)*: the capsule's buttons are ordinary buttons and
  work on click. A click on the progress bar seeks to that point (click only; dragging is not
  required). While the pointer is over the capsule it does not idle out. A click on the film
  itself only shows the capsule; it does not toggle pause, so a wobbly air mouse can't pause
  the film by accident.
- **No volume or mute control.** Intentionally dropped with the native controls: the
  remote's volume keys already drive the receiver through the shell. *(Claude's call.)*
- **"slutar" time** is now + remaining time at normal speed, recomputed every second, so
  while paused it moves forward with the clock (as Apple TV does). *(Claude's call.)*

## The "Ljud & text" panel

Replaces `SubtitleMenu` and `AudioMenu` as one panel, in the app's existing overlay
style (`overlay-panel`), anchored above the capsule's right end rather than centred, so
the film stays visible. Two columns side by side, **Ljud** (left) and **Undertexter**
(right), each a vertical list of pills with the active choice marked. Up/Down move within a
column, Left/Right move between columns, OK picks (the panel stays open so the other
column can be changed too), Back or ≡ closes. A column with nothing to choose (one audio
track) is left out. The burn-in warning for bitmap subtitles stays, as today's text.

Choosing keeps today's semantics exactly: a text track flips locally; picking or dropping
a bitmap track restarts the session with burn-in at the same position; an audio change
restarts the session at the same position and keeps the burn-in choice
(`on_sub_select` / `on_audio_select` / `restart_session` in `player_view.rs`).

## Subtitles

Text tracks stay `<track>` elements (so selection, re-negotiation and `apply_text_modes`
keep working), but the selected one is set to `TextTrackMode::Hidden` instead of
`Showing`, and the app draws its active cues itself:

- On `cuechange` of the selected track, read `activeCues` and render their text in a
  subtitle layer above the video and below the capsule. Strip WebVTT tags (`<i>`, `<b>`,
  voice spans); keep `<i>` as italics. Line breaks in the cue are kept.
- **Size:** each line about 8 % of the picture height — `6.6rem` font, line height about
  1.18 on a 1080p screen. Horizontally centred, max width about 80 % of the screen, so
  long lines wrap rather than run to the edges.
- **Look:** white text with a black outline built from stacked `text-shadow`s plus a soft
  dark shadow (the mockup's recipe). No box. A clean sans (the mockup used the system UI
  sans at weight 600); not the Gothic display font, which reads poorly at subtitle length.
- **Position:** bottom of the lowest line `8rem` above the screen bottom while the capsule
  is hidden; while the capsule is shown the layer rises so the lowest line clears the
  capsule (about `20rem`), with the same easing as the capsule's fade so they move
  together.
- Cues are drawn relative to the screen, not the letterboxed picture. *(Builder's
  latitude: anchoring to the picture's bottom edge for very wide films is a nice-to-have,
  not required.)*
- Burned-in bitmap subtitles are part of the video and are unaffected.
- The layer clears whenever the selected track changes or the session restarts
  (re-negotiation, burn-in, audio switch). *(Claude's call.)*
- A `Hidden` track still loads its cues and fires `cuechange` per the HTML spec; the builder
  verifies that in WebKitGTK with a wasm test before relying on it. If it does not, keep the
  track `Showing` and make WebKit's own rendering invisible (`::cue` transparent) instead —
  the app layer stays the only thing anyone sees.

## What stays

All of `player_view.rs`'s session logic: negotiation, `attach_source`, resume, held start,
`on_ready`, `on_error`, frame-rate report, progress/stopped reports, stats loop,
`restart_session`, cleanup. The `keys` signal and `player_key`/`dom_nav` remain the only
input path. The spinner and error box stay as they are.

## Text

New strings go through the Fluent files (`locales/en/player.ftl`, `locales/sv/player.ftl`)
as for the rest of the app: at least "Ljud & text" / "Audio & subtitles",
"slutar {time}" / "ends {time}", column headings "Ljud"/"Audio" and
"Undertexter"/"Subtitles" (existing keys may be reused), "Av"/"Off". Accessible labels for
the icon-only play/pause button ("Spela upp"/"Pausa" — reuse existing keys where they fit).
`player-close` loses its button but keeps its key if anything else uses it.

## Title

`PlayerView` gets the playing item's display title from its owner; today it only receives
a URL, set from several places in `lib.rs` and `launcher.rs`. *(Claude's calls:)* pass the
`Item`'s `title`, and its `subtitle` when it has one (for an episode that is the line the
cards already show, e.g. "S22 E1 · …"), as a second line in smaller dimmed type after the
title on the same row. Where a call site has no item at hand, pass nothing: the title row
then shows only "slutar …", and the layout must not collapse. How it is threaded (a prop fed
from a signal next to `playing`, or `playing` becoming a struct) is the builder's call.

## Testing

Unit tests (plain `cargo test`) for the pure parts: time formatting, end-time calculation,
cue text cleanup, the key mapping table. wasm tests (`just test-web`, geckodriver) for the
DOM: the capsule renders without native `controls`, the panel lists audio and subtitle
columns, choosing a text track hides it from WebKit and shows the app's layer, Back
behaviour. Existing player tests keep passing, updated where they asserted the old
buttons. Final check on the TV: play a film with subtitles, look at it from the sofa
(screenshots via Spectacle on the HTPC are fine for the layout).

## Left to the builder

Component split, exact class names, animation curves, whether the capsule's buttons are
`dom_nav` stops or handled directly in `player_keys`, and how the title reaches the player.
