# Search, Wishes and Voice — Design

**Status:** design for review
**Date:** 2026-12-07

A search button in the top-right corner of the home screen. One query finds
what is already on the box *and* what the household could get through Seerr.
Anything not owned can be wished for from the TV. The voice button on the
remote fills the search by speech.

## 1. Intent

Anyone on the couch should be able to find a film or series, especially the
kids. Daniele's wife should be able to find both what the household owns and
films it doesn't have yet, and get the missing ones. For now, search is how
new films are found and downloaded. A dedicated "get something new" entry
point comes later; until then that power lives inside search.

Success looks like this: someone says "Frost" into the remote. The owned film
is the first result, ready to play. If it isn't owned, it is one press away
from becoming a wish an adult approves from their phone.

## 2. Goals

- A search entry point in the top-right corner of the home screen.
- Results from every local source: the whole Jellyfin library (not only what
  the rows show), games and apps.
- Results from Seerr for films and series not in the library, with a way to
  wish for them.
- Results update while typing, but only after a pause (see §6.2).
- The remote's voice button opens search and fills it with what was said,
  transcribed on the AI VM.

## 3. Non-goals

- **No on-screen keyboard.** The remote has a physical keyboard on its back.
- **No profiles or PIN yet.** Later, a Home Player profile switcher replaces
  the "Barnen" account on the HTPC. Children will enter wishes as themselves,
  and approving on the TV will take a PIN. This design must not block that
  (see §9), but builds none of it.
- **No approving or declining on the TV.** Approval happens on a phone, in
  Seerr.
- No dedicated discover/request screen. That is the later UI element.
- No people search (actors, directors), even though Seerr returns people.

## 4. Anti-goals

These would count as failure even if everything technically works:

- **A kid's wish downloads without an adult.** Wishes from the TV must land in
  Seerr as *pending*, never auto-approved.
- **The same title listed twice**, once owned and once wishable. A wish for
  something already in the library wastes disk and confuses the kids.
- **Matching on title.** Identity is the TMDB id (movies) and the TVDB id,
  falling back to TMDB (series). This is the rule `upcoming.py` already
  follows.
- **Results that flicker or jump under focus while typing.**
- **Voice that blocks the UI or leaves it stuck "listening"** when the AI VM
  is busy, off, or lending its GPU to the gaming VM.

## 5. Verified current state (2026-12-07)

- **Seerr is integrated read-only.** `providers/jellyseerr.py` uses its own
  `X-Api-Key` and turns requests into `upcoming-*` items with
  `request_state` ∈ requested / approved / downloading / available. The
  download-watch work (c939f40, 52ccb44) adds live progress and the install
  ring to those cards. A wish made from search therefore already has a place
  to appear.
- **The API key is an admin key.** Anything requested with it alone is
  auto-approved.
- **There is no text input anywhere in the web UI.** Navigation is directional
  only (`nav.rs`, `dom_nav.rs`). The shell maps evdev keys in
  `shell/core/src/input/mapping.rs`. It knows Home, Power, Menu and volume,
  but not the voice key.
- **The remote has a microphone.** On the HTPC the ZhenYe dongle shows up as
  ALSA card 0, `USB-Audio - BLE Remote`, alongside its keyboard and mouse
  event nodes. The voice key's code is **not yet known**.
- **The AI VM already runs a speech service**: the lalapp `speech-gateway`
  (terranse `llm` role, port 8090), built for FreeLingo. `POST /asr` takes an
  uploaded audio file, and Parakeet (CPU) transcribes English at once. Swedish
  goes to KBLab Whisper medium on CUDA, which works **only while a speech
  "session" is open**. Opening a session swaps NInfer into a smaller-context
  mode to free VRAM. `/asr` currently refuses any target language except
  `en`/`es`.
- **The backend runs on the HTPC itself** (localhost:9600), so it can read the
  remote's microphone directly.
- **The update notice already sits in a corner** of the home screen
  (`components/update_notice.rs`). The search button must not collide with
  it.

## 6. Design

### 6.1 Backend: two search endpoints

