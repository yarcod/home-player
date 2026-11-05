# Launch transitions: going into a film, game or app

## Why

Today, choosing something on the TV is abrupt. A film opens a small dialogue, an Android app takes 3–8 s with nothing on screen, and a game shows a waiting screen and then Moonlight's own windows. Daniele wants the move from Home Player into the content to feel like one familiar, deliberate motion: "you're now getting to the content". It should never look like the old Windows habit of a fullscreen game flashing, resizing and blinking its way in.

The trick that makes it feel fast: **content starts loading the moment you press**. The transition plays while it loads, and only commits (the rush into black, or the colour into the app) once the content is actually ready. So the black lasts a blink and the content is right behind it.

The mockups in `.superpowers/brainstorm/2731212-1793913357/content/transition-v3.html` (not committed; open with the brainstorm server) are the reference for motion and timing. Daniele chose from them as described below.

## Goals

- One recognisable motion per kind of content, the same every time.
- No visible jank: no dropped frames, no flash of a half-drawn window, no black gap longer than a blink, no window popping in over a running animation.
- Content is never waited on twice. Loading starts on the press, not at the end of the animation.
- A slow start still looks intentional: the transition holds on a calm waiting state rather than freezing or guessing.
- Works the same with the remote and the air mouse.

## Non-goals

- Trailers or video in the details page.
- Changing how films are played, streamed or reported. Only how you get there.
- A details page for Android apps.

## Anti-goals

These would make it a failure even if it works:

- A transition that finishes on a timer while the content isn't ready, leaving a black screen or a popping window.
- A transition that makes a fast start slower than it is today by more than the motion itself (about 1–1.3 s for films and games).
- Switching between two different pictures mid-motion. Daniele found the poster-to-fan-art crossfade in the first mockup weird: **one picture all the way**.

## The experience

### Films and episodes: details first, then into the poster

Daniele's choice, for every film, Continue Watching included.

