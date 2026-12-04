# Home Assistant on the TV: moods, evening film lighting, and the house at a glance

Date: 2026-12-04. Status: design, awaiting approval.

## Intent

From the couch, with the air mouse, the household wants to:

1. **Set the mood with one press** (Film, Mys, Allt ljust, Godnatt).
2. **Have the room follow the film by itself in the evening.** A film or
   episode started after 19:00 dims the ground floor. Pausing raises the
   lights partway. When it ends, the room goes back to how it was.
3. **Check the house without getting up**, e.g. that the front door is locked.

The existing Home Assistant screen is a flat grid of toggles for entities
tagged `home_player`. Nothing is tagged today, so it shows nothing. It does
none of the three things above.

The scene setter comes first, and the control panel second.

## Goals

- A rows-style screen (Layout B, chosen 2026-12-04), in the same visual
  language and remote navigation as the homescreen:
  **Stämning** (moods) → **Huset** (house) → one row per room on the
  ground floor (Entréplan).
- Evening film lighting driven by Home Player's own playback reports, which
  know play, pause and end exactly. This is something HA's media-player
  blueprints cannot do reliably.
- The moods themselves live in Home Assistant as ordinary scenes and scripts,
  so anyone in the household can adjust them in the HA app without a deploy.
- **All Home Assistant interaction is isolated** behind one narrow interface.
  A later move of the evening logic into HA automations (owner's stated
  possible future) must not touch the playback code or the UI.

## Non-goals

- Phone notifications from HA. That is a separate piece of work, done next (see
  "Follow-on").
- The upper floor (Övervåning) and the basement (Källare). Only Entréplan is
  shown.
- Blinds. There are none on the ground floor.
- The Verisure alarm. The owner says there is no alarm in use. Never show or
  set `alarm_control_panel.verisure_alarm`.
- Anything played on another device (a phone, a laptop) never triggers the
  evening lighting. Only what is on the living-room TV counts.

## Anti-goals (failure even if it "works")

- Lights dimming during the day, or for a film started before 19:00.
- The room left dim after the film is over, or snapped back to bright while
  someone is still watching (e.g. between autoplayed episodes).
- The TV unlocking the front door by a stray press.
- HA specifics (entity ids, service names, templates) leaking into playback
  code, the route layer or the web UI, so that moving to HA later means a
  rewrite.
- Overriding a choice someone made by hand during the film. If they pressed
  a mood mid-film, the end of the film must not "restore" over it.

## Constraints and facts (verified live 2026-12-04)

- HA at `http://home.edholm.cc:8123`. The backend already holds a long-lived
  token (`HomeAssistantConfig`, 1Password item "HomeAssistant HTPC token").
- Floors and areas exist. Floor `entreplan` has areas `vardagsrum`, `kok` and
  `hall`.
- Ground-floor entities:
  - Vardagsrum: `light.vardagsrum_vardagsrum` (Hue room group),
    `light.vardagsrum_taklampa_soffbord`, `light.android_tv_ambilight`,
    `switch.android_tv_ambilight_hue`, `media_player.android_tv_2` (TV),
    `media_player.marantz_sr6009`.
  - Kök: `light.kok_kok` (group), three ceiling lamps, two table lamps,
    `scene.kok_kok_bright`.
  - Hall: `light.hall_hall` (group), `light.hall_hallampa_1..3`,
    `lock.ytterdorr`, `scene.hall_hall_bright`.
- Many individual Hue bulbs report `unavailable` while their room group
  reports `on`. Most likely they are switched off at the wall, but this is
  unconfirmed. Either way, **scenes must target the room groups**, not
  single bulbs, and the UI must show an unavailable entity as "not reachable"
  rather than as a dead tile.
- One kitchen device is still to be paired. It must appear in the Kök row by
  itself once it is in the `kok` area. Rows come from HA areas, never from a
  hand-kept list.
- The backend already sees every playback event: `report_playback` in
  `backend/home_player/main.py` calls `PlaybackActivity.note(event, session,
  now, paused=...)`. The player reports every 10 s, plus start, pause and
  stop.
- The remote already distinguishes a short press from a long press of Select
  (`web/src/input.rs`, `LONG_PRESS_MS = 500`).
- The household settings file exists (`backend/home_player/settings_store.py`).
- The UI is Swedish by default, with all strings in Fluent `locales/`.

## Approaches considered