The local and Seerr parts are fetched separately, so the slow one never holds
up the fast one.

**`GET /search/local?q=`** fans out in parallel and merges:

- **Jellyfin:** server-side search (`/Items?searchTerm=…&IncludeItemTypes=Movie,Series&Recursive=true`,
  with `ProviderIds` in Fields), mapped through the provider's existing item
  mapping so cards, art proxying and play actions behave exactly as in the
  rows. Episodes are left out; a series hit stands in for them.
- **Games:** the gamesync catalogue the backend already holds (`/catalogue`
  source), substring-matched on the title with case and diacritics folded.
- **Apps:** the desktop/Waydroid app items, matched the same way.

The response is grouped by kind (films and series first, then games, then
apps) and ranked within each group: exact match, then prefix, then word
prefix, then substring.

**`GET /search/wishes?q=`** calls Seerr `/api/v1/search?query=…` and keeps
only `movie` and `tv` results. Each result is classified by its
`mediaInfo.status`:

| Seerr state | Shown as |
|---|---|
| available / partially available, **and** the id is in the Jellyfin library | dropped (the local result already shows it) |
| available, but not found locally | dropped and logged; trust the library |
| pending / approved / processing | wish card with its existing badge (Önskad / Godkänd / Laddas ner); no Önska button |
| declined less than `decline_cooldown_days` (default 30) ago | wish card with a **Nej** badge; no Önska button |
| unknown / none, or declined longer ago than that | wish card with an **Önska** button |

**Declines.** Seerr's media status can fall back to unknown after a decline,
so the search result alone can't tell that a title was turned down. The
backend also reads the declined requests (`/api/v1/request?filter=declined`,
cached for the length of a poll) and matches them on id. The decline date is
the request's `updatedAt`. After the cooldown a parent's earlier "no" expires
and the title can be wished for again; a parent can change their mind sooner
by approving it in Seerr.

**What children may see.** Results marked `adult: true` are always dropped.
Everything else is checked against an age limit, `max_certification`
(default `15`, Swedish ratings, falling back to the US one). It is a config
setting, so profiles can lift it for adults later. Seerr's search results
carry no rating, so each remaining result costs one detail lookup
(`/api/v1/movie/{id}` / `/api/v1/tv/{id}`). These run in parallel and are
cached by id for a day. A result whose rating can't be found is **hidden**;
for children, failing closed is the safe default.

**Ranking.** TMDB's own order puts obscure exact-title matches above the film
everyone means. Within "Kan önskas", the backend re-ranks: first by how well
the title matches (same tiers as local), then by a score that weights TMDB
`popularity` and `vote_count`, plus a boost for recent releases. The aim is
that "spider" puts the latest popular Spider-Man first. Weights are tuned
against real queries.

Dedup uses ids only. The Jellyfin `ProviderIds` (Tmdb, Tvdb) are compared with
Seerr's `id` (TMDB) and `mediaInfo.tvdbId`. A result with no usable id is
shown as itself and never merged.

**`POST /wishes`** with `{media_type, tmdb_id}` makes the Seerr request **on
behalf of a dedicated non-admin Seerr user** (working name "TV"), which lacks
auto-approve. Seerr's `X-API-User` header does this. The builder must verify
the header works on the live 3.4.x instance; the fallback is that user's own
API key. Series wishes ask for all seasons. On success the backend triggers a
refresh of the `jellyseerr` provider, so the Upcoming row shows the new wish
without waiting for its 300 s poll.

Both search endpoints return `[]` for an empty or one-character query. Every
upstream failure is fail-soft: a dead Seerr empties "Kan önskas" with a quiet
note, and never breaks "Hemma".

### 6.2 Web: the search screen

**Entry points:**

- a search button in the top-right corner of the home screen, reachable by
  focus like any other control;
- **typing any printable key** on the home screen opens search with that
  character already in the field, so the backside keyboard just works;
- the remote's voice button (§6.3).

**Layout** (sketch):

