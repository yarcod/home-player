# Home Assistant on the TV — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build three things:
- a rows-style Home screen (moods, house, rooms) driven through one isolated
  Home Assistant adapter;
- evening lighting that follows films and game streams on the living-room TV;
- a "Godnatt?" prompt on an evening Power tap.

**Architecture:**
- **Backend.** The backend gets a `HomeControl` interface (`home_control.py`).
  `HomeAssistantClient` is its only implementation and the only code that
  knows HA.
- **Evening rules.** A pure, tick-driven `EveningLights` state machine
  (`evening_lights.py`) gets playback and stream events from the existing
  routes. It acts only through `HomeControl`.
- **Web.** The web screen is rebuilt as rows. A new overlay mode, `goodnight`,
  is opened by the TV shell on a Power tap inside the evening window.

**Tech Stack:** Python 3 / FastAPI / httpx / pytest (backend, `uv`); Rust / Leptos (wasm) web UI; Rust / Tauri shell; Fluent locales; Nix role in `~/Repos/terranse`.

**Spec:** `docs/superpowers/specs/2026-12-04-ha-tv-dashboard-design.md`. Read
it first. It holds the rules, the anti-goals and the owner's decisions.

## Global Constraints

- **No HA outside the adapter.** Outside `backend/home_player/home_assistant.py`
  and its tests, no new code mentions HA services, `/api/`, templates,
  `entity_id` dict keys or the 0–255 brightness scale.
- **Never show or set** `alarm_control_panel.verisure_alarm`, and no alarm of
  any kind.
- **Window defaults:** `start` 19:00, `end` 05:00 local time. `pause_delay_s`
  2, `end_grace_s` 60, `fade_s` 4, film silence 120 s. The Godnatt overlay
  times out at 15 s and waits up to 5 s for HA.
- **Only a *start* counts.** Only a film or game *started* inside the window
  dims the room. Only reports with `from_tv: true` count.