1. **Select on a film card** opens its full-screen details page. The card's poster glides from the row to a fixed slot on the left of the page. The page opens around it: the backdrop to the right, then the logo, year, genre and runtime, a short description, and the buttons. Home fades out underneath. This replaces today's small details dialogue for films.
2. **The buttons:** "Resume from 43:10" (when there's a saved position) and "Play from the beginning". The first is focused.
3. **Back** sends the poster back into its slot in the row and fades home back in.
4. **Play** starts loading the film immediately. The page fades away while the same poster glides to the middle of the screen, about two thirds of the screen high.
   - If the film is already playable, the motion continues without stopping: the poster rushes towards you, growing well past the screen edges and darkening to black, in about half a second.
   - If not, the poster waits in the middle with a thin "Starting" line beneath it and drifts very slowly larger. When the film is playable, it rushes in as above.
5. The film fades up from black in about 0.3 s.

**Episodes** get the same details-first treatment wherever they appear, Continue Watching and Up Next included, since Daniele wants the same transition regardless of row.
- **My call:** the episode's page shows its landscape still in the slot rather than a portrait poster, with the series logo, the episode's season, number and title, and its description.
- Play rushes into that still.
- **Go to series** is a button on every episode's page, opening that series' seasons screen at the episode's season. It's needed most when the episode was reached from a row on home rather than from the series.
- Select on a series still opens its seasons screen as today, and Play on an episode there rushes into the still you pressed.

**The hero's Play button** on home skips the details page, as it does today. **My call:** it rushes straight into the hero's own picture.

Measured in the mockup with a film that's ready at once: about 1.3 s from pressing Play to the film on screen, with black for about the last 0.3 s.

### Games: details first, then lights down and wait in the spotlight

Games open the same full-screen details page as films, replacing today's game details dialogue. Daniele's reasoning: opening a game's page already means "I want to play a game", so **opening the page starts getting the gaming PC ready** (claiming the GPU and waking the PC), before Play is pressed.

1. **Select on a game card** opens its details page, as for films: the game's art glides to the left slot, and the page shows the description, install state, Play and the GPU choice. The claim starts at the same moment.
2. **The page shows that the PC is being prepared:** a quiet status line near Play, such as "Getting the gaming PC ready · about 70 s", then "Gaming PC ready". Press Play whenever you like; you don't have to wait for it.
3. **Changing the GPU choice on the page** re-claims with the new size.
4. **Back from the page** works like the shortcut below: the claim and the waking PC are kept, and home shows the pill.
5. **On Play**, the page goes dark around the poster over about half a second, like cinema lights going down. The poster stays lit, with a soft glow, and glides to the spotlight spot on the left with the game's name to its right. From here it waits until the stream is actually connected.
6. **If the gaming PC is still waking:** "Waking the gaming PC", a determinate progress bar with "About 70 s left", and a hint: "Back to pick another game. The PC keeps waking." This stage lasts until the PC is actually available, however long that takes.
7. **The stages follow the real launch phases in their real order** (`_PHASE_MAP` in `backend/home_player/launch.py`): getting the graphics card ready, resizing its share (which needs the PC off), waking the gaming PC, then "Starting the stream". The existing labels from `launch_overlay.rs` carry over. **My call:** only waking gets a countdown, because it's the only stage with a known typical length, and the pill after Back counts the same thing.
8. **Existing prompts appear inside the same spotlight panel, or on the details page if they come up before Play:** another session holding the GPU ("Suspend it") or another game already streaming ("Quit it and play"). Back on such a prompt cancels as today, since nothing has been claimed yet. Back only keeps the claim once the claim has been granted.
9. **When the stream is up:** the poster swallows the screen, growing past the edges and darkening to black, then the game appears.

**The shortcut Daniele wants people to learn:** open any game's page to wake the PC and take the GPU, press Back, then choose the game you actually want. That choice skips whatever wait remains.
- **When the next game needs a different GPU size:** the GPU gets resized and the PC restarts, bringing back the wait. Accept that and say so on the page, for example "This game needs a bigger share of the graphics card. The PC restarts, about 90 s."
- Daniele is unsure whether people will go back and forth between games before deciding, so treat this as a first try to revisit after real use.
- After Back, home shows a small pill in a corner: "Gaming PC waking · 41 s", then "Gaming PC ready".
- **This needs a backend change.** Cancelling a launch today deletes the GPU claim (`backend/home_player/launch.py`, `cancel`), which hands the GPU back. Back must instead keep the claim and the waking PC.
- **My call:** keep it for 10 minutes, then release it as cancel does today. The pill shows that state.
- A real cancel stays available in the menu, and power-off continues to release everything.

### Android apps: like Android itself

1. **On select**, the app's icon lifts out of its card and glides to the middle of the screen. At the same time, the card's colour spreads out from the card's own shape until it fills the screen, covering home.
2. If the app isn't up after a moment, a loading circle appears under the icon.
3. **When the app has drawn something**, it takes over with no black in between. Android normally draws its own starting screen, a plain window in the app's colour, first. So the colour carries straight into the app.
4. **The card's colour** is the dominant colour of the app's icon. **My call:** if there's no icon or no clear colour, use home's own background colour.

### Long press or Info: the item menu

Long press of Select, or the remote's Info key, opens the menu that ≡ opens today (`web/src/components/context_menu.rs`). Today it offers Play, More info and Close. It gains, where they apply:

- **Mark as watched / Mark as unwatched:** Jellyfin's played state, for films, episodes and series.
- **Remove from Continue Watching:** on items with a saved position.
  - Jellyfin has no "hide from Continue Watching", so this resets the saved position to zero.
  - **My guess at the right behaviour:** it leaves the watched state alone.
- **Up Next:** Jellyfin offers no way to remove an item, so the way out is marking it watched. Don't invent a hidden list in the backend for this.
- **Cancel waking the gaming PC:** shown while the pill is up.

## Knowing when the content is ready

Every transition waits for a real signal from the content, never a timer. Each kind of content gets a timeout, after which the waiting state turns into a clear error with Back.

| Content | Signal | Exists today? |
|---|---|---|
| **Films** | The player's first `playing` event, after the resume position is applied | Yes. The player view is mounted hidden under the transition at Play so it can load. |
| **Games** | Moonlight's "stream started", already detected from its output: `line_means_started` in `shell/core/src/bridge/stream.rs`, emitted as `StreamEvent::Started` | Yes. Moonlight shows its own connecting window before that, though, which must stay hidden. |
| **Android apps** | Android reports when the app's window has been drawn. The root launch service (`nix/roles/android.nix` in terranse) can wait for it and answer the request instead of returning at once. | **Unproven: spike first.** Also check what SVT Play and Aurora draw first: if it's black, the colour handoff becomes a fade. |

**The window problem.** An app or Moonlight opens its own window above the kiosk as soon as it starts, before it's ready, which would cut the animation short.
- **Preferred approach:** keep the kiosk window above everything during a launch, so the new window opens behind it. When the content is ready and the kiosk's last frame is black (or the app's colour), the kiosk hides itself, as the Desktop button does today, and reveals the content.
- **Constraint:** the existing KWin rules that force Android and Moonlight windows to the front (`scripts/kde-remote-setup.sh`) must not fight this.
- This is unproven and needs a spike in the VM. If the kiosk can't hold the top, the fallback is a KWin script that keeps the new window transparent until told to show it.

