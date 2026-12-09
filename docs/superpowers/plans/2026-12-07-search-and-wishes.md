# Search, Wishes and Voice Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One search, opened from a top-right button, any printable key or the remote's voice key. It finds what the box already has and what Seerr could get. A wish from the TV lands as pending, and an adult approves it from a Home Assistant phone notification.

**Architecture:** The backend federates: `GET /search/local` (Jellyfin server-side search, plus games and apps held in memory) and `GET /search/wishes` (Seerr search, filtered by age, ranked, dedup'd on TMDB/TVDB id against the whole library). `POST /wishes` requests as a non-admin Seerr user and stops there: approval happens in Home Assistant and Seerr (spec §6.4), not in Home Player. Voice is recorded by the backend from the remote's ALSA device and transcribed by a whisper.cpp server on the box itself (Task 17). The shell routes the voice key: to the web, to Android (typed into the app), or nowhere (games).

**Tech Stack:** Python 3.12 + FastAPI + httpx + websockets + pytest (backend, `uv`); Rust + Leptos + wasm-bindgen-test (web); Rust/Tauri (shell); whisper.cpp `whisper-server` (NixOS service); terranse `android` role (separate repo).

**Spec:** `docs/superpowers/specs/2026-12-07-search-and-wishes-design.md`

## Global Constraints

- Backend tests: from `backend/`, `uv run pytest`.
- Web tests: from `web/`, `GECKODRIVER=<scratchpad>/geckodriver-link/bin/geckodriver cargo test --target wasm32-unknown-unknown`. Build the driver with `nix build nixpkgs#geckodriver --out-link <scratchpad>/geckodriver-link`. **Stop `trunk serve` first**, because both take the cargo target lock.
- Shell tests: from `shell/`, `cargo test`.
- Identity is the TMDB id (movies) and the TVDB id, falling back to TMDB (series), namespaced `tmdb:<id>` / `tvdb:<id>` as in `JellyfinProvider.watched_ids`. **Never match on title.** An item with no usable id is shown as itself and never merged.
- Wishes from the TV are **never auto-approved**. Every `POST /api/v1/request` from Home Player carries the wish user (`X-API-User: <wish_user_id>`, or the fallback Task 1 settles).
- Every upstream failure is fail-soft. Seerr down → `wishes: []` plus `"unavailable": true`, and `/search/local` is never affected. HA down → the wish still succeeds and the notification is logged as failed. Gateway down → the voice note is shown and typing still works.
- Age limit: `adult: true` is always dropped. `max_certification` defaults to `"15"` (Swedish, falling back to US). **A rating that can't be found hides the result.**
- Decline cooldown `decline_cooldown_days` defaults to `30`, counted from the declined request's `updatedAt`.
- Typing debounce **350 ms**. Voice transcripts search at once.
- Voice: device found by **name** "BLE Remote", never by card number. Recording ends after **1 s** of silence once speech was heard, **4 s** with no speech, or **8 s** at most. A recording nobody spoke in is never transcribed. Web gives up after 10 s waiting for the recording to end and 8 s for the text.
- All HA calls live in `backend/home_player/home_assistant.py` behind `HomeControl`.
- UI copy is Swedish-first. Every string goes through `locales/{en,sv}/*.ftl` (`locales/README.md`).
- Do not touch `containment/` (retired).
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Verify every commit lands on the feature branch, not master (subagents may run git in the main checkout).

## Review Focus

1. **The backside keyboard while the search field has focus.** Backspace, Space, Enter, Left and Right must edit the text, not drive the global key handling. Backspace must never mean Back, and Escape/Back on a non-empty field clears it. Test in Task 11.
2. **Swedish and accented text.** A query for "pokemon" finds "Pokémon", and "är" still finds "Är"/"är" titles. Folding must not crash on emoji or combining marks. Test in Task 2.
3. **Seerr slow or down mid-typing.** A late answer for "spi" must never overwrite results for "spider", and a dead Seerr shows a quiet note under "Kan önskas" while "Hemma" works. Tests in Task 4 (backend) and Task 11 (web).
4. **Voice key pressed again while recording or transcribing.** A second `/voice/start` restarts the recording rather than starting a second `arecord`, and a `/voice/stop` with nothing recording returns `{"text": ""}`. Test in Task 7.
5. **Önska pressed twice, or for something already requested.** Only one Seerr request ever exists. The backend treats Seerr's "already requested" answer as success, and the web disables the button while the call is in flight. Tests in Task 5 and Task 12.

---

### Task 1: Probes (manual, before any code)

Settle what the spec leaves to measurement. Write each answer into a `## Probe results` section at the bottom of this plan and commit it. Later tasks read their values from there.

- [ ] **Step 1: Voice key.** On the HTPC: `sudo evtest` on each `usb-ZhenYe_Tech_BLE_Remote-*event*` node, then press the voice key. Record the node, the code (`KEY_*` name and number), and whether a release (`value 0`) comes on letting go. Also record what the mic capture shows during the press (`arecord -D hw:CARD=Remote -f S16_LE -r 16000 -d 3 /tmp/v.wav`, then play it back). Some remotes only open the mic while the key is held.
- [ ] **Step 2: Seerr wish user.** In Seerr, create a local user "TV" with the Request permission and **without** Auto-Approve. Then `curl -H "X-Api-Key: …" -H "X-API-User: <id>" -X POST /api/v1/request -d '{"mediaType":"movie","mediaId":<tmdb>}'` with a throwaway title. Record whether the request is pending and attributed to TV. If the header is ignored, record that the fallback is the TV user's own API key (Settings → Users → TV). Delete the test request.
- [ ] **Step 3: Seerr shapes.** Record, from the live instance:
  - `/api/v1/search?query=frost` (fields `mediaType`, `id`, `adult`, `popularity`, `voteCount`, `releaseDate`/`firstAirDate`, `mediaInfo.status`, `mediaInfo.tvdbId`);
  - where the movie detail holds its certification (`releases.results[iso_3166_1=SE|US].release_dates[].certification`);
  - where the TV detail holds it (`contentRatings.results[iso_3166_1=SE|US].rating`);
  - `/api/v1/request?filter=declined` (`status` 3, `updatedAt`, `media.tmdbId`);
  - the status code Seerr returns when requesting an already-requested title.
- [ ] **Step 4: Speech latency.** From the HTPC, POST a 3 s Swedish clip ("Frost", "Spindelmannen", "Paw Patrol") to `http://<ai-vm>:8090/asr?language=en`:
  - with no speech session open: expect 503 today;
  - after `POST /session/open`: time the open → ready gap, and the warm transcription.

  Record the numbers. **Decision rule:** if open → ready is more than 2 s, Task 8 adds a resident search model (KB-whisper small on CPU), instead of opening a session per voice search.
- [ ] **Step 5: Commit** the probe results.

### Task 2: Matching and ranking (pure)

**Files:**
- Create: `backend/home_player/search.py`
- Test: `backend/tests/test_search.py`

**Interfaces:**
- Produces:
  - `fold(text: str) -> str`: NFKD, combining marks stripped, casefolded, whitespace collapsed.
  - `match_tier(query: str, title: str) -> int | None`: 0 exact, 1 prefix, 2 word-prefix, 3 substring, `None` no match; on folded text.
  - `rank_local(query: str, items: list[Item]) -> list[Item]`: matching items, grouped movie/series → game → app, then by tier, then by title.
  - `wish_score(popularity: float, vote_count: int, released: str | None, today: date) -> float`: higher is better; log-scaled popularity and votes, plus a recency boost that decays over about 3 years. Weights are module constants, to tune.
  - `certification_allows(rating: str | None, limit: str) -> bool`: Swedish ladder `Btl < 7 < 11 < 15 < 18`. US ratings are mapped onto it (`G,TV-Y,TV-G→Btl`, `TV-Y7→7`, `PG,TV-PG→11`, `PG-13,TV-14→15`, `R,NC-17,TV-MA→18`). `None` or unknown → `False`.

- [ ] **Step 1: Write the failing tests**

```python
def test_fold_strips_accents_and_case():
    assert fold("  Pokémon  ÄR ") == "pokemon ar"
    assert fold("🦖 Dino") == "🦖 dino"

def test_tiers():
    assert match_tier("frost", "Frost") == 0
    assert match_tier("fro", "Frost 2") == 1
    assert match_tier("olaf", "Frost: Olafs äventyr") == 2
    assert match_tier("rost", "Frost") == 3
    assert match_tier("xyz", "Frost") is None

def test_rank_local_groups_media_before_games_and_apps(): ...
    # items: app "Frost Chat", game "Frostpunk", movie "Frost" → movie, game, app

def test_popular_recent_beats_obscure_exact():
    today = date(2026, 12, 7)
    assert wish_score(250.0, 9000, "2024-05-01", today) > wish_score(0.6, 3, "1987-01-01", today)

def test_certifications():
    assert certification_allows("11", "15")
    assert certification_allows("PG-13", "15")
    assert not certification_allows("R", "15")
    assert not certification_allows(None, "15")
    assert not certification_allows("weird", "15")
```

- [ ] **Step 2: Run** `uv run pytest tests/test_search.py -v`. Expect FAIL (import error).
- [ ] **Step 3: Implement** the five functions in `search.py`.
- [ ] **Step 4: Run** the same command. Expect PASS.
- [ ] **Step 5: Commit** `feat(backend): search matching, ranking and age ladder`.

### Task 3: `GET /search/local`

**Files:**
- Modify: `backend/home_player/providers/jellyfin.py` (new methods), `backend/home_player/main.py` (route)
- Test: `backend/tests/providers/test_jellyfin.py` (or the existing Jellyfin test file), `backend/tests/test_search_api.py`

**Interfaces:**
- Consumes: `rank_local`, `match_tier` (Task 2).
- Produces:
  - `JellyfinProvider.search(query: str, limit: int = 30) -> list[Item]`: `/Users/{uid}/Items?searchTerm=…&IncludeItemTypes=Movie,Series&Recursive=true&Fields=ProviderIds,Overview&Limit=…`, mapped through `_map_item`. Raises on transport failure.
  - `JellyfinProvider.library_ids() -> set[str]`: namespaced `tmdb:`/`tvdb:` ids of **every** movie and series in the library, cached like `library()` (same TTL and shielded single fetch). The id-collecting loop is shared with `watched_ids` and moves into a helper `_external_ids(items) -> set[str]`.
  - `GET /search/local?q=` → `{"items": [Item…]}`, run through `resolve_item(i, caps)` like `/requests`. Empty when `len(fold(q)) < 2`.
  - Games come from `registry.get("gamesync").catalogue()`, and apps from `_cache` rows whose items have `type == ItemType.APP` (or the existing app type). Both are filtered by `match_tier`. Jellyfin results keep Jellyfin's order inside the film/series group, and the other groups are ranked by `rank_local`.

- [ ] **Step 1: Write the failing tests**
  - `test_search_maps_jellyfin_hits` (respx fake: two hits come back as Items with play actions);
  - `test_library_ids_cover_whole_library` (`{"tmdb:1","tvdb:2"}` from mixed-case `ProviderIds`);
  - `test_search_local_merges_sources_in_group_order`;
  - `test_search_local_survives_jellyfin_down` (Jellyfin raises → games/apps still returned, 200);
  - `test_search_local_short_query_is_empty` (`q="a"` → `[]`, no upstream call);
  - `test_search_local_encodes_query` (`q="tom & jerry?"` reaches Jellyfin as `searchTerm=tom & jerry?`).
- [ ] **Step 2: Run** `uv run pytest tests/test_search_api.py tests/providers -k search -v`. Expect FAIL.
- [ ] **Step 3: Implement** the provider methods and the route.
- [ ] **Step 4: Run** the full suite `uv run pytest`. Expect PASS.
- [ ] **Step 5: Commit** `feat(backend): /search/local across Jellyfin, games and apps`.

### Task 4: `GET /search/wishes`

**Files:**
- Modify: `backend/home_player/providers/jellyseerr.py`, `backend/home_player/main.py`
- Test: `backend/tests/providers/test_jellyseerr.py`, `backend/tests/test_search_api.py`

**Interfaces:**
- Consumes: `wish_score`, `certification_allows`, `match_tier` (Task 2); `JellyfinProvider.library_ids()` (Task 3).
- Produces:
  - Provider config read in `setup`: `max_certification: str = "15"`, `decline_cooldown_days: int = 30`, `wish_user_id: int | None`.
  - `JellyseerrProvider.search(query: str) -> list[dict]`: raw `movie`/`tv` results only.
  - `JellyseerrProvider.rating(media_type: str, tmdb_id: int) -> str | None`: SE, then US, from the detail (shapes per Task 1). Cached per `(type, id)` for 24 h, and a failure caches `None` for 10 min.
  - `JellyseerrProvider.declined() -> dict[str, datetime]`: namespaced id → `updatedAt`, cached for `poll_interval`.
  - `wish_item(result: dict, state: str) -> Item`: `id="wish:<movie|tv>:<tmdb>"`, `type=ItemType.UPCOMING`, TMDB art like `_item`, `metadata`: `wish_state` ∈ `wishable|requested|approved|downloading|declined`, plus `tmdb_id`, `tvdb_id`, `year` and `overview`. The action is `DETAILS`.
  - `GET /search/wishes?q=` → `{"items": [...], "unavailable": bool}`. Pipeline:
    1. search;
    2. drop `adult`;
    3. drop results whose id is in `library_ids()`; an available result not found locally is dropped and logged;
    4. set the state from `mediaInfo.status` (pending→`requested`, approved→`approved`, processing→`downloading`) and from `declined()` within the cooldown (→`declined`);
    5. look up ratings in parallel (semaphore 5) and drop what `certification_allows` refuses;
    6. sort by `(match_tier, -wish_score)`.

    Short query → empty.

- [ ] **Step 1: Write the failing tests**
  - `test_owned_title_is_not_wishable` (search hit tmdb 109445, library has `tmdb:109445` → absent);
  - `test_adult_dropped`, `test_unrated_hidden`, `test_rated_18_hidden_at_15`;
  - `test_declined_within_cooldown_shows_declined` / `test_declined_after_cooldown_is_wishable` (fake clock);
  - `test_pending_shows_requested_state`;
  - `test_popular_first` (two prefix matches, popular one first);
  - `test_seerr_down_returns_unavailable` (→ `{"items": [], "unavailable": true}`, 200);
  - `test_rating_cached` (second search makes no detail call).
- [ ] **Step 2: Run** `uv run pytest -k "wish or seerr" -v`. Expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `uv run pytest`. Expect PASS.
- [ ] **Step 5: Commit** `feat(backend): /search/wishes from Seerr, age-filtered and ranked`.

### Task 5: `POST /wishes`

**Files:**
- Modify: `backend/home_player/providers/jellyseerr.py`, `backend/home_player/main.py`
- Test: `backend/tests/test_wishes_api.py`

**Interfaces:**
- Produces:
  - `JellyseerrProvider.wish(media_type: str, tmdb_id: int, as_user: int | None) -> int`: posts `{"mediaType", "mediaId", "seasons": "all"}` for tv, with the wish user per Task 1, and returns the Seerr request id. Seerr's "already requested" answer (code from Task 1) is success, returning the existing request's id (looked up from `/api/v1/media/…` or the request list). This is the single function profiles will later pass a different user to.
  - `POST /wishes` body `{"media_type": "movie"|"tv", "tmdb_id": int}` → `{"request_id": int, "state": "requested"}`. 503 when Seerr is down, 404 when `jellyseerr` isn't configured. On success it repolls `jellyseerr` (the existing `repoll({"jellyseerr"})`), then calls the notifier hook `app.state.wish_notifier.wished(...)` if one is set (Task 6). The response does not wait for the notifier.

- [ ] **Step 1: Write the failing tests**
  - `test_wish_posts_as_tv_user` (asserts the header/key from Task 1 and `seasons: "all"` for tv);
  - `test_wish_twice_is_one_request` (second call answered "already requested" → 200, same id);
  - `test_wish_repolls_upcoming`;
  - `test_wish_without_seerr_is_404`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `uv run pytest` and expect PASS.
- [ ] **Step 5: Commit** `feat(backend): wish for a title as the TV user`.

### Task 6: Home Assistant wish notifications

**Files:**
- Modify: `backend/home_player/home_assistant.py`, `backend/home_player/home_control.py` (protocol), `backend/home_player/main.py` (lifespan task)
- Create: `backend/home_player/wish_notify.py`
- Test: `backend/tests/test_wish_notify.py`, `backend/tests/test_home_assistant.py`

**Interfaces:**
- Consumes: `JellyseerrProvider` (Task 5); `HomeAssistantConfig`.
- Produces:
  - `HomeAssistantConfig.wish_notify: list[str] = []` (e.g. `"notify.mobile_app_pixel_8"`, validated `^notify\.[a-z0-9_]+$`).
  - `HomeAssistantClient.notify(service: str, title: str, message: str, data: dict) -> None` (POST `/api/services/notify/<name>`).
  - `HomeAssistantClient.events(event_type: str) -> AsyncIterator[dict]`: a websocket to `/api/websocket` (auth, then `subscribe_events`). It reconnects with backoff forever and yields each event's `data`. It uses `websockets`, as `arr_events.py` does.
  - `JellyseerrProvider.approve(request_id: int)` / `decline(request_id: int)` with the admin key; `request_url(request_id) -> str` (`<seerr>/requests?…`, the page to open on tap).
  - `WishNotifier(control, seerr, services, repoll)` with:
    - `wished(request_id, title, year, poster_url)`: sends to every service with `data={"tag": f"hp-wish-{id}", "image": poster, "clickAction": url, "url": url, "actions": [{"action": f"HP_WISH_APPROVE_{id}", "title": "Godkänn"}, {"action": f"HP_WISH_DECLINE_{id}", "title": "Neka"}]}`. The title is "Ny önskan", and the message is `"{title} ({year}) önskades på TV:n"`;
    - `run()`: consumes `events("mobile_app_notification_action")`, acts only on `HP_WISH_(APPROVE|DECLINE)_(\d+)`, then calls approve/decline, `repoll({"jellyseerr"})`, and re-sends with the same tag and no actions ("Godkänd: …" / "Nekad: …");
    - after each reconnect, `repoll({"jellyseerr"})` once.
  - Lifespan: started only when `home_assistant.wish_notify` is non-empty and `jellyseerr` is configured. Set as `app.state.wish_notifier`.

- [ ] **Step 1: Write the failing tests** (use `tests/ha_fake.py`; extend it with a websocket event feed if absent)
  - `test_wished_sends_actionable_notification_to_each_service`;
  - `test_approve_action_approves_and_replaces_notification`;
  - `test_foreign_actions_ignored` (`"SOMETHING_ELSE"` → no Seerr call);
  - `test_ha_down_does_not_fail_the_wish` (notify raises → logged, no exception);
  - `test_events_reconnects_after_drop`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `uv run pytest` and expect PASS.
- [ ] **Step 5: Commit** `feat(backend): approve wishes from a Home Assistant notification`.

### Task 7: Voice recording and transcription (backend)

**Files:**
- Create: `backend/home_player/voice.py`
- Modify: `backend/home_player/config.py` (`VoiceConfig`), `backend/home_player/main.py`
- Test: `backend/tests/test_voice.py`

**Interfaces:**
- Produces:
  - `VoiceConfig(gateway_url: str, device_name: str = "BLE Remote", timeout_s: float = 8, max_s: float = 6, silence_s: float = 1, language: str = <per Task 1/8>)`, as `AppConfig.voice: VoiceConfig | None`.
  - `find_capture_device(name: str, cards_text: str) -> str | None`: parses `/proc/asound/cards` and returns `hw:CARD=<id>`.
  - `Recorder(spawn=…)` with `start() -> None` (kills any running recording first), `stop() -> bytes` (WAV; `b""` if nothing was recording), and `done: asyncio.Event` (set on the cap or on silence). `arecord -D <dev> -f S16_LE -r 16000 -c 1 -t wav`, with silence judged by RMS on 100 ms chunks (threshold is a module constant).
  - `transcribe(client, cfg, wav: bytes) -> str`: multipart POST to `{gateway_url}/asr?language=…`, timeout `timeout_s`. 503/timeout raise `VoiceUnavailable`.
  - Routes:
    - `POST /voice/start` → 204, 503 if no device or no `voice` config;
    - `POST /voice/stop` → `{"text": str}`; waits up to `max_s` for `done` if the key sends no release (per Task 1); 503 `{"detail": "voice unavailable"}` on `VoiceUnavailable`;
    - `POST /voice/stop?to=android` → transcribes and returns `{"text"}`; the shell types it (Task 9).
  - The backend service user needs ALSA access: add it to the `audio` group in the NixOS module (`nix/modules/…` where the backend service is defined).

- [ ] **Step 1: Write the failing tests**
  - `test_find_device_by_name_not_index` (fixture with the BLE Remote on card 1 → `hw:CARD=Remote`);
  - `test_start_twice_restarts` (fake spawn records two spawns, first killed);
  - `test_stop_without_start_is_empty`;
  - `test_silence_ends_recording` (fake stream: speech then 1 s of zeros → `done` set);
  - `test_gateway_503_is_voice_unavailable`;
  - `test_routes_503_without_config`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `uv run pytest` and expect PASS.
- [ ] **Step 5: Commit** `feat(backend): record the remote's mic and transcribe on the AI VM`.

### Task 8: lalapp speech gateway: Swedish search transcription

**Repo:** `~/Repos/lalapp`, branch `feat/home-player-search-asr`. Deployed by the terranse `llm` role.

**Files:**
- Modify: `services/speech-gateway/gateway/app.py`, `gateway/engines.py`
- Test: `services/speech-gateway/tests/test_app.py` (or the existing app test)

**Interfaces:**
- Produces: `POST /asr?language=sv&purpose=search` → `{"text": str}`. With `purpose=search`, **no GPU session is required**. It uses the resident search model chosen in Task 1, Step 4: KB-whisper small on CPU, kept loaded, or the CUDA model if the session is already open. FreeLingo's existing `en`/`es` behaviour is unchanged.

- [ ] **Step 1: Write the failing tests**
  - `test_search_purpose_accepts_sv`;
  - `test_search_purpose_needs_no_session` (session closed → 200, fake engine called);
  - `test_existing_en_es_unchanged`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the gateway tests and expect PASS. Time a real 3 s Swedish clip on the AI VM (target under 2 s end to end).
- [ ] **Step 5: Commit**, deploy via the terranse `llm` role, and record the measured latency in the probe results.

### Task 9: Shell: the voice key

> **Revised 2026-12-07** (owner: press to start, the input ends when the utterance ends). There is no release event and no `VoiceEnd`.

**Files:**
- Modify: `shell/core/src/input/mapping.rs` (`KEY_VOICE = 582` (KEY_VOICECOMMAND, scan 0xc00cf, measured 2026-12-09: one press = one press + one release, no repeat), `RemoteKey::Voice`, `Dir::Voice` with `as_str` `"voice"`), `shell/src-tauri/src/lib.rs` (`on_key`), `shell/src-tauri/src/android.rs` (`type_text`)
- Test: in-file `#[cfg(test)]` modules as existing.

**Interfaces:**
- Consumes: `/voice/start`, `/voice/finish`, `/voice/stop?wait=true&to=android` (Tasks 7, 15).
- Produces: routing in `Remote::on_key(RemoteKey::Voice)` on key **press** only:
  - `windows::main_in_front(app)` → emit `InputEvent { dir: Dir::Voice, source: Source::Key }` to the web. The web calls the backend itself (Task 16).
  - `android::is_open()` → if no Android voice capture is running: a thread POSTs `/voice/start`, then `/voice/stop?wait=true&to=android`, then `android::type_text(&text)` (runs `android-launch --type <text>`, Task 10) when the text is non-empty. If one is running, POST `/voice/finish`.
  - Anything else (a stream or game in front) → nothing.

- [ ] **Step 1: Write the failing tests**
  - `voice_key_maps` (`map_remote_key(KEY_VOICE) == Some(RemoteKey::Voice)`);
  - `dir_voice_string` (`"voice"`);
  - `voice_route` as a pure fn `voice_route(main_in_front: bool, android_open: bool) -> VoiceRoute { Web, Android, Ignore }`, tested on all four combinations (main in front wins).
- [ ] **Step 2: Run** `cargo test` in `shell/` and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` and expect PASS.
- [ ] **Step 5: Commit** `feat(shell): route the remote's voice key`.

### Task 10: terranse: `android-launch --type`

**Repo:** `~/Repos/terranse`, branch `feat/android-type-text`. Wherever `android-launch` and its root socket service are defined.

**Interfaces:**
- Produces: `android-launch --type <text>`, which sends text over the existing socket protocol. The root side runs `waydroid shell -- input text <escaped>`. Spaces become `%s`, shell metacharacters are passed as one argv element (never through a shell string), and the text is limited to 200 chars and printable characters. Non-ASCII (å, ä, ö) → `input text` drops it on some Android builds. If Task 10's manual test shows that, fall back to the `ADB_INPUT`-free path `cmd clipboard` + paste keyevent, and note it.

- [ ] **Step 1: Write the failing test** in the role's existing test harness (or a NixOS VM test if that is the pattern): the escaping function maps `"spider man & co"` to the argv `["input","text","spider%sman%s&%sco"]`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** and expect PASS. On the HTPC with SVT Play's search field focused, `android-launch --type "Bolibompa"` types it.
- [ ] **Step 5: Commit** (terranse conventions) and ship with the next HTPC deploy.

### Task 11: Web: the search screen

**Files:**
- Create: `web/src/components/search.rs`, `web/src/search_state.rs` (pure debounce/staleness logic), `locales/en/search.ftl`, `locales/sv/search.ftl`, `web/tests/search_test.rs`
- Modify: `web/src/api.rs`, `web/src/lib.rs` (`SelectRoute::Search`, top-right button, printable-key entry), `web/src/input.rs` (`"voice"`/`"voice-end"` → `Direction::Voice`/`Direction::VoiceEnd`), `web/src/nav.rs` (the two `Direction` variants), `web/src/model.rs` if `Item` metadata accessors are needed, `web/styles/…`

**Interfaces:**
- Consumes: `/search/local`, `/search/wishes` (Tasks 3–4).
- Produces:
  - `api::search_local(base, q, caps, signal: &AbortSignal) -> Result<Vec<Item>, String>`; `api::search_wishes(base, q, caps, signal) -> Result<WishResults { items: Vec<Item>, unavailable: bool }, String>`. The query is URL-encoded.
  - `SearchState` (pure, testable without DOM):
    - `type_text(&mut self, text, now_ms) -> Option<Query>` (schedules; returns the query to fire when `now_ms - last_edit >= 350`);
    - `set_voice_text(&mut self, text) -> Query` (fires at once);
    - `accept_local(&mut self, query_id, items) -> bool` / `accept_wishes(…) -> bool`, which return false (and drop) for a stale `query_id`;
    - `back(&mut self) -> BackOutcome { Cleared, Close }`.
  - `SearchScreen { base, caps, initial: String, voice: RwSignal<VoiceStatus>, on_close }`. `VoiceStatus` ∈ `Idle | Listening | Transcribing | Unavailable`.
  - Entry points in `lib.rs`:
    - a focusable `🔍` button top-right in the home header. It sits left of the update notice and never overlaps it;
    - on the home screen with no text input focused, a `keydown` whose `key` is one printable char opens Search with it.
  - Field focus rules: while the `<input>` has focus, the global keydown handler does **not** translate keys except ArrowDown (→ first result), ArrowUp (no-op) and Escape/BrowserBack (→ `back()`). Backspace edits text. Remote OK (Enter) in the field → first result.
  - Strings (sv / en):
    - `search-placeholder` = "Sök film, serie, spel…" / "Search films, series, games…"
    - `search-home` = "Hemma" / "At home"
    - `search-wishable` = "Kan önskas" / "Can be wished for"
    - `search-none` = "Inget hittades för “{ $q }”" / "Nothing found for “{ $q }”"
    - `search-wishes-unavailable` = "Önskningar går inte att nå just nu" / "Wishes can't be reached right now"
    - `search-listening` = "Lyssnar…" / "Listening…"
    - `search-voice-unavailable` = "Röst otillgänglig just nu" / "Voice unavailable right now"

- [ ] **Step 1: Write the failing tests** in `web/tests/search_test.rs`
  - `debounce_fires_after_pause` (type at 0, 100, 200 ms → nothing at 500; query at 550);
  - `voice_text_fires_immediately`;
  - `stale_wishes_dropped` (accept for "spi" after "spider" was issued → false);
  - `back_clears_then_closes`;
  - `backspace_in_field_edits_not_back` (mount, focus input, dispatch Backspace → value shortened, screen still open);
  - `printable_key_opens_search_with_char` (mount home, dispatch "f" → search open, field "f");
  - `wishes_unavailable_shows_note_and_keeps_home_group` (fake fetch).
- [ ] **Step 2: Run** the web tests and expect FAIL.
- [ ] **Step 3: Implement.** Results re-render only when the item id list changes (compare ids), so focus doesn't jump.
- [ ] **Step 4: Run** the web tests and expect PASS. Check by eye in Firefox via `trunk serve` against a local backend.
- [ ] **Step 5: Commit** `feat(web): search screen with debounced local and wish results`.

### Task 12: Web: wish details and Önska

**Files:**
- Create: `web/src/components/wish_details.rs`, `web/tests/wish_details_test.rs`
- Modify: `web/src/api.rs` (`post_wish(base, media_type, tmdb_id) -> Result<i64, String>`), `web/src/components/search.rs`, `web/src/components/cards.rs` (wish badge), `locales/{en,sv}/search.ftl`

**Interfaces:**
- Consumes: `POST /wishes` (Task 5); `Item.metadata.wish_state`.
- Produces: `WishDetails { base, item: Item, on_wished: Callback<()> }`: backdrop, title, year, overview, and a single button.
  - `wishable` → **Önska**. While in flight it is disabled. On success it shows the badge `requested`.
  - Any other state shows the badge only: `requested`="Önskad", `approved`="Godkänd", `downloading`="Laddas ner", `declined`="Nej".
  - On error: a one-line note, and the button is enabled again.
  - Strings: `wish-button`="Önska"/"Wish for it", `wish-requested`="Önskad"/"Wished for", `wish-approved`="Godkänd"/"Approved", `wish-downloading`="Laddas ner"/"Downloading", `wish-declined`="Nej"/"No", `wish-failed`="Det gick inte att önska just nu"/"Couldn't send the wish right now", `wish-hint`="En vuxen godkänner i mobilen"/"A grown-up approves on their phone".
  - The search card for a wish shows the same badge (reuse the Upcoming badge styling in `cards.rs`).

- [ ] **Step 1: Write the failing tests**
  - `wishable_shows_button`;
  - `declined_shows_nej_without_button`;
  - `double_select_sends_one_wish` (two Selects while the fake fetch is pending → one call);
  - `failure_reenables_button`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** and expect PASS.
- [ ] **Step 5: Commit** `feat(web): wish for a title from search`.

### Task 13: Web: voice in search and over a film

**Files:**
- Modify: `web/src/lib.rs` (handle `Direction::Voice`/`VoiceEnd`), `web/src/api.rs` (`voice_start(base)`, `voice_stop(base) -> Result<String, String>`), `web/src/components/search.rs`, `web/src/components/player_view.rs` (pause/resume hook if not already exposed)
- Test: `web/tests/search_test.rs`, `web/tests/player_view_test.rs`

**Interfaces:**
- Consumes: Task 9 events; Task 7 routes; `SearchState::set_voice_text`.
- Produces:
  - `Direction::Voice`:
    - From home/rows/details/browse: opens Search (if not open) in `Listening`, then `voice_start`.
    - During a film: pause first, then open Search over the player; closing Search resumes play.
  - `Direction::VoiceEnd`: `Transcribing` → `voice_stop` (8 s timeout) → `set_voice_text`.
  - If no `VoiceEnd` ever comes, Search calls `voice_stop` on its own after `max_s` (6 s), since the backend ends on silence or cap.
  - Failure or timeout → `Unavailable` with the note. The field stays editable.

- [ ] **Step 1: Write the failing tests**
  - `voice_opens_search_listening`;
  - `voice_text_fills_and_searches`;
  - `voice_timeout_shows_unavailable_and_field_works`;
  - `voice_over_film_pauses_and_close_resumes` (player_view test with a fake video element).
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the web tests and expect PASS.
- [ ] **Step 5: Commit** `feat(web): voice search from the remote`.

### Task 15: Backend: approvals leave the backend; voice ends itself

> Added 2026-12-07 after two owner decisions: approval must work while the HTPC sleeps (now done entirely in Home Assistant + Seerr, spec §6.4), and voice is press-to-start with the input ending when the utterance ends (spec §6.3).

**Files:**
- Delete: `backend/home_player/wish_notify.py`, its tests.
- Modify: `backend/home_player/main.py` (no notifier construction, no spawn after `POST /wishes`; new voice routes), `backend/home_player/home_assistant.py` (drop `HomeAssistantConfig.wish_notify` and its validator; drop `notify`/`events` and the websocket client **only if** nothing else uses them), `backend/home_player/providers/jellyseerr.py` (drop `approve`/`decline`/`request_url` only if nothing else uses them), `backend/home_player/voice.py`, `backend/home_player/config.py` (`VoiceConfig`), `nix/modules/nixos.nix` only if it mentions `wish_notify`.
- Test: `backend/tests/test_voice.py`, `backend/tests/test_wishes*.py` (whichever holds the `POST /wishes` tests).

**Interfaces:**
- `POST /wishes` behaves as before minus the notification: no HA call of any kind.
- A config file that still has `home_assistant.wish_notify` must still load (ignore the key; do not fail startup).
- `VoiceConfig`: `max_s` default **8**, `silence_s` **1**, new `no_speech_s: float = 4` (ends the recording when nothing reached `SPEECH_RMS` within that time).
- `Recorder.finish() -> None`: ends the current recording now, as if silence had been detected: `done` is set, the captured audio is **kept**, `recording` stays true so the next `stop()` returns it. No-op if not recording.
- Routes:
  - `POST /voice/wait` → 204 once `done` is set (or immediately if not recording), at most `max_s + 1` s;
  - `POST /voice/finish` → 204, calls `Recorder.finish()`;
  - `POST /voice/start` and `POST /voice/stop` (with `wait`, `to`) unchanged.

- [ ] **Step 1: Write the failing tests**
  - `test_wish_sends_no_notification` (a `POST /wishes` with HA configured makes no HA call);
  - `test_config_with_wish_notify_still_loads`;
  - `test_no_speech_ends_recording` (fake stream of zeros only → `done` set after `no_speech_s`, before `max_s`);
  - `test_finish_keeps_audio` (speech chunks, `finish()`, then `stop()` returns a WAV containing them);
  - `test_finish_without_recording_is_noop`;
  - `test_wait_route_returns_when_done` and `test_finish_route`.
- [ ] **Step 2: Run** `uv run --extra dev pytest` and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the full backend suite and expect PASS.
- [ ] **Step 5: Commit** `refactor(backend): wish approval lives in Home Assistant` and `feat(backend): voice ends on its own`.

### Task 16: Web: press-to-start voice

> Added 2026-12-07 (owner: press to start; the input ends when the utterance ends).

**Files:**
- Modify: `web/src/nav.rs`, `web/src/input.rs` (remove `Direction::VoiceEnd` / `"voice-end"`), `web/src/lib.rs`, `web/src/components/system_overlay.rs`, `web/src/api.rs` (`voice_wait(base) -> Result<(), String>`, `voice_finish(base) -> Result<(), String>`), `web/src/components/search.rs`
- Test: `web/tests/search_test.rs`

**Interfaces:**
- Consumes: Task 15 routes.
- Behaviour:
  - `Direction::Voice` when not listening: as today (open or raise search, pause a film), `Listening` → `voice_start` → `voice_wait` → `Transcribing` → `voice_stop` → `set_voice_text`.
  - `Direction::Voice` while `Listening`: `voice_finish` (the waiting chain then continues to transcription). While `Transcribing`: ignored.
  - Back/cancel while listening: stop the mic as today, discard the result.
  - Give up and show "Röst otillgänglig just nu" if `voice_wait` has not returned within `max_s + 2` (10 s) or `voice_stop` within 8 s. The field stays editable.
  - Remove the old 6 s fallback and everything that only served `VoiceEnd`.

- [ ] **Step 1: Write the failing tests**
  - `second_voice_press_finishes_listening`;
  - `voice_wait_then_transcribes` (Listening → Transcribing → text);
  - `voice_wait_timeout_shows_unavailable`;
  - existing voice tests updated for the new chain.
- [ ] **Step 2: Run** the web tests and expect FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the web tests and expect PASS.
- [ ] **Step 5: Commit** `feat(web): press once to speak; listening ends on its own`.

### Task 17: Speech on the box: a resident whisper.cpp service

> Added 2026-12-09. The owner wants immediate answers without waiting for the AI VM to reload models. Measured on the HTPC (i5-9500T, 6 threads): `whisper-server` from nixpkgs `whisper-cpp` 1.9.5 with KBLab `kb-whisper-small` `ggml-model-q5_0.bin`, `-l sv -ac 512`, answers a 3.5 s clip in **0.41 s** once loaded, RSS 320 MB; it heard "Pindelmannen" for "Spindelmannen". The AI VM gateway (Task 8, lalapp) is no longer used.

**Files:**
- Modify: `nix/modules/nixos.nix` (the `voice` block), `backend/home_player/voice.py` (`transcribe`), `backend/home_player/config.py` (`VoiceConfig`), `backend/tests/test_voice.py`, the nixos-module flake check if it needs the new option.

**Interfaces:**
- NixOS: with `services.home-player.voice.enable`, a systemd service `home-player-whisper` runs `${pkgs.whisper-cpp}/bin/whisper-server -m <model> -l sv -t <threads> -ac 512 --host 127.0.0.1 --port <port>`. Model: `pkgs.fetchurl { url = "https://huggingface.co/KBLab/kb-whisper-small/resolve/main/ggml-model-q5_0.bin"; hash = "sha256-Z2iDalGryQLkIMYTFT5tQYyQ6id06RMnTQKrIxcCJbc="; }`. Options: `voice.whisper.port` (default 8091), `voice.whisper.threads` (default 6). Hardening as for the backend service (DynamicUser, no network beyond loopback is fine), `Restart=on-failure`, `Nice=5`. The old `gatewayUrl` option goes; the backend setting `voice.whisper_url` defaults to `http://127.0.0.1:<port>`.
- `VoiceConfig`: `gateway_url` and `language` are replaced by `whisper_url: str = "http://127.0.0.1:8091"`. A config that still has `gateway_url`/`language` must still load (ignored).
- `transcribe(client, cfg, wav) -> str`: multipart POST to `{whisper_url}/inference` with field `file` (`voice.wav`, `audio/wav`) and `response_format=json`, timeout `timeout_s`; returns `text.strip()`; HTTP error, timeout or missing `text` → `VoiceUnavailable`.

- [ ] **Step 1: Write the failing tests**: `test_transcribe_posts_to_whisper_inference` (path, field name, response_format), `test_transcribe_strips_text`, `test_whisper_error_is_voice_unavailable`, `test_config_with_gateway_url_still_loads`.
- [ ] **Step 2: Run** and expect FAIL.
- [ ] **Step 3: Implement**, including the NixOS service.
- [ ] **Step 4: Run** the backend suite and `nix flake check` (or the nixos-module check alone) with voice **enabled** in the check, and expect PASS.
- [ ] **Step 5: Commit** `feat: transcribe voice on the box with whisper.cpp`.

### Task 14: Wire-up, config and the TV check

**Files:**
- Modify: `~/.config/home-player/config.yaml` on the HTPC (via the terranse/NixOS config path the backend uses): `providers.jellyseerr.{wish_user_id,max_certification,decline_cooldown_days}` (`wish_user_id: 3`, the Seerr "TV" user). Voice needs only `services.home-player.voice.enable = true` in the NixOS module, which runs whisper and points `voice.whisper_url` at it. Put the TV user's key in 1Password if Task 1 needed it.
- Modify: `README.md` / backend config docs, for the new keys.

- [ ] **Step 1:** Full suites: backend `uv run pytest`, web tests, and shell `cargo test`. All PASS.
- [ ] **Step 2:** Deploy per the HTPC pipeline (publish `--no-push`, ship when no stream is live; see the deploy-pipeline memory).
- [ ] **Step 3: TV check, on the real remote.** Record the results in the probe section:
  - type "frost" on the backside keyboard, and get Hemma at once, then Kan önskas;
  - press the voice key once and say "Spindelmannen", and the text plus results come in under 3 s;
  - wish for a title, and it shows Önskad in Upcoming and both phones get a push with Godkänn/Neka;
  - with the HTPC asleep, tap Godkänn: both pushes change to "Önskan godkänd", and after waking the title shows the download ring;
  - decline another, and it shows "Nej" in search;
  - voice over a film pauses it, and Back resumes;
  - voice in SVT Play types into its search;
  - voice during a game does nothing.
- [ ] **Step 4: Commit** the docs and probe results, then merge per `superpowers:finishing-a-development-branch`.

---

## Probe results

- **Voice key (2026-12-09):** `KEY_VOICECOMMAND` = 582, MSC_SCAN 0xc00cf, on the ZhenYe `if02-event-kbd` node. One press sends one press and one release; no autorepeat seen.
- **Microphone:** ALSA card `Remote` (`plughw:CARD=Remote`, 16 kHz mono S16_LE) streams continuously, no key needed. Room noise RMS ≈ 150–330, speech ≈ 900–2300, so `SPEECH_RMS = 500` fits.
- **Speech:** see Task 17 (whisper.cpp on the box, 0.41 s resident). The first consonant tends to be clipped ("Pindelmannen").
- **Seerr (2026-12-07):** 3.5.1. Users: TV id 3 (Request only) → `wish_user_id: 3`; Barn id 2. Webhook → HA fixed; approvals run in HA (spec §6.4).
_Remaining Task 1 items (search response shape, certifications, declined filter) were built against documented shapes; the whole-branch review and TV check cover them._