```
┌──────────────────────────────────────────────────────────────┐
│  🔍  frost▌                                      🎤   ✕      │
├──────────────────────────────────────────────────────────────┤
│  Hemma                                                       │
│  [Frost]  [Frost 2]  [Frost: Olafs äventyr]                  │
│                                                              │
│  Kan önskas                                                  │
│  [Frost (2013)·Önskad]  [Frostbite]  [Frozen Planet]         │
└──────────────────────────────────────────────────────────────┘
```

- "Hemma" uses the normal poster cards, and selecting one opens the existing
  details/overlay with Play.
- "Kan önskas" cards open a light details view: art, year and overview from
  Seerr, and an **Önska** button. After a wish the button turns into the
  Önskad badge, and the title shows up in the Upcoming row.
- A group with no hits is hidden. If both groups are empty, one line says so.

**Typing behaviour:**

- A search fires about **350 ms after the last keystroke** (tune on the TV).
- Each new query cancels any search still in flight (AbortController) and
  ignores late answers by query id, so stale results never land.
- Local results replace "Hemma" as soon as they arrive, and "Kan önskas"
  fills in when Seerr answers.
- **Focus stays in the text field while typing.** Down moves into the
  results. Results only re-render when they actually change, so nothing jumps
  under the user.
- Back clears the field. Back on an empty field closes search.

### 6.3 Voice

**Where it works:**

- **Home screen, rows, details, browse:** opens search and listens.
- **During a film:** pauses the film and opens search on top. Back closes
  search and the film continues where it was.
- **Android apps (Waydroid):** the transcript is typed into the app's focused
  text field (via `waydroid shell input text`, or the equivalent the
  Waydroid socket service exposes). Home Player's search does not open.
  Android apps have their own search fields, and this lets voice serve them.
  A small "Lyssnar…" toast is shown over the app while recording.
- **Games (Moonlight stream or a local launch):** the key is ignored.

**Flow (home screen):** the shell sees the voice key → the web opens search in "Lyssnar…"
state → the backend records from the remote's ALSA capture device → when the
person stops talking, the backend sends the clip to the speech gateway → the
transcript fills the field and the search runs **at once** (no pause; the
speaker has finished).

- **Press to start, not hold-to-talk** (owner decision, 2026-12-07). One press
  starts listening; the input ends by itself when the utterance is finished:
  about 1 s of silence after speech. If nobody speaks, it ends after about 4 s;
  a hard cap of 8 s ends any recording. A second press of the voice key while
  listening ends it at once and uses what was heard. Back cancels. A key
  release means nothing.
- The backend owns recording: `POST /voice/start`, `POST /voice/wait`
  (returns when the recording has ended itself), `POST /voice/finish` (end it
  now), and `POST /voice/stop`, which returns `{text}`. Recording uses `arecord` (or an equivalent)
  on the device named "BLE Remote", found by name, never by card number.
- The shell maps the new key code to `RemoteKey::Voice` and forwards it to
  the web like the other remote keys.
- **Failure:** if no transcript comes back within about 8 s, or the gateway
  answers 503, search stays open with the field empty and a short "Röst
  otillgänglig just nu" ("voice unavailable right now") note. Typing still
  works. The UI never waits on voice.

**Language:** the household is Swedish-speaking, and titles are often English
("Spider-Man", "Paw Patrol"). The transcript has to cope with both.

**AI VM side (lalapp change):** `/asr` needs a mode that accepts Swedish (a
`language=sv` target or a dedicated search path) and handles mixed
Swedish/English titles. **Open, to be measured before building:** how long
the first request takes when no speech session is open, because Swedish
Whisper needs the NInfer swap. If that is more than about 2 s, the preferred
fix is a small always-resident model for search: KB-whisper small on CPU, or
a small CUDA model that fits beside NInfer. The heavy swap stays for
FreeLingo sessions only. That choice is left to the builder, with the
measurements.

### 6.4 Telling the adults: Home Assistant notifications

The household does not use the Seerr app. Approval goes through Home
Assistant, which is also where other phone notifications are wanted.

