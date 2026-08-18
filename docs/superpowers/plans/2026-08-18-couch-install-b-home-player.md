# Couch Install — Plan B: home-player catalogue and browse screen

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Browse the owned game catalogue on the TV and start an install from the couch, with progress visible on the browse grid and the homescreen.

**Architecture:** The Games row stays installed-only; the catalogue is served by a new paginated `/catalogue` endpoint fed from the provider's poll cache. Install is an operation on an item (driven off `metadata.state`), not a new `ActionType`. Progress relays over the existing WebSocket as `install_job` messages, mirroring `launch_session`.

**Tech Stack:** Python 3.12 + FastAPI + pytest (backend, `uv`); Rust + Leptos + wasm-bindgen-test (web).

**Spec:** `docs/superpowers/specs/2026-08-18-couch-install-design.md`
**Depends on:** Plan A (game-sync), branch `feat/couch-install` in `~/Repos/game-sync-service`.

## Global Constraints

- Web + backend only. The QML containment is retired — **do not touch `containment/`**.
- Backend tests: from `backend/`, `uv run pytest` (asyncio_mode=auto).
- Web tests: from `web/`,
  `GECKODRIVER=/nix/store/xrvyl0lfnxa7lc1d5anz6i8bkp8klfq5-geckodriver-0.37.1/bin/geckodriver cargo test --target wasm32-unknown-unknown`.
  There is no driver on PATH; without the env var the runner fails to spawn.
- **No new `ActionType` and no new `Capability`.** Install is executed by the
  backend, so it needs no client capability; the UI drives it off
  `metadata.state == "not_installed"`.
- game-sync's state vocabulary is `installed | installing | not_installed |
  queued | update_available` (Plan A kept `not_installed` rather than
  renaming to the spec's "available").
- Browsers lack `Capability.MOONLIGHT`; games resolving to DETAILS-only in a
  browser is correct, not a bug.
- Commit messages end with:
  `Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>`

---

### Task 1: Provider keeps the Games row installed-only and exposes a catalogue

**Files:**
- Modify: `backend/home_player/providers/gamesync.py`
- Test: `backend/tests/providers/test_gamesync.py`

**Interfaces:**
- Produces: `GameSyncProvider.catalogue() -> list[Item]` — every game the
  service knows about, installed or not, most recently installed first then
  alphabetical. `poll()` continues to return one `Row(id="games")` but its
  items are now **installed games only**.
- `Item.metadata` gains `install` (the game-sync job dict, or absent) and
  keeps `state`.

Rationale: the homescreen must stay fast with a catalogue of hundreds. Items
for the catalogue are built by the same mapper so art, enrichment and actions
behave identically in both places.

- [ ] **Step 1: Write the failing test** — assert `poll()` yields only
  installed games in the row, `catalogue()` yields all of them, and that a
  game with an active job carries `metadata["install"]["percent"]`.
- [ ] **Step 2: Run** `uv run pytest tests/providers/test_gamesync.py -v` — FAIL.
- [ ] **Step 3:** Extract `_item_for(game, vm_host)`; have `poll()` filter to
  `state == "installed"`, store all mapped items on `self._catalogue`, and
  return the row. `catalogue()` returns `list(self._catalogue)`.
- [ ] **Step 4: Run tests** — PASS.
- [ ] **Step 5: Commit** `feat(gamesync): installed-only row plus a full catalogue`

---

### Task 2: `GET /catalogue`

**Files:**
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_catalogue.py`

**Interfaces:**
- `GET /catalogue?source=&q=&limit=&offset=` →
  `{"total": int, "items": [Item…]}`, items serialized with the same
  `_ITEM_EXCLUDE` treatment `GET /rows` uses.
- `limit` defaults to 60, clamped to 200. `offset` defaults to 0.
- `source` filters on `metadata.source`; `q` is a case-insensitive substring
  match on title (present for desktop clients; the TV uses the A–Z rail).
- Sorted by title so paging is stable.

- [ ] **Step 1: Write the failing test** — pagination totals, `source`
  filter, `q` filter, clamped limit, stable order across pages, and 200 with
  an empty list when no gamesync provider is registered.
- [ ] **Step 2: Run** — FAIL (404).
- [ ] **Step 3:** Implement, reading from the registry's gamesync provider.
- [ ] **Step 4: Run tests** — PASS.
- [ ] **Step 5: Commit** `feat: paginated catalogue endpoint`

---

### Task 3: Install endpoints proxying to game-sync

**Files:**
- Modify: `backend/home_player/main.py`, `backend/home_player/providers/gamesync.py`
- Test: `backend/tests/test_install_api.py`

**Interfaces:**
- `GameSyncProvider.start_install(game_id) -> dict`,
  `.cancel_install(job_id) -> None`, `.list_jobs() -> list[dict]` —
  thin HTTP calls that strip the `gamesync:` id prefix.
- `POST /games/{item_id}/install` → `202 {"job_id"}`; `404` unknown;
  `409` conflict; `503` when gamesync is unconfigured or unreachable.