- **What counts:** films (Home Player's player) and game streams. Android apps
  are **not** in scope (deferred).
- **Snapshot scene id** `home_player_before_film`, which HA exposes as
  `scene.home_player_before_film`.
- **Mood ids:**
  - `scene.home_player_film`
  - `scene.home_player_paus` (never in the Stämning row)
  - `scene.home_player_mys`
  - `scene.home_player_allt_ljust`
  - `script.home_player_godnatt`
- **Strings:** all UI text is in Fluent `locales/sv/home.ftl` and
  `locales/en/home.ftl`, Swedish as the default.
- **Unlock:** unlocking only ever happens after an on-screen confirm with
  **No** focused first.

## Review Focus

1. **HA unreachable at film start.** The snapshot fails, so the room must
   **not** be dimmed; there would be nothing to restore. The run stays idle.
   *(Test in Task 3.)*
2. **A film started at 18:55 and resumed after 19:00** never dims. Pause and
   resume are not a start. *(Task 3.)*
3. **Film ends, and a game stream starts within the grace period.** It stays
   the same run: no second snapshot, and one restore at the very end.
   *(Task 3.)*
4. **The chip is turned back on mid-film.** It must not dim the film that is
   already running. *(Task 3.)*
5. **The lock is in an odd state.** If it is `jammed`, `unlocking`, `locking`
   or `unavailable`, it cannot be pressed, and nothing ever unlocks without
   the confirm. *(Tasks 1 and 6.)*

---

### Task 1: `HomeControl` interface and the HA adapter

**Files:**
- Create: `backend/home_player/home_control.py`
- Modify: `backend/home_player/home_assistant.py` (replace label/entities/`to_entity`/`activate` with the adapter below; keep `ReceiverVolume`, `volume_from_state`, TV-power helpers untouched)
- Modify: `backend/home_player/config.py` (via `HomeAssistantConfig`)
- Test: `backend/tests/test_home_control_ha.py` (new; reuse the `FakeHA` MockTransport pattern from `backend/tests/test_home_assistant.py`, extended with `/api/config/...` and template answers)

**Interfaces:**
- Produces (`home_control.py`):
  ```python
  DeviceKind = Literal["light", "switch", "lock", "media", "other"]
  @dataclass(frozen=True)
  class Device:
      id: str; name: str; kind: DeviceKind
      on: bool | None          # lock: True = unlocked
      level: int | None        # 0-100, lights only
      reachable: bool
      group: bool              # a whole-room light group
      state: str               # raw word, for odd states ("jammed")
  @dataclass(frozen=True)
  class Room: id: str; name: str; devices: list[Device]
  @dataclass(frozen=True)
  class Mood: id: str; name: str
  class HomeControlError(Exception): ...
  class UnknownDevice(HomeControlError): ...
  class HomeControl(Protocol):
      async def floor_rooms(self) -> list[Room]
      async def house(self) -> list[Device]
      async def moods(self) -> list[Mood]
      async def activate(self, device_id: str) -> Device      # toggle; ValueError for a lock
      async def set_level(self, device_id: str, pct: int) -> Device
      async def lock(self, device_id: str) -> Device
      async def unlock(self, device_id: str) -> Device
      async def run_mood(self, mood_id: str, fade_s: float = 0) -> None
      async def snapshot(self, name: str, of_mood: str) -> None
      async def restore(self, name: str, fade_s: float = 0) -> None
      async def publish(self, event: str, data: dict) -> None
  ```
- Produces: `HomeAssistantConfig` gains the fields
  - `floor: str = "entreplan"`
  - `house: list[str] = []`
  - `moods: list[str] = []`
  - `hidden: list[str] = []`

  It loses `label` and `entities`. `HomeAssistantClient` implements
  `HomeControl`.

Behaviour the tests pin (HA specifics are allowed here only):
- **`floor_rooms`.** One `/api/template` call renders JSON: for each
  `floor_areas(floor)`, `{id, name: area_name, entities: area_entities}`. Then
  one `/api/states` call.
  - Keep `light`, `switch`, `lock` and `media_player` entities, minus `house`
    and `hidden` ids.
  - Within a room, the group comes first (`is_hue_group` true, or a list
    `entity_id` attribute), then the rest by name, case-folded.
  - States `unavailable` and `unknown` give `reachable=False`.
  - Brightness 0–255 becomes a rounded percentage.
- **`house`** returns `config.house`, in that order. Unknown ids are dropped.
- **`moods`** returns `config.moods` in order, named by `friendly_name`.
  Unknown ids are dropped.
- **`activate`:**
  - lights, switches and media players call `<domain>.toggle`;
  - a lock raises `ValueError`;
  - an id that is not reachable raises `HomeControlError`;
  - every other case returns the fresh `Device`.
- **`set_level(id, 0)`** calls `light.turn_off`. Otherwise it calls
  `light.turn_on {brightness_pct}`.
- **`lock` and `unlock`** call `lock.lock` and `lock.unlock`. `unlock` refuses
  (`HomeControlError`) unless the state is `locked`.
- **`run_mood`:** a `scene.*` id calls `scene.turn_on {entity_id, transition:
  fade_s}`. A `script.*` id calls `script.turn_on {entity_id}`.
- **`snapshot`** reads `GET /api/states/<of_mood>` → `attributes.entity_id`,
  then calls `scene.create {scene_id: name, snapshot_entities: [...]}`.
- **`restore`** calls `scene.turn_on {entity_id: "scene."+name, transition}`.
- **`publish`** does `POST /api/events/<event>` with the data.
- **Errors:** every HA error, timeout or 401 surfaces as `HomeControlError`.
  An id that does not match the existing `ENTITY_ID` regex raises
  `UnknownDevice` before any request.

- [ ] **Step 1: Write the failing tests.** Add `test_home_control_ha.py`.
  Use real ground-floor shapes: `light.vardagsrum_vardagsrum` (group),
  `light.vardagsrum_taklampa_soffbord` (unavailable),
  `lock.ytterdorr`, `switch.android_tv_screen_state` (hidden).

  Tests:
  - `test_rooms_follow_the_floor_with_group_first_and_hidden_left_out`
  - `test_unavailable_light_is_unreachable`
  - `test_brightness_is_a_percentage`, which asserts `128` → `50`.
  - `test_house_keeps_config_order_and_drops_unknown`
  - `test_moods_named_by_friendly_name_in_config_order`
  - `test_activate_toggles_by_domain`, which asserts a `light/toggle` call and
    a `media_player/toggle` call.
  - `test_activate_refuses_a_lock`
  - `test_set_level_zero_turns_off`
  - `test_unlock_only_from_locked`, covering `jammed`, `unavailable` and
    `unlocked`, all of which raise.
  - `test_run_mood_scene_fades_script_runs`
  - `test_snapshot_uses_the_moods_entities`
  - `test_restore_turns_on_the_snapshot_scene`
  - `test_publish_fires_an_event`
  - `test_unreachable_ha_raises_home_control_error`
  - `test_bad_id_never_reaches_ha`
- [ ] **Step 2: Run them and watch them fail.**
  Run: `cd backend && uv run pytest tests/test_home_control_ha.py -q`.
  Expected: an ImportError or failures.
- [ ] **Step 3: Implement.** Write `home_control.py` and the adapter methods
  in `home_assistant.py`. Delete `_labelled_ids`, `entities`, `to_entity`,
  `_SERVICES` and `is_actionable`, along with the old tests that covered only
  them in `test_home_assistant.py`. Keep the volume and TV tests.
- [ ] **Step 4: Run the whole backend suite.**
  Run: `cd backend && uv run pytest -q`. Expected: all pass.
- [ ] **Step 5: Commit.** Message: `feat(backend): one isolated Home
  Assistant adapter behind HomeControl`.

### Task 2: Home routes

**Files:**
- Modify: `backend/home_player/main.py`
  - Replace `GET /home-assistant` and
    `POST /home-assistant/entities/{entity_id}/activate`.
  - Keep `/home-assistant/tv*` and `/home-assistant/receiver/*` as they are.
- Test: `backend/tests/test_home_routes.py`

**Interfaces:**
- Consumes: `HomeControl`, `Device`, `Room`, `Mood` and `HomeControlError`
  from Task 1.
- `create_app(..., home_control: HomeControl | None = None)` is a new injection
  point for tests. If none is given, the app builds a `HomeAssistantClient`
  lazily, as `_require_home_assistant` does today.
- Produces these routes (JSON is `dataclasses.asdict`). Any `HomeControlError`
  gives 502, and `UnknownDevice` gives 404:
  - `GET /home` → `{"configured": bool, "moods": [Mood], "house": [Device],
    "rooms": [Room], "evening": <EveningLights.status() or null until Task 4>}`.
    When nothing is configured, the answer is `{"configured": false}` with
    empty lists.
  - `POST /home/devices/{device_id}/activate` → `Device`. A `ValueError` (a
    lock) gives 400.
  - `POST /home/devices/{device_id}/level` with body `{"pct": int 0..100}`
    → `Device`.
  - `POST /home/devices/{device_id}/lock` → `Device`
  - `POST /home/devices/{device_id}/unlock` → `Device`
  - `POST /home/moods/{mood_id}/run` → 204
- Produces the hook `_touched(kind: DeviceKind | None)`, called after a
  successful activate or level of a `light`, and after any mood run. It is a
  no-op until Task 4 wires it.

- [ ] **Step 1: Write the failing tests** with a `FakeControl`, an in-memory
  `HomeControl` that records its calls:
  - `test_home_lists_moods_house_rooms`
  - `test_home_unconfigured_is_not_an_error`
  - `test_activate_lock_is_400`
  - `test_level_out_of_range_is_422`
  - `test_unlock_passes_through`
  - `test_home_control_error_is_502`
  - `test_unknown_device_is_404`
  - `test_mood_run_is_204`
- [ ] **Step 2: Run** `uv run pytest tests/test_home_routes.py -q`.
  Expected: FAIL.
- [ ] **Step 3: Implement** the routes in `main.py`.
- [ ] **Step 4: Run** `uv run pytest -q`. Expected: all pass.
- [ ] **Step 5: Commit.** Message: `feat(backend): home routes for moods,
  house and rooms`.

### Task 3: `EveningLights` rules

**Files:**
- Create: `backend/home_player/evening_lights.py`
- Test: `backend/tests/test_evening_lights.py`

**Interfaces:**
- Consumes: `HomeControl` and `HomeControlError` (Task 1).
- Produces:
  ```python
  class Kind(StrEnum): FILM = "film"; GAME = "game"
  class EveningConfig(BaseModel):
      enabled: bool = True
      start: time = time(19, 0); end: time = time(5, 0)
      film: str = "scene.home_player_film"
      pause: str = "scene.home_player_paus"
      goodnight: str = "script.home_player_godnatt"
      pause_delay_s: float = 2; end_grace_s: float = 60
      fade_s: float = 4; silent_s: float = 120
      kinds: list[Kind] = [Kind.FILM, Kind.GAME]
  class EveningLights:
      def __init__(self, control: HomeControl, config: EveningConfig,
                   clock: Callable[[], datetime],
                   off_until: Callable[[], datetime | None],
                   set_off_until: Callable[[datetime | None], None]): ...
      def in_window(self, now: datetime | None = None) -> bool
      async def playing(self, session: str, kind: Kind, paused: bool) -> None
      async def ended(self, session: str) -> None
      async def touched(self) -> None
      async def set_following(self, on: bool) -> None
      async def goodnight(self) -> None   # raises HomeControlError if HA fails
      async def tick(self) -> None
      def status(self) -> dict   # {"in_window","following","start","end","run"}
  ```
  `run` is one of `idle`, `dimmed`, `paused`, `ending` or `hands_off`.
  `following` means `enabled` and not switched off for tonight.
  `EveningConfig` goes in `AppConfig` as `evening_lights: EveningConfig |
  None = None`.

Rules (all from the spec, §2):
- **Window.** `start <= t` or `t < end`, since the window crosses midnight.
- **From `idle`.** A not-paused `playing` call starts a run only if all of
  these hold: `kind` is in `kinds`, `following` is true, it is in the window,
  and the session is new (never seen before).
  - Then `snapshot("home_player_before_film", of_mood=film)` followed by
    `run_mood(film, fade_s)`, and the state becomes `dimmed`.
  - If the snapshot raises, do nothing more and stay `idle` (Review Focus 1).
  - A session first seen paused, or first seen before the window, is
    remembered as "not a start" and never starts a run.
- **In `dimmed`.** A paused report sets `paused_since`. On `tick`, once it has
  been paused for at least `pause_delay_s`, run `pause` and go to `paused`. A
  not-paused report clears `paused_since`.
- **In `paused`.** A not-paused report runs `film` and goes back to `dimmed`.
- **`ended(session)`.** The session is removed. When no run sessions remain,
  the state becomes `ending` with `grace_until = now + end_grace_s`. From
  `hands_off`, it stays `hands_off` but the grace timer still runs.
- **In `ending`.** A not-paused `playing` from any new session of a counted
  kind joins the run: it runs `film` (no snapshot, window not rechecked) and
  the state becomes `dimmed`. On `tick`, once past `grace_until`, call
  `restore(fade_s)` and go `idle`. From `hands_off`, go `idle` without
  restoring.
- **Silent film sessions.** On `tick`, a `film` session not heard from for
  `silent_s` counts as `ended`. Game sessions never go silent.
- **`touched()`** during a run sets the state to `hands_off`. From then on
  there are no mood changes and no restore.
- **`set_following(False)`.** Stores `off_until` as the next occurrence of
  `end` after now. If a run is going (not `hands_off`), restore now and go
  `idle`.
- **`set_following(True)`** clears `off_until` and never dims a film that is
  already playing (Review Focus 4).
- **`goodnight()`** runs `goodnight` (no fade) and goes `idle` without
  restoring.
- **Publishing.** On each change to playing, paused or stopped, call
  `publish("home_player_playback", {"state", "kind", "in_window",
  "following"})`. This happens even when `enabled` is false, and a publish
  error is only logged. When `enabled` is false, nothing else happens.
- **Errors.** Every other `HomeControlError` is logged and the state still
  moves on.

- [ ] **Step 1: Write the failing tests** with a `FakeControl` that records
  calls and can be set to fail, plus a mutable fake clock. Tests:
  - `test_film_after_seven_snapshots_then_dims`
  - `test_film_before_seven_is_left_alone`
  - `test_film_started_before_seven_never_dims_on_resume_after`
  - `test_window_crosses_midnight`, which checks 23:30 and 04:59 are in, and
    05:00 is out.
  - `test_short_pause_does_not_flash`, which pauses 1.5 s and asserts no
    pause mood.
  - `test_pause_raises_then_resume_dims`
  - `test_end_waits_for_grace_then_restores`
  - `test_next_episode_within_grace_keeps_the_run`, which asserts exactly one
    snapshot and one restore.
  - `test_game_after_film_within_grace_is_same_run`
  - `test_game_stream_dims_and_restores`
  - `test_silent_film_session_ends`
  - `test_touched_means_hands_off_and_no_restore`
  - `test_turning_off_mid_film_restores_now`
  - `test_turning_off_in_afternoon_covers_tonight`, which sets it at 14:00 and
    asserts `off_until` is 05:00 the next day.
  - `test_turning_on_mid_film_does_not_dim`
  - `test_snapshot_failure_never_dims`
  - `test_goodnight_runs_script_and_never_restores`
  - `test_disabled_only_publishes`
  - `test_paused_long_stays_paused`
- [ ] **Step 2: Run** `uv run pytest tests/test_evening_lights.py -q`.
  Expected: FAIL.
- [ ] **Step 3: Implement** `evening_lights.py`.
- [ ] **Step 4: Run** `uv run pytest -q`. Expected: all pass.
- [ ] **Step 5: Commit.** Message: `feat(backend): evening lights follow the
  film`.

### Task 4: Wire evening lights into the app

**Files:**
- Modify: `backend/home_player/main.py`
- Modify: `backend/home_player/settings_store.py`
- Modify: `backend/home_player/config.py`
- Test: `backend/tests/test_evening_routes.py`
- Test: `backend/tests/test_settings_store.py` (extend, or create if absent)

**Interfaces:**
- Consumes: Tasks 1–3.
- `PlaybackReport` gains `from_tv: bool = False`. `report_playback` calls
  `evening.playing(play_session_id, Kind.FILM, is_paused)`, or `ended` on
  `stopped`, only when `from_tv` is true. This happens next to
  `_playback.note`, before the Jellyfin forward, so a Jellyfin outage does not
  matter.
- `POST /system/stream-started` and `POST /system/stream-ended` accept an
  optional JSON body `{"from_tv": bool}` (a missing body means false). When
  `from_tv` is true they call `evening.playing("stream", Kind.GAME, False)` or
  `evening.ended("stream")`. Their existing behaviour is unchanged.
- `SettingsStore` gains:
  - `evening_off_until() -> datetime | None`
  - `set_evening_off_until(value: datetime | None) -> None`

  Both are stored as an ISO string under `"evening_off_until"`.
- New routes:
  - `GET /home/evening` → `status()`
  - `POST /home/evening` with body `{"following": bool}` → `status()`
  - `POST /home/goodnight` → 204, or 502 if HA failed
- `GET /home` now fills in `"evening"`.
- Task 2's `_touched` calls `evening.touched()`.
- A lifespan task calls `evening.tick()` every 1 s. It is cancelled on
  shutdown, the same way as the existing `_poll_tasks`.
- `create_app(..., evening_clock: Callable[[], datetime] | None = None)` is
  for tests. It defaults to local `datetime.now`.
- With no `evening_lights` config, every hook is a no-op and
  `GET /home/evening` gives 404.

- [ ] **Step 1: Write the failing tests.**
  - `test_tv_report_after_seven_dims`
  - `test_report_without_from_tv_is_ignored`
  - `test_stream_started_from_tv_dims`
  - `test_old_stream_started_without_body_still_204`
  - `test_mood_press_is_hands_off`
  - `test_chip_off_persists_in_settings`
  - `test_goodnight_route_runs_script`
  - `test_goodnight_ha_down_is_502`
  - `test_settings_round_trip_evening_off_until`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement** the wiring.
- [ ] **Step 4: Run** `uv run pytest -q`. Expected: all pass.
- [ ] **Step 5: Commit.** Message: `feat(backend): playback and streams drive
  the evening lights`.

### Task 5: Seed the moods in Home Assistant

**Files:**
- Create: `backend/home_player/seed_moods.py`, with the console script
  `home-player-seed-moods` in `backend/pyproject.toml`
- Test: `backend/tests/test_seed_moods.py`

**Interfaces:**
- `async def seed(client: httpx.AsyncClient, url: str, token: str) ->
  list[str]` returns the ids it created. The CLI reads `HA_URL` and `HA_TOKEN`
  from the environment, and its `--dry-run` prints what it would create.
- For each scene, `GET /api/config/scene/config/<id>`: a 200 means skip, and a
  404 means `POST` the config. Use the same pattern for the script at
  `/api/config/script/config/home_player_godnatt`. It never overwrites.
- The exact configs, with brightness in HA's 0–255 scale. `color_temp_kelvin`
  is 2700 for the kitchen and hall groups only; the living room supports
  brightness only.

  | Scene | `light.vardagsrum_vardagsrum` | `light.kok_kok` | `light.hall_hall` | extra |
  |---|---|---|---|---|
  | `home_player_film` (name "Film") | on, 38 | on, 26 | off | `light.android_tv_ambilight` on |
  | `home_player_paus` ("Paus") | on, 102 | on, 64 | off | |
  | `home_player_mys` ("Mys") | on, 102 | on, 77 | on, 51 | |
  | `home_player_allt_ljust` ("Allt ljust") | on, 255 | on, 255 | on, 255 | |

  The script `home_player_godnatt` (alias "Godnatt") has this sequence:
  1. `light.turn_off` on the three groups;
  2. `lock.lock` on `lock.ytterdorr`.

- [ ] **Step 1: Write the failing tests** against a MockTransport:
  - `test_creates_missing_moods`, which asserts the exact bodies for Film and
    Godnatt.
  - `test_never_overwrites_existing`
  - `test_dry_run_writes_nothing`
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement** the seed.
- [ ] **Step 4: Run** `uv run pytest -q`. Expected: all pass.
- [ ] **Step 5: Run it for real.** The design approved this one-time write to
  HA, and the token has config-API access (checked 2026-12-04).
  1. Run `HA_URL=http://home.edholm.cc:8123 HA_TOKEN=$(op read
     "op://HomeNetwork/HomeAssistant HTPC token/password") uv run
     home-player-seed-moods --dry-run`.
  2. Run it again without `--dry-run`.
  3. Check that `GET /api/states/scene.home_player_film` is 200.
- [ ] **Step 6: Commit.** Message: `feat(backend): seed the TV moods in Home
  Assistant`.

### Task 6: Web client: API, reports from the TV, and the rows screen

**Files:**
- Modify: `web/src/api.rs`. Replace `HaEntity`, `HaStatus`,
  `fetch_home_assistant` and `activate_entity`. Give the stream reports a
  body.
- Modify: `web/src/reporter.rs`. `report_body` gains `"from_tv"`.
- Modify: `web/src/bridge.rs`. Add `pub fn is_tv() -> bool`, which returns
  `can_set_refresh()`; only the HTPC shell drives a display, and the doc
  comment must say so.
- Rewrite: `web/src/components/home_assistant.rs`. Keep the component name
  `HomeAssistantScreen` and `HA_SCOPE`, so `sections.rs` and `rail.rs` stay
  as they are. Drop `HA_COLUMNS` if nothing else uses it.
- Modify: `web/styles/app.scss`. Replace the `.ha-grid` rules with row
  styles, keeping the `.ha-tile` look.
- Modify: `locales/sv/home.ftl` and `locales/en/home.ftl`.
- Test: `web/tests/home_screen_test.rs` (new). Update
  `web/tests/remote_menus_test.rs`, `reporter_test.rs` and `api_test.rs`
  where they use the old names.

**Interfaces:**
- Consumes: the JSON from Tasks 2 and 4.
- Produces these Rust types, mirroring the backend dataclasses:
  - `api::HomeDevice` with `id`, `name`, `kind`, `on: Option<bool>`,
    `level: Option<u8>`, `reachable`, `group`, `state`
  - `HomeRoom`
  - `HomeMood`
  - `EveningStatus` with `in_window`, `following`, `start: String`, `end`,
    `run`
  - `HomeStatus` with `configured`, `moods`, `house`, `rooms`,
    `evening: Option<EveningStatus>`
- Produces these functions:
  - `fetch_home`
  - `activate_device`
  - `set_device_level(base, id, pct)`
  - `lock_device`
  - `unlock_device`
  - `run_mood`
  - `set_following(base, on) -> EveningStatus`
  - `goodnight(base) -> Result<(), String>`
  - `report_stream_started(base, from_tv)` and
    `report_stream_ended(base, from_tv)`
- Pure helpers in `home_assistant.rs`, all of which the tests pin:
  - `pub fn level_step(level: Option<u8>, up: bool) -> u8` moves in 10 %
    steps, clamped to 0..=100, and treats `None` as 0.
  - `pub enum LockPress { LockNow, AskUnlock, Nothing }` and
    `pub fn lock_press(d: &HomeDevice) -> LockPress`. A press locks if the
    lock is `unlocked`, asks if it is `locked`, and does nothing otherwise
    (Review Focus 5).
  - `pub fn device_label(d: &HomeDevice) -> String` covers Ej nåbar, På · 60 %,
    Av, Låst, Upplåst, and the raw state for other words.
  - `pub fn following_chip(e: &EveningStatus) -> String` gives "Följer filmen
    efter 19 · På" or "… · Av", taking the hour from `start`.

Screen behaviour (spec §5):
- **Rows, top to bottom:** chip, Stämning (moods), Huset (house), then one row
  per room. Up and Down move between rows, Left and Right move within a row.
  The chip sits above the first row.
- **Group tile.** A room's group tile is labelled with a locale key
  `home-ha-all-lights` ("Alla lampor").
- **Pressing a tile:**
  - a mood runs it, and the tile shows "Klart" briefly (`home-ha-done`);
  - a light, switch or media device calls `activate_device`;
  - a lock follows `lock_press`. `AskUnlock` opens the confirm
    `home-ha-unlock-ask` ("Lås upp ytterdörren?"), with No focused, which
    calls `unlock_device` only on Yes.
- **Brightness.** A long press of Select on a light opens a brightness panel.
  Left and Right call `set_device_level` with `level_step`, and Back closes
  it. Use the existing long-press path in `web/src/input.rs`. A pointer click
  on a tile's bar sets the level from where it was clicked.
- **Unreachable devices** are `disabled`.
- **The chip** toggles `set_following`.
- **Refresh.** Keep the 5 s refresh.
- **Locale keys.** Add `home-ha-moods` (Stämning), `home-ha-house` (Huset),
  `home-ha-all-lights`, `home-ha-unreachable` (Ej nåbar), `home-ha-done`,
  `home-ha-unlock-ask`, `home-ha-following-on`, `home-ha-following-off`,
  `home-ha-yes` and `home-ha-no` in both languages. Rewrite `home-ha-empty`
  to point at the backend `home_assistant.floor` setting instead of the label.
- **Reports from the TV.**
  - `report_body(...)` gains `"from_tv": bridge::is_tv()`. Pass it in
    `ReportContext` as `from_tv: bool`, so the helper stays pure.
  - The two stream report calls in `web/src/lib.rs` (around line 492) pass
    `bridge::is_tv()`.

- [ ] **Step 1: Write the failing tests** in `home_screen_test.rs`:
  - `level_step_moves_by_ten_and_clamps`
  - `lock_press_by_state`, covering `locked`, `unlocked`, `jammed` and
    `unavailable`.
  - `device_label_cases`
  - `following_chip_reads_the_hour`
  - `report_body_carries_from_tv`, added to `reporter_test.rs`.
- [ ] **Step 2: Run them.**
  Run: `cd web && GECKODRIVER=$(nix path-info nixpkgs#geckodriver)/bin/geckodriver CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --target wasm32-unknown-unknown` (the `just` web test recipe, plus the driver).
  Expected: FAIL to compile.
- [ ] **Step 3: Implement** the API, the reporter, the bridge, the screen, the
  styles and the locales.
- [ ] **Step 4: Run** the same command. Expected: all pass. Run `cargo clippy
  --target wasm32-unknown-unknown` and expect it clean.
- [ ] **Step 5: Check it in the real UI.** Run the backend against the real HA
  and open the web UI in Firefox. Follow the `run` skill, or
  [[web-e2e-harness]] in memory. Walk the rows with the keys, open the
  brightness panel, and see the unlock confirm, but answer **No**. Take a
  screenshot.
- [ ] **Step 6: Commit.** Message: `feat(web): the Home screen in rows, with
  moods, house and rooms`.

### Task 7: The Godnatt prompt on an evening Power tap

**Files:**
- Modify: `shell/src-tauri/src/windows.rs`. Add `OverlayMode::Goodnight`,
  whose `as_str` is `"goodnight"`.
- Modify: `shell/src-tauri/src/lib.rs`. Change `on_power` and its
  `Tap::Sleep` branch.
- Modify: `shell/core/src/tv.rs`. Add the pure decision.
- Modify: `web/src/components/system_overlay.rs`. Add the
  `OverlayMode::Goodnight` view and `from_str("goodnight")`.
- Modify: `locales/sv/home.ftl` and `locales/en/home.ftl` (or `games.ftl`,
  where the power strings already are).
- Test: `shell/core` unit tests in `tv.rs`; `web/tests/overlay_test.rs`.

**Interfaces:**
- Consumes: `GET /home/evening` and `POST /home/goodnight` (Task 4).
- Produces, in `shell/core/src/tv.rs`:
  ```rust
  pub enum SleepTap { Sleep, AskGoodnight, Choose }
  pub fn sleep_tap(in_window: Option<bool>, goodnight_open: bool) -> SleepTap
  ```
  - `goodnight_open` gives `Choose`.
  - `Some(true)` gives `AskGoodnight`.
  - `None` (backend unreachable) or `Some(false)` gives `Sleep`.
- **Shell.** On `Tap::Sleep`:
  - read `GET /home/evening` with `backend_http::get_within(..., 1 s)` and
    parse `in_window`;
  - `AskGoodnight` calls `windows::show_overlay(app, OverlayMode::Goodnight)`;
  - `Choose` evals `document.activeElement && document.activeElement.click()`
    in the overlay window;
  - `Sleep` calls `me.sleep()` as today.

  Track "goodnight open" as the overlay being visible in that mode.
- **Web overlay view.** The title is `home-ha-goodnight-ask` ("Godnatt?").
  - `home-ha-goodnight-and-sleep` ("Godnatt och sov") is the primary button
    with first focus. It calls `api::goodnight` with a 5 s timeout. On error it
    shows `home-ha-goodnight-failed` ("Kunde inte nå Home Assistant") for
    1.5 s. Either way it then sleeps through the same `power("suspend",
    Busy::Sleeping, true)` path as the power menu.
  - `home-ha-just-sleep` ("Bara sov") sleeps the same way.
  - Back calls `close()`.
  - A 15 s timer chooses "Bara sov". It is cancelled on any key press or on
    close.
  - Pure helper: `pub fn goodnight_timeout_choice() -> &'static str`, which
    returns `"just-sleep"`, so the test pins the safe default.

- [ ] **Step 1: Write the failing tests.**
  - In `tv.rs`: `sleep_tap_asks_only_in_window`,
    `sleep_tap_unreachable_backend_sleeps` and
    `second_tap_chooses_focused`.
  - In `overlay_test.rs`: `goodnight_mode_parses` and
    `timeout_is_just_sleep`.
- [ ] **Step 2: Run them and watch them fail.**
  Run: `cd shell && cargo test -p home-player-shell-core`, plus the web test
  command from Task 6. Expected: FAIL.
- [ ] **Step 3: Implement** the shell and the overlay.
- [ ] **Step 4: Run** both suites and `cargo build` in `shell/src-tauri`.
  Expected: pass.
- [ ] **Step 5: Commit.** Message: `feat(shell): offer Godnatt on an evening
  Power tap`.

### Task 8: Live config, deploy, and the TV check

**Files:**
- Modify (in `~/Repos/terranse`): `nix/roles/home-player.nix`, the
  `home_assistant` block at around line 148.

**Steps:**
- [ ] **Step 1: Set the role's config** in a terranse branch to:
  ```nix
  home_assistant = {
    url = "http://home.edholm.cc:8123"; token = ref "HA_TOKEN";
    tv = "media_player.android_tv_2"; receiver = "media_player.marantz_sr6009";
    floor = "entreplan";
    house = [ "lock.ytterdorr" "light.android_tv_ambilight" "media_player.marantz_sr6009" ];
    moods = [ "scene.home_player_film" "scene.home_player_mys"
              "scene.home_player_allt_ljust" "script.home_player_godnatt" ];
    hidden = [ "switch.android_tv_screen_state" "switch.android_tv_ambilight_hue" ];
  };
  evening_lights = { enabled = true; };
  ```
  Then run `nix flake check` in terranse. Expected: it passes, and the
  generated YAML contains the new keys.
- [ ] **Step 2: Merge and push** both repos, so the nightly picks them up.
  Follow [[htpc-deploy-pipeline-gotchas]]: never switch the box during a live
  stream.
- [ ] **Step 3: Owner check on the TV, after 19:00.** Walk through each:
  1. Open the Home screen, and the rows show.
  2. Start a film: the living room dims within about 5 s.
  3. Pause: the lights rise.
  4. Resume: they dim again.
  5. Stop and wait 60 s: the room is restored.
  6. Do the same with a game stream.
  7. Tap Power: Godnatt appears. Press Back, and the TV stays on.

  Check the backend journal for `evening` lines. The owner does the TV check;
  record the outcome in memory.
- [ ] **Step 4: Commit** the terranse change. Message: `feat(htpc): Home
  screen moods and evening lights`.
