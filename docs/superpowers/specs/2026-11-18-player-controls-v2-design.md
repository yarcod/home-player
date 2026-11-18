# Player controls v2: one layer per Back

Approved by Daniele in conversation on 2026-11-18, after testing the capsule from 2026-11-16 (d429fe8) on the TV.

## Why

The capsule's remote behaviour hides its state:

- After OK (pause), the bar appears with focus on nothing. Left/Right then seek, which reads as "the progress bar is selected".
- Reaching the buttons takes Up or Down, which is not intuitive.
- Back means three different things depending on state you can't see: clear the focus, let the bar fade, leave the film. A third Back meant to dismiss the bar closes the film.
- The progress bar's white fill and glowing head look exactly like a focused button, so it's unclear which one is selected.
- The panel's glass doesn't match the capsule, and the chosen subtitle is hard to spot.

**Goal:** what's selected is always visible, and **Back always peels off exactly one visible layer** (panel → bar → film).

**Non-goals:** a Back confirmation before leaving the film (Daniele: no), and new buttons in the capsule.

## Approaches

1. **Chosen:** rework the key table (`player_keys.rs`) around explicit layers. These are: nothing, seek strip, buttons, progress bar and panel. The capsule renders each layer as a visible mode.
2. **Rejected:** keep today's focus-less model and add on-screen hints. The hidden state remains, so it only treats the symptom.

## Behaviour

| Layer | Left/Right | OK | Up | Down | ≡ | Back |
|---|---|---|---|---|---|---|
| Nothing on screen (playing) | seek ±10 s and show the seek strip | pause; bar up, focus on ⏯ | bar up, focus on ⏯ | bar up, focus on ⏯ | open the panel | leave the film |
| Seek strip (shown by a seek) | seek again; the delta adds up | pause; bar up, focus on ⏯ | bar up, focus on ⏯ | bar up, focus on ⏯ | open the panel | hide the strip |
| Bar, focus on a button | move between ⏯ and Ljud & text | press the button | nothing | focus the progress bar | open the panel | hide the bar (no focus left behind) |
| Bar, focus on the progress bar | seek ±10 s (the bar stays up) | toggle play/pause | back to the buttons (⏯) | nothing | open the panel | hide the bar |
| Panel | switch column | choose the track (the panel stays open) | step within the column | step within the column | close the panel | close the panel; focus back on Ljud & text |

- **Paused with nothing on screen** cannot occur: the bar stays up while the film is paused.
- **Auto-hide:** the bar hides after `CHROME_IDLE_MS` without input, but only while playing and with the panel closed (as today). It never hides while paused.
- **Seek strip:** a slimmer, more transparent version of the capsule. It shows only the elapsed time, the bar and the remaining time; no buttons and no title row. A label above the head shows the accumulated change since the strip appeared: "+30 s", "−10 s", "+1 min 20 s". The strip hides about 2 s after the last seek, and the label resets with it.
- **Pointer (air mouse):** keeps working as today. Hovering shows the bar, and clicks on buttons and on the bar work. A pointer click leaves no focus behind.
- **≡** is already mapped (ContextMenu → Menu) and works on the TV; it stays as it is.

## Look

- **Progress bar, not focused:** a quieter fill (paper at about 70 %), no glow, and a small head with no halo, so it no longer looks like a focused button.
- **Progress bar, focused:** the bar grows taller and its head gets the focus ring, an accent-coloured ring that buttons don't use. The builder picks the exact colour from the existing palette and states it.
- **Buttons:** only the focused button turns white (as today); with focus on the bar, both buttons are plain glass.
- **Panel glass:** the same glass as the capsule: translucent dark (rgba(24,18,28,.75)), the same blur (`frosted(2.6rem)`) and the same inset hairline ring. It currently uses the details sheet's near-opaque colour.
- **Chosen track:** a check mark before the label and bold text, plus the existing inset ring. When focused, the focus style applies and the check mark stays visible.
- **Subtitle text:** 4.8rem (from 5.4rem).

## Left to the builder

The exact strip opacity, label placement and the accent colour for bar focus, all within the existing palette. Also the timing constant for hiding the strip (about 2 s).
