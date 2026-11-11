# Seamless game launch and exit

## Why

Starting a game from Home Player shows Steam Big Picture for several seconds
before the game appears, and quitting a game takes a while to land back on the
homescreen. Both break the feeling that the TV simply plays the game. Daniele
wants starting and stopping to feel fast, smooth and part of Home Player.

## What was measured (2026-11-11)

- PC boot to Steam ready: about 16 s after power-on; gpu-manager's whole
  handover from the AI VM is about 30 s (shutdown 6 s, start 10 s, Sunshine 11 s).
- `game-sync-steam launch` to the game's first process: about 13 s, all of it
  Steam's own launch steps, with Big Picture on screen the whole time.
- Game process gone to `game-sync-steam` returning (which ends the stream):
  5.7 s, of which 0.4 s is the game's processes going and 5 s a fixed settle wait.
- Moonlight closing once the stream ends: under 1 s.
- The full quit-to-home chain with a real stream has not been timed yet; do that
  on the next play session before tuning further.

gamescope publishes which app is on screen as the root window property
`GAMESCOPE_FOCUSED_APP_GFX` on Steam's X display (769 is Steam itself; a Steam
game shows its appid, an Epic game the id game-sync gives it with
`gamescope_id`).

## Goals

1. The homescreen's launch spotlight stays in front until the game itself is on
   screen, so Big Picture is never seen on the way in.
2. When the game quits, the homescreen starts coming back at once, without
   waiting for the stream to wind down.
3. Nothing gets stuck: if the signals never come, today's behaviour is the
   fallback, with a time limit.

## Non-goals

- Replacing Steam Big Picture as the PC's session.
- Changing how games are started on the PC (`steam://rungameid`, legendary, etc.).

## Design

### game-sync (gaming PC)

- The launcher that already supervises a game (`supervise` in
  `steam_client.py`, used by Steam, Epic, retro and local launches) records the
  game's state in a small file under game-sync's data directory:
  `{"game_id", "phase", "since"}` with phase `starting`, `on_screen` or
  `ended`.
  - `starting` when the launch begins.
  - `on_screen` when gamescope's `GAMESCOPE_FOCUSED_APP_GFX` names the game
    (read with `xprop -root` on Steam's display, found with `_display_env`).
    Where the game has no gamescope app id known to game-sync (retro, local),
    `on_screen` follows the existing `started` check plus a short delay.
  - `ended` the moment the game's last process is gone, before the settle wait
    that keeps the stream open across Proton's hand-offs. If a process comes back
    within the settle wait, the phase returns to `on_screen`.
- The game-sync service exposes it: `GET /playing` returns the file's content
  (or `{"phase": "idle"}`).

### Home Player backend

- While a stream is starting or live, it polls game-sync's `/playing` about
  twice a second and broadcasts changes to the web UI as `game_state` messages
  (`item_id`, `phase`).

### Home Player web and shell

- Launch: the spotlight keeps holding the front (`bridge::hold_front(true)`)
  past Moonlight's first frame, until `on_screen` arrives for this game, then
  reveals the stream as it does today. Limit: 60 s after the stream started,
  then reveal anyway.
- Exit: on `ended`, the homescreen comes to the front and plays the return
  transition at once. Moonlight is left to finish closing behind it.

## Left to the builder

- Exact poll interval, file location and names.
- How retro/local games decide `on_screen`.
- Tests at each layer; the gamescope read is faked in tests.

## Related changes made the same night

- gpu-manager: a preempt counts once, an overridden claim is dropped, and a game
  waiting behind any claim that outranks it names the holder, so the TV asks to
  take the GPU instead of waiting forever.
- game-sync: Steam's display is found again now that its client is 64-bit.
- Home Player: the in-stream menu's "Home Player" ends the stream, "Quit game"
  closes the game, and game cards offer "Prepare the gaming PC".