1. **Home Player does it all.** Moods are written in Home Player config, and
   the backend sets each lamp. Everything is in git and tested, but nobody can
   tweak "Mys" without a deploy.
2. **HA does it all.** Home Player only tells HA "playing/paused/stopped", and
   HA scenes and automations do the rest. Easy to tweak, but the logic is split
   across two systems, and HA automations are not in any repo or under test.
3. **Moods in HA, timing in Home Player.** *Chosen.* Moods are HA scenes and
   scripts. Home Player decides *when*, because it alone knows exactly when a
   film starts, pauses and ends. The owner added a requirement: every HA
   interaction is isolated, so a later move to approach 2 is simple.

## Design

### 1. The isolation boundary (backend)

The backend gets one interface, `HomeControl`, in its own module. Everything
else depends on this interface, never on HA:

| Operation | Meaning |
|---|---|
| `floor_rooms(floor) -> [Room(id, name, [Device])]` | rooms and devices for the screen |
| `house() -> [Device]` | the Huset row |
| `moods() -> [Mood(id, name, kind)]` | the Stämning row |
| `activate(device_id)` / `set_level(device_id, pct)` | tile presses |
| `lock(device_id)` / `unlock(device_id)` | lock tile, unlock only after confirm |
| `run_mood(mood_id, fade_s)` | scene or script |
| `snapshot(name, of_mood)` / `restore(name, fade_s)` | save and restore the room |
| `publish(event_name, data)` | tell the home what is happening (see §4) |

- `Device` and `Mood` are Home Player's own shapes: id, name, kind, on, level
  %, reachable. They are not HA state dicts.
- `HomeAssistantClient` is the only implementation. All HA knowledge lives
  there and nowhere else: services, templates, labels, `scene.create`, the
  0–255 brightness scale, areas and floors.
- The existing volume and TV-power paths keep working. They may move behind
  the same interface if that is cheap; that is the builder's call.
- The rule for review: `grep -r "homeassistant\|/api/services\|entity_id"`
  outside the adapter module and its tests should find nothing new.

### 2. Evening film lighting ("Följer filmen")

**What counts as "something started"** (owner, 2026-12-04: anything started
after 19:00, games included, and apps too if they come for free):

| Source | Start | Pause | End | Where it is known |
|---|---|---|---|---|
| Film or episode in Home Player's player | first non-paused report | `is_paused` | `stopped` or silent 120 s | backend, `report_playback` |
| Game stream (Moonlight) | stream started (first video) | none | stream ended | TV shell, `stream.rs` |
| Android app (SVT Play, Netflix …) | app window opened | none | app window closed | TV shell, `android.rs` |

- The shell already knows game and app starts and ends exactly. It reports
  them to the backend as one small "activity" message (`kind`, `started` or
  `ended`). These only come from the TV, so they need no client check.
- Games and apps have no pause, so they get Film at the start and the restore
  at the end. *(My call:)* one Film mood for all three. An optional
  `evening_lights.moods_by_kind` can later give games their own scene without
  a code change.
- *(My call:)* the kinds that count are configurable
  (`kinds: [film, game, app]`). The owner said SVT Play is mostly an
  afternoon thing, so all three are on by default, and the 19:00 window keeps
  afternoon use out.

A pure rules object, `EveningLights`. Its inputs are activity events (from
`report_playback`, next to `PlaybackActivity.note`), a clock and the
household setting. It acts only through `HomeControl`. It is tested with a
fake `HomeControl` and a fake clock.

Rules:

- **Window.** From `evening_start` (default 19:00) to `evening_end` (default
  05:00), local time.
- **Start.** The first non-paused report of a session inside the window,
  while the setting is on:
  1. `snapshot("before_film", of_mood=film)`, which saves the current state of
     the entities the Film scene touches;
  2. `run_mood(film, fade 4 s)`.
  
  A film already running when the window opens is left alone. Only a film
  *started* after 19:00 counts, as the owner put it.
- **Pause.** The `Paus` mood, after a short pause of about 2 s. This debounce
  stops a seek or quick skip from flashing the lights. Resume runs Film again.
- **End.** After `stopped`, wait a grace period (about 60 s). If no session
  starts playing within it (next episode, picking another film), then
  `restore("before_film", fade 4 s)`.
- **Hands off.** If anyone runs a mood or changes a ground-floor light from
  the TV screen during the film, the film session stops driving the lights.
  No pause or end changes after that, and no restore. Changes made from the
  HA app or a wall switch mid-film are not detected in v1.