- `DELETE /games/{item_id}/install/{job_id}` → `204`.

Status codes from game-sync are forwarded rather than reinterpreted, so the
UI sees one vocabulary.

- [ ] **Step 1: Write the failing test** against a stubbed provider covering
  each status, plus the unreachable case mapping to 503.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4: Run tests** — PASS.
- [ ] **Step 5: Commit** `feat: install endpoints proxied to game-sync`

---

### Task 4: `install_job` over the WebSocket

**Files:**
- Create: `backend/home_player/installs.py`
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_install_relay.py`

**Interfaces:**
- `InstallRelay(provider, broadcast, interval=2.0)` with
  `async def run()` — polls `list_jobs()` while any job is running and
  broadcasts changed ones as
  `{"type": "install_job", "item_id": "gamesync:<id>", …serialize_job}`.
- Stops polling when nothing is in flight; a poll failure logs and backs off
  rather than ending the loop.

Mirrors `launch_session` deliberately so the web client keeps one
message-handling shape.

- [ ] **Step 1: Write the failing test** — broadcasts on change, no broadcast
  when unchanged, idles when no jobs, survives a provider error.
- [ ] **Step 2: Run** — FAIL.
- [ ] **Step 3:** Implement; start it in `create_app` alongside the poll tasks.
- [ ] **Step 4: Run tests** — PASS.
- [ ] **Step 5: Commit** `feat: relay install progress over the websocket`

---

### Task 5: Web model and API client

**Files:**
- Modify: `web/src/model.rs`, `web/src/api.rs`, `web/src/live.rs`
- Test: `web/tests/model_test.rs`, `web/tests/api_test.rs`

**Interfaces:**
- `InstallJob { job_id, game_id, state, percent, bytes_done, bytes_total, eta, reason }`
  and `Item.metadata` accessors `install_state() -> Option<&str>`,
  `install_job() -> Option<InstallJob>`, `is_installable() -> bool`
  (true when `state == "not_installed"`).
- `api::fetch_catalogue(base, caps, source, offset, limit) -> Result<Catalogue, String>`,
  `api::start_install(base, item_id)`, `api::cancel_install(base, item_id, job_id)`.
- `live::spawn_live_updates` gains an `on_install` callback carrying
  `InstallJob` messages.

- [ ] Steps 1–5 as above; commit `feat(web): catalogue and install client`

---

### Task 6: The browse screen

**Files:**
- Create: `web/src/components/browse.rs`
- Modify: `web/src/components/mod.rs`, `web/src/lib.rs`, `web/styles/app.scss`
- Test: `web/tests/browse_test.rs`

**Interfaces:**
- `#[component] BrowseScreen(base, on_close, ...)` rendering a grid of poster
  cards, `data-testid="browse-screen"`.
- Grid navigation reuses `nav::Grid` — build it as *N* equal rows so
  `move_focus` works unchanged.
- Next page fetches when focus enters the last two rows.

- [ ] Steps 1–5; commit `feat(web): browse the owned game catalogue`

---

### Task 7: Source chips and the A–Z rail

**Files:** `web/src/components/browse.rs`, `web/tests/browse_test.rs`

- Chips: All / Steam / Epic, filtering by `metadata.source`.
- Rail jumps focus to the first title starting with a letter; letters with no
  titles are rendered disabled rather than hidden, so the rail does not
  reflow as filters change.

- [ ] Steps 1–5; commit `feat(web): filter the catalogue by source and letter`

---

### Task 8: Install from the detail overlay

**Files:** `web/src/components/overlay.rs`, `web/tests/overlay_test.rs`

- An installable item renders an Install button; a running job renders
  progress plus Cancel; a failed job renders `reason`.
- Install is never a bare Select on a card — the overlay is the confirmation
  step, because Select must not commit tens of gigabytes.

- [ ] Steps 1–5; commit `feat(web): install a game from the detail overlay`

---

### Task 9: Progress on cards, and the Browse entry point

**Files:** `web/src/components/cards.rs`, `web/src/components/row.rs`,
`web/src/lib.rs`, `web/tests/cards_test.rs`

- A card with an active job shows a badge and a progress bar, reusing
  `.progress` / `.progress-fill`.
- Queued cards show queue position (installs are serialized, so a queued game
  otherwise looks broken).
- A trailing "Browse library" card on the Games row opens the browse screen.

- [ ] Steps 1–5; commit `feat(web): install progress on cards, browse entry point`

---

## Self-review notes

- **Spec coverage:** §9 catalogue → Tasks 1–2; §9 install endpoints → Task 3;
  §9 WS relay → Task 4; §10 browse screen → Tasks 6–7; §10 deliberate install
  → Task 8; §10 progress in two places → Task 9.
- **No new ActionType/Capability**, per spec §9 — asserted in Task 8's tests.
- Tasks 5–9 are deliberately lighter on inline code than Plan A: they are
  Leptos components whose exact shape depends on the existing `cards.rs` and
  `overlay.rs`, which the implementer will be reading anyway. Each still ends
  in a tested, committable deliverable.