**Approval never depends on the TV box** (owner decision, 2026-12-07: "an
async workflow, should not depend on direct comms"). The HTPC sleeps when
idle, so the whole loop runs between Seerr and Home Assistant, which are
always on. The backend's only part is making the request as the TV user.

- Seerr's webhook agent posts every new request (`MEDIA_PENDING`), approval,
  completion and failure to an HA webhook. The payload carries
  `notification_type`, `subject`, `message`, `image`, `media_type`,
  `requested_by`, `request_id` and `tmdb_id`.
- HA automation `seerr_media_available` sends the adults' phones an
  actionable push for `MEDIA_PENDING` ("Ny förfrågan: <title>", poster,
  tag `seerr-wish-<id>` so wishes don't replace each other) with
  **Godkänn** → `HP_WISH_APPROVE_<id>` and **Neka** → `HP_WISH_DECLINE_<id>`.
  Tapping the push opens Seerr's request list.
- HA automation `seerr_wish_answer` acts on those taps: it calls
  `rest_command.seerr_request_action` (Seerr
  `POST /api/v1/request/{id}/approve|decline` with the admin key, kept in
  HA's `secrets.yaml`), then replaces the push on both phones with
  "Önskan godkänd" / "Önskan nekad", or "Kunde inte svara på önskan" if the
  call failed.
- The TV learns the outcome the normal way: the jellyseerr provider's polling
  and the download watch. Nothing on the LAN has to reach the TV box.
- This lives in HA's own config on the `home` host (`/appdata/homeassistant`),
  not in this repo. It was set up on 2026-12-07.

### 6.5 Config

New keys in `~/.config/home-player/config.yaml`:

- under `jellyseerr`: `wish_user_id` (the Seerr user that wishes are made
  as), `max_certification` (default `15`), `decline_cooldown_days`
  (default `30`);
- a new `voice` section: `gateway_url` (`http://<ai-vm>:8090`), `device_name`
  (`BLE Remote`), `timeout_s`, `max_s` (8), `silence_s` (1), `no_speech_s` (4).

If `voice` is absent, the voice key just opens search. If `jellyseerr` is
absent, "Kan önskas" never shows.

## 7. Approaches considered

- **A. The backend federates the search (chosen).** One place knows every
  source and can dedup on ids. Jellyfin's server-side search covers the whole
  library. The web stays a thin client, as everywhere else in Home Player.
- **B. The web filters the rows it has loaded, and only Seerr goes through
  the backend.** Rejected. It misses library titles that are in no row, so
  kids would wish for films the household already owns. That directly breaks
  the anti-goal in §4.
- **Voice recorded in WebKit (`getUserMedia`).** Rejected. WebKitGTK's
  capture permissions and GStreamer path are fragile on the TV, and the
  backend is already on the same machine as the microphone.

## 8. Decisions made by Daniele

- Wishes from the TV need approval from an adult on a phone (option 2). There
  is no PIN or profile yet.
- Typing uses the remote's physical keyboard, with no on-screen keyboard.
- The adults are told through Home Assistant phone notifications, not the
  Seerr app.
- Speech recognition runs on the always-on AI VM.
- Results update while typing, after a deliberate pause.
- The voice key works on the home screen and over a paused film. In Android
  apps it types into the app's own text field. In games it does nothing.
- Wishable results hide adult titles and anything above an age limit, and
  are ranked with newer, popular titles first.
- A declined wish shows "Nej" and can't be wished for again from the TV for
  30 days. After that the "no" expires.

## 9. Future-proofing for profiles

When the profile switcher arrives, `POST /wishes` gains a profile → Seerr
user mapping in place of the single `wish_user_id`, and an adult profile
(PIN) may also approve on the TV. Keep the wish call going through one
backend function that takes a Seerr user id, so that change touches one
place.

## 10. Left to the builder

- The voice key's code (check with `evtest` on the HTPC).
- Where exactly the search button sits relative to the update notice.
- Debounce length and ranking tie-breaks, tuned on the TV.
- The resident-model choice on the AI VM (§6.3), driven by measurement.