- **Which player counts.** *(My call.)* Only the living-room TV box. A film
  on a phone or a laptop upstairs must never dim the ground floor.
  `PlaybackReport` does not say which client sent it today, so the TV's
  reports gain a client identity (a field or header set by the TV shell or
  web UI). Reports without it are ignored by `EveningLights`.
- **A run, not a session.** *(My call.)* A run starts at the first qualifying
  play and ends at restore. Autoplayed episodes and a new film picked within
  the grace period stay in the same run. One snapshot per run is taken at its
  start and never retaken from an already dimmed room.
- **What "hands off" covers.** *(My call.)* Running any mood (Godnatt
  included), or toggling or dimming any ground-floor light or Ambilight from
  the screen. The Marantz, the TV and the lock do not count. Hands-off lasts
  until the run ends.
- **A long pause.** *(My call.)* The room stays at Paus until the film stops
  or the session goes silent. The 600 s "not watching" rule of
  `PlaybackActivity` does not end a run.
- **A session that goes silent** (no report for 120 s, like
  `PlaybackActivity`: crash or reboot) ends the run as `stopped` would.
  A Power-key tap is handled in §2b.
- **Restart safety.** If the backend restarts mid-film, nothing is restored.
  The snapshot lives in HA as a temporary scene and is lost on an HA restart.
  Accept this; never guess.
- **Off for tonight.** The chip "Följer filmen efter 19 · På/Av" on the
  screen. Turning it off lasts until the next morning (when the window
  closes), then it is on again by itself. It is stored in the household
  settings file, so it survives a reboot. *(My calls:)* turned off during a
  run, it restores the room at once and ends the run. Turned off during the
  day, it covers that evening's window. The default (on) and the times
  live in backend config.

### 2b. Power key in the evening: offer Godnatt

The owner chose this on 2026-12-04. By default the lights are left as they
are when the box goes to sleep. Nothing is ever restored after a wake,
because the night update job wakes the box around 03:00.

Inside the evening window, a **Power tap** (today: TV off and suspend at
once) first shows a small overlay. It is in the style of the existing
power/game overlay (`system_overlay`):

```
        Godnatt?
  [🌙 Godnatt och sov]   [Bara sov]
```

- **"Godnatt och sov"** has focus first *(my call)*. It runs the Godnatt mood
  through `HomeControl` (ground floor off, front door locked), waits for HA
  to answer (up to about 5 s), then turns the TV off and suspends as today.
- **"Bara sov"** sleeps at once and leaves the lights as they are.
- A **second Power tap** chooses the focused button. **Back** cancels:
  nothing happens and the TV stays on.
- **No answer in about 15 s** means "Bara sov" *(my call: the safe default,
  since the owner chose leave-as-is)*.
- If HA does not answer, the box still sleeps. The overlay may show "Kunde
  inte nå Home Assistant" for a moment first.
- Any running evening run ends without restore.
- Outside the evening window, a Power tap behaves exactly as today. A Power
  **hold** (the power menu) is unchanged.

### 3. Moods in Home Assistant

These are created once in HA. The household then owns them and edits them in
the HA app. Scenes target **room groups**.

| Mood | HA entity | Contents (starting values, household may tune) |
|---|---|---|
| Film | `scene.home_player_film` | Vardagsrum 15 %, warm; Kök 10 %; Hall off; Ambilight on |
| Paus | `scene.home_player_paus` | Vardagsrum 40 %, warm; Kök 25 %; Hall off. Not shown in the Stämning row |
| Mys | `scene.home_player_mys` | Vardagsrum 40 %, warm; Kök 30 %; Hall 20 % |
| Allt ljust | `scene.home_player_allt_ljust` | All three groups 100 % |
| Godnatt | `script.home_player_godnatt` | All three groups off; `lock.lock` on `lock.ytterdorr` |

- Which moods appear in the Stämning row, and in what order, comes from config
  (an ordered list of mood ids). Film and Paus are named in config for
  `EveningLights`.
- **Seeding.** A small repo script creates these through HA's config API if
  they are missing. It **never overwrites** an existing one, so the household's
  tweaks survive. If the HTPC token lacks the admin rights the config API
  needs, the builder creates them once by hand in HA from the table above, and
  the script is then just documentation.

### 4. Ready for a move to HA