## Smoothness

- **Hardware acceleration is required, but it doesn't block the transitions.** **My call:** test it on the box first, since it's cheap to try. If it proves unstable, the transitions still ship using plain fades (the same path as reduced motion), and acceleration is fixed separately. Films play in a `<video>` in the same webview, so the test includes playing a film with acceleration on.
- **Background:** The TV shell runs with WebKit's compositing switched off (`WEBKIT_DISABLE_COMPOSITING_MODE=1` in `nix/shell.nix`). It has been off since the shell was first packaged, with no recorded reason. Turn it on and test it on the real box's Intel graphics early. The VM's virtual graphics can't show whether it's stable.
- **Animate only cheap properties:** transform, opacity, and clip-path where needed. Nothing that changes layout.
- **Decode first:** the poster, backdrop and icon are decoded before the motion starts, so no frame waits for an image.
- **Busy work waits:** nothing else heavy runs during a transition. Row refreshes and live updates hold until it's over.
- **Reduced motion:** respect it with plain fades of the same length.
- There is already an always-above overlay window with its own KWin rule (`shell/src-tauri/src/windows.rs`, `scripts/kde-remote-setup.sh`), a ready-made route for keeping the transition on top.
- gpu-manager releases an idle game VM only after a Sunshine session ends, so a VM woken and left by Back is never released by the daemon. The backend's own 10-minute release is therefore needed.
- The stutter Daniele saw turned out to be in Jellyfin's web client, not the mockups, but acceleration still goes on.

## What's settled and what's left to the builder

**Daniele decided:**
- Games open the full-screen details page too, and opening it starts claiming the GPU and waking the PC, shown on the page. Play leads to the spotlight, which waits until the stream is connected.
- A different GPU size after the shortcut means a resize and restart, shown honestly. This is a first try.
- Episodes get the details page wherever they appear, with Go to series.
- Films always go through the details page; Play zooms into the poster.
- Games use lights down, wait in the spotlight until the stream is connected, and Back keeps the PC and GPU.
- Apps use the icon to the middle with the colour flooding the screen and a loading circle, ending when the app shows something.
- Long press or Info opens the item menu with watched and list actions.
- Hardware acceleration goes on.

**My calls, open to change:**
- Back keeps the GPU for 10 minutes.
- Episodes rush into their still.
- Hero Play skips details.
- The icon colour, with home's colour as the fallback.
- Remove from Continue Watching resets the position without marking anything watched.
- An episode's page shows its landscape still, the series logo, and the season, number and title.
- Game stages follow the real launch order, and only waking gets a countdown.
- Back on a GPU or game-running prompt still cancels, because nothing is claimed yet.
- Acceleration is tested first but doesn't block: without it, transitions ship as plain fades.

**Left to the builder:**
- Exact durations and easing, using the mockup as the starting point: about 0.45 s lift, 0.55 s rush, 0.3 s fade-up.
- Where app icons come from. Android app items carry no art today (`backend/home_player/providers/waydroid.py`); Waydroid exports icons for its apps, so start there.
- How the kiosk holds the top during a launch.
- How the backend keeps a claim after Back: a delayed release, or a TTL on the claim if gpu-manager supports one.
- Timeouts per kind of content.

## Verification

- **Automated:** the web UI's transitions are a state machine (pressed, holding, committing, content, back), with tests for each order of events. That includes ready-before-lift-ends, ready-during-hold, Back-during-hold, and ready-never (timeout). There are backend tests for keeping the claim after Back and releasing it after the grace period.
- **In the VM:** an Android app's ready signal arrives after its first frame and before nothing shows; the kiosk holds the top until then; no black and no pop-in.
- **On the box, by remote and air mouse:** a film, an episode, a game from an asleep PC (including the Back shortcut) and an Android app. No visible stutter, with acceleration on. A slow film holds on the poster and a quick one goes straight through.