On every evening-relevant change, the backend calls
`publish("home_player_playback", {state: playing|paused|stopped, in_window,
following})`. The adapter fires it as an HA event. Home Player's own
`EveningLights` can be switched off in config (`evening_lights.enabled:
false`). Moving the behaviour to HA is then: write an HA automation on that
event and flip the flag. No code change.

### 5. The screen (web)

This replaces `web/src/components/home_assistant.rs`. The mock-up from the
session:

```
 Hemma                                   🎬 Följer filmen efter 19 · På
 Stämning   [🎬 Film] [🕯 Mys] [☀ Allt ljust] [🌙 Godnatt]
 Huset      [🔒 Ytterdörr: Låst] [📺 Ambilight] [🔊 Marantz]
 Vardagsrum [Hela rummet ▬▬▬──] [Taklampa soffbord: ej nåbar]
 Kök        [Hela köket ▬▬▬▬▬] [Taklampa 1] …
 Hall       [Hela hallen ─────] [Hallampa 1] …
```

- **Navigation.** Rows are walked like the homescreen: Up/Down moves between
  rows, Left/Right moves within a row. The chip is reachable by Up from the
  first row.
- **Mood tile.** A press runs it. A brief confirmation shows on the tile.
- **Light tile.** A press toggles it, and a bar shows the brightness. A **long
  press of Select** (the existing gesture) opens a small brightness panel
  where Left/Right moves in 10 % steps and Back closes it. The air-mouse
  pointer can also click a spot on the bar.
- **Lock tile.** If unlocked, a press locks it at once. If locked, a press asks
  "Lås upp ytterdörren?" with No focused first.
- **Huset row.** An ordered list of device ids in config: the front door,
  Ambilight and the Marantz. A press on a receiver or TV toggles power, not
  play/pause.
- **Room rows.** Every light, switch and lock in the area. The room group
  comes first, named "Hela rummet/köket/hallen" or simply the area name.
  Sensors are not shown in v1.
- **Unreachable devices** are dimmed with "Ej nåbar" and cannot be pressed.
- **Refresh.** The existing 5 s poll stays.
- **Strings.** Swedish and English strings go in Fluent `locales/`.

### 6. Config shape (backend, terranse role)

```yaml
home_assistant:
  url: http://home.edholm.cc:8123
  token: ${env:HA_TOKEN}
  tv: media_player.android_tv_2
  receiver: media_player.marantz_sr6009
  floor: entreplan
  house: [lock.ytterdorr, light.android_tv_ambilight, media_player.marantz_sr6009]
  moods: [scene.home_player_film, scene.home_player_mys,
          scene.home_player_allt_ljust, script.home_player_godnatt]
evening_lights:
  enabled: true
  start: "19:00"
  end: "05:00"
  film: scene.home_player_film
  pause: scene.home_player_paus
  goodnight: script.home_player_godnatt   # offered on a Power tap in the window
  kinds: [film, game, app]
  pause_delay_s: 2
  end_grace_s: 60
  fade_s: 4
```

The old `label` and `entities` keys go away. Nothing uses them today, since no
entity carries the label.

## Left to the builder

- Module and type names, and whether volume and TV power move behind
  `HomeControl` now.
- The exact pause debounce, end grace and fade, within the stated ranges.
- How the seeding script authenticates, or a hand-created fallback.
- Whether the rows reuse the homescreen row component or are their own.
- The exact HA calls for snapshot and restore. `scene.create` with
  `snapshot_entities` and `scene.turn_on` with `transition` are expected.

## Testing

- `EveningLights` unit tests with a fake clock and a fake `HomeControl`
  cover: game and app start and end; reports from another client ignored; a
  silent session; before and after the window; pause debounce; resume; autoplay inside
  the grace period; restore after the grace period; hands-off after a manual
  mood; turned off for tonight and back on in the morning; a film already
  running at 19:00.
- Adapter tests against a mocked HA (the existing `test_home_assistant.py`
  style).
- Web tests for row navigation, long-press brightness and the unlock confirm.
- Shell tests: a Power tap in the window shows the overlay; a tap outside it
  sleeps at once; the timeout sleeps without Godnatt; activity messages for
  stream and app start and end.
- A real check on the TV: start a film after 19:00, pause, resume, stop, and
  watch the living room.

## Follow-on (separate design)

Phone notifications to everyone at home:

- Both phones are registered (`mobile_app_pixel_8`,
  `mobile_app_elsas_telefon`).
- Their device trackers read `unknown`, so HA cannot tell who is home.
- terranse `ha-notify` targets one phone, and the last session left an HTTP 500
  open.
