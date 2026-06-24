# Backend Client-Aware Action Model Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (- [ ]) syntax for tracking.

**Goal:** Extend the existing FastAPI backend so it negotiates per-client capabilities and resolves each item to the single best action that client can perform — dropping items the client cannot act on and hiding rows that empty out — while keeping the v1 wire shape (`item.action = {type, value}`) for clients. Also make the bind interface clean for a non-loopback / IPID interface and trust an IPID-provided caller identity at the boundary (no bespoke auth).

**Architecture:** The backend keeps its provider plugin system, `RowCache`, image proxy, and WebSocket fan-out unchanged. It adds a separate range-aware streaming media endpoint (`GET /stream/{provider_id}/{path}`) distinct from the buffered image `/proxy`. Internally each `Item` grows an ordered `actions: list[ActionCandidate]` (most-preferred first). Each provider populates `actions`. On every `GET /rows` and `GET /rows/{id}` the backend reads the client's capability set (from the `X-Client-Capabilities` header; missing => full legacy set, and in EVERY case the universally-supported `"details"` capability is injected) and resolves each item to the first candidate whose `requires` is supported, dropping unmatched items and reusing the existing `hide_empty` logic. Because `"details"` is always present and every item carries at least a `details` candidate, no item silently vanishes. The legacy `Action`/`item.action` field stays as the emitted, resolved shape. The WebSocket no longer broadcasts a row payload: it emits a lightweight `{type:"rows_updated"}` refetch signal, and clients re-fetch `GET /rows` with their own `X-Client-Capabilities` header.

**Tech Stack:** Python 3.13, FastAPI, Pydantic v2, httpx, uvicorn. Managed with `uv`. Tests with pytest (`asyncio_mode = "auto"`), `pytest-httpx`. All commands run **from the `backend/` directory**.

## Global Constraints

- **Python:** `requires-python = ">=3.13"`. Use `from __future__ import annotations` at the top of every module (matches existing files).
- **Package manager:** `uv` only (pip is unavailable). Run tests with `uv run pytest` from `backend/`.
- **pytest:** `asyncio_mode = "auto"` (no `@pytest.mark.asyncio` needed). `testpaths = ["tests"]`.
- **ruff:** `target-version = "py313"`, `line-length = 100`.
- **Capability vocabulary — EXACT strings (do not invent others):** `"play_video"`, `"exec"`, `"dbus"`, `"moonlight"`, `"details"`. `"details"` is **universally supported**: the backend injects it into EVERY parsed capability set (it opens the in-UI detail overlay; no native capability required).
- **Capability transport — EXACT:** HTTP header `X-Client-Capabilities` = comma-separated subset of the vocabulary, sent on `GET /rows` and `GET /rows/{id}`. Missing/empty header => treat as a full-capability legacy client (all of `play_video`, `exec`, `dbus`, `moonlight`, `details`). In all cases `"details"` is always present in the resolved set.
- **ActionCandidate shape — EXACT:** `{ "type": str, "value": str, "requires": str }` where `type` in `{"url","exec","dbus","moonlight","details"}`. `type == "url"` means "play this video URL" (a real HTTP(S) URL routed through `/stream/...`) and pairs with `requires == "play_video"`. `type == "details"` pairs with `requires == "details"` and its `value` is the item id (opens the detail overlay).
- **Streaming media endpoint — EXACT:** `GET /stream/{provider_id}/{path}` is a range-aware STREAMING passthrough (forwards the `Range` request header and the upstream `Content-Range`/`Accept-Ranges`/`Content-Type`, no size cap, streams chunks rather than buffering) with the provider's auth headers attached. This is separate from the buffered, 20 MB-capped image `/proxy`. All `play_video` action values are real `/stream/...` URLs.
- **Resolution rule — EXACT:** resolved action = first candidate whose `.requires` is in the client capability set. If no candidate matches, DROP the item. Rows that become empty are hidden (existing `hide_empty` behavior). Because every item carries a `details` candidate and `"details"` is always in the set, the realistic outcome is "resolves to at least `details`", not "dropped".
- **API OUTPUT to clients keeps the v1 shape:** each emitted item has a single resolved `"action": {type, value}`. Clients NEVER see the candidate list.
- **Conventional commits:** backend uses `fix:` / `feat:` topics.
- Co-author trailer on every commit:
  ```
  Co-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>
  ```

## Dependencies

- **No sibling plan must land before this one (per R8).** Plan B is the backend foundation with no sibling prerequisites; it depends only on the existing backend. The authoritative graph is: A = independent throwaway spike (blocks nothing); B = backend foundation (no deps); C depends on B; D depends on B and C; E depends on B, C, D.
- **Plans that consume Plan B's output:**
  - **Plan C (web UI / Leptos)** and **Plans D/E (Tauri shells)** consume the `X-Client-Capabilities` request header, the resolved single-`action` response shape, the `/stream/...` URLs, and the `{type:"rows_updated"}` WS signal produced here. They MUST send capability strings drawn from the exact vocabulary above.
  - The capability vocabulary (`play_video`, `exec`, `dbus`, `moonlight`, `details`) is shared with the Rust Bridge contract (`shell/src-tauri/src/bridge.rs`, surfaced as `window.__HOMEPLAYER_BRIDGE__.capabilities()` in D/E) — keep the strings identical. Note (spec R9): a host's `bridge.capabilities()` returns the full set that host supports — it always includes `play_video`, with `exec`/`dbus`/`moonlight` additionally on the TV (the mobile host returns just `["play_video"]`). The web UI always adds `play_video` + `details` and de-duplicates when forming the `X-Client-Capabilities` header, so the resolved client capability set is correct regardless.
  - **B canonically owns:** `backend/home_player/capabilities.py` (`parse_client_capabilities -> set[str]`, missing => full legacy set PLUS always `"details"`), `backend/home_player/resolve.py`, the action model (`ActionCandidate`), the `X-Client-Capabilities` header contract, the `/stream/...` endpoint, the `X-IPID-Identity` surfacing, and the `backend.host` bind documentation.
- This plan writes **no** auth/token/OIDC code: IPID owns identity. Here we only read and surface a verified identity at the boundary.

---

## Task 1 — `ActionCandidate` model + `requires` constants

**Files:**
- Modify: `backend/home_player/models.py`
- Test: `backend/tests/test_models.py`

**Interfaces:**
- Produces: `ActionType` gains `MOONLIGHT = "moonlight"` and `DETAILS = "details"`. New `Capability` `StrEnum` with `PLAY_VIDEO="play_video"`, `EXEC="exec"`, `DBUS="dbus"`, `MOONLIGHT="moonlight"`, `DETAILS="details"`, plus `Capability.all() -> set[str]`. New `ActionCandidate(BaseModel)` with `type: ActionType`, `value: str`, `requires: Capability`.

Steps:

- [ ] Add a failing test for the new model + capability enum. Append to `backend/tests/test_models.py`:
  ```python
  from home_player.models import ActionCandidate, Capability


  class TestCapability:
      def test_vocabulary_exact(self):
          assert Capability.PLAY_VIDEO == "play_video"
          assert Capability.EXEC == "exec"
          assert Capability.DBUS == "dbus"
          assert Capability.MOONLIGHT == "moonlight"
          assert Capability.DETAILS == "details"

      def test_all_returns_full_set(self):
          assert Capability.all() == {
              "play_video", "exec", "dbus", "moonlight", "details"
          }


  class TestActionCandidate:
      def test_url_candidate_requires_play_video(self):
          c = ActionCandidate(
              type=ActionType.URL,
              value="https://jf/stream.m3u8",
              requires=Capability.PLAY_VIDEO,
          )
          assert c.type == ActionType.URL
          assert c.requires == "play_video"

      def test_moonlight_candidate(self):
          c = ActionCandidate(
              type=ActionType.MOONLIGHT,
              value="moonlight stream gaming Elden Ring",
              requires=Capability.MOONLIGHT,
          )
          assert c.type == "moonlight"
          assert c.requires == "moonlight"

      def test_details_candidate(self):
          c = ActionCandidate(
              type=ActionType.DETAILS,
              value="jellyfin:movie:abc",
              requires=Capability.DETAILS,
          )
          assert c.type == "details"
          assert c.requires == "details"
  ```
- [ ] Run it and expect FAIL (import error): `uv run pytest tests/test_models.py -q`
  Expected: `ImportError` / `cannot import name 'ActionCandidate'`, collection error.
- [ ] Implement in `backend/home_player/models.py`. Replace the `ActionType` class and add the new types:
  ```python
  class ActionType(StrEnum):
      URL = "url"
      EXEC = "exec"
      DBUS = "dbus"
      MOONLIGHT = "moonlight"
      DETAILS = "details"


  class Capability(StrEnum):
      PLAY_VIDEO = "play_video"
      EXEC = "exec"
      DBUS = "dbus"
      MOONLIGHT = "moonlight"
      DETAILS = "details"

      @classmethod
      def all(cls) -> set[str]:
          return {c.value for c in cls}
  ```
  Then add, after the existing `Action` class:
  ```python
  class ActionCandidate(BaseModel):
      type: ActionType
      value: str
      requires: Capability
  ```
- [ ] Run it and expect PASS: `uv run pytest tests/test_models.py -q`
  Expected: all tests pass (e.g. `... passed`).
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: add ActionCandidate model and Capability vocabulary\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 2 — `Item.actions` field, ordered candidates

**Files:**
- Modify: `backend/home_player/models.py`
- Test: `backend/tests/test_models.py`

**Interfaces:**
- Produces: `Item` gains `actions: list[ActionCandidate] = Field(default_factory=list)`, ordered most-preferred first. The existing `action: Action` field stays (it is the emitted resolved action; providers will stop setting it directly after migration but tests still rely on it until then, so keep it required for now).

Steps:

- [ ] Add a failing test. Append to `backend/tests/test_models.py` inside (or after) `class TestItem`:
  ```python
  class TestItemActions:
      def test_actions_default_empty(self):
          item = Item(
              id="x:1",
              title="X",
              type=ItemType.MOVIE,
              action=Action(type=ActionType.URL, value="x://1"),
          )
          assert item.actions == []

      def test_actions_ordered_candidates(self):
          item = Item(
              id="g:1",
              title="Game",
              type=ItemType.GAME,
              action=Action(type=ActionType.URL, value="g://1"),
              actions=[
                  ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                  ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
              ],
          )
          assert len(item.actions) == 2
          assert item.actions[0].requires == "moonlight"
          assert item.actions[1].requires == "play_video"
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_models.py::TestItemActions -q`
  Expected: `TypeError`/`ValidationError` (unexpected keyword `actions`) — or `AttributeError` on `.actions`.
- [ ] Implement: in `backend/home_player/models.py`, add the field to `Item`, right after `metadata`:
  ```python
      metadata: dict = Field(default_factory=dict)
      actions: list[ActionCandidate] = Field(default_factory=list)
      action: Action
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_models.py::TestItemActions -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: add ordered actions candidate list to Item\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 3 — Capability header parsing

**Files:**
- Create: `backend/home_player/capabilities.py`
- Test: `backend/tests/test_capabilities.py`

**Interfaces:**
- Produces: `parse_client_capabilities(header_value: str | None) -> set[str]`. Missing/empty/whitespace-only => `Capability.all()` (full legacy set, which already includes `"details"`). Otherwise split on `,`, strip whitespace, lowercase, drop empties, keep only strings in the vocabulary (unknown tokens ignored). In EVERY case `"details"` is injected into the returned set — `"details"` is universally supported and never depends on the client announcing it.

Steps:

- [ ] Create failing test `backend/tests/test_capabilities.py`:
  ```python
  from home_player.capabilities import parse_client_capabilities
  from home_player.models import Capability


  class TestParseClientCapabilities:
      def test_missing_header_is_full_legacy_set(self):
          assert parse_client_capabilities(None) == Capability.all()

      def test_empty_header_is_full_legacy_set(self):
          assert parse_client_capabilities("") == Capability.all()
          assert parse_client_capabilities("   ") == Capability.all()

      def test_single_capability_always_includes_details(self):
          assert parse_client_capabilities("play_video") == {"play_video", "details"}

      def test_comma_separated_with_whitespace(self):
          assert parse_client_capabilities("play_video, exec ,dbus") == {
              "play_video", "exec", "dbus", "details"
          }

      def test_case_insensitive(self):
          assert parse_client_capabilities("PLAY_VIDEO,Exec") == {
              "play_video", "exec", "details"
          }

      def test_unknown_tokens_ignored(self):
          assert parse_client_capabilities("play_video,teleport,exec") == {
              "play_video", "exec", "details"
          }

      def test_only_unknown_tokens_still_has_details(self):
          assert parse_client_capabilities("teleport,blink") == {"details"}

      def test_details_always_injected_even_if_not_announced(self):
          # A client that announces only play_video still gets details.
          assert "details" in parse_client_capabilities("play_video")
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_capabilities.py -q`
  Expected: `ModuleNotFoundError: No module named 'home_player.capabilities'`.
- [ ] Implement `backend/home_player/capabilities.py`:
  ```python
  from __future__ import annotations

  from home_player.models import Capability

  _VOCAB = Capability.all()


  def parse_client_capabilities(header_value: str | None) -> set[str]:
      """Parse the X-Client-Capabilities header into a capability set.

      Missing/empty header => full legacy capability set (all of them), so the
      legacy QML client (which sends no header) keeps every action.
      Unknown tokens are ignored. The universally-supported "details" capability
      is ALWAYS injected into the returned set — it opens the in-UI detail
      overlay and never depends on the client announcing it.
      """
      if header_value is None or not header_value.strip():
          return Capability.all()
      tokens = (t.strip().lower() for t in header_value.split(","))
      caps = {t for t in tokens if t in _VOCAB}
      caps.add(Capability.DETAILS.value)
      return caps
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_capabilities.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: parse X-Client-Capabilities header\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 4 — Per-request action resolution

**Files:**
- Create: `backend/home_player/resolve.py`
- Test: `backend/tests/test_resolve.py`

**Interfaces:**
- Produces:
  - `resolve_item(item: Item, capabilities: set[str]) -> Item | None` — returns a copy of the item whose `action` is set to the first candidate matching a capability and whose `actions` list is cleared (clients never see candidates); returns `None` if no candidate matches. If the item has an empty `actions` list (not yet migrated), it is passed through unchanged (legacy fallback) so migration is incremental.
  - `resolve_rows(rows: list[Row], capabilities: set[str]) -> list[Row]` — maps `resolve_item` over each row's items, drops `None`s, and drops rows that become empty (reuses hide-empty semantics).

Steps:

- [ ] Create failing test `backend/tests/test_resolve.py`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  from home_player.resolve import resolve_item, resolve_rows


  def _item(item_id, candidates):
      return Item(
          id=item_id,
          title=item_id,
          type=ItemType.GAME,
          action=Action(type=ActionType.URL, value="placeholder"),
          actions=candidates,
      )


  class TestResolveItem:
      def test_picks_first_matching_candidate(self):
          item = _item("g", [
              ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
              ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
          ])
          out = resolve_item(item, {"play_video"})
          assert out is not None
          assert out.action.type == ActionType.URL
          assert out.action.value == "u"

      def test_prefers_higher_priority_candidate(self):
          item = _item("g", [
              ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
              ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
          ])
          out = resolve_item(item, {"moonlight", "play_video"})
          assert out.action.type == ActionType.MOONLIGHT
          assert out.action.value == "m"

      def test_drops_item_with_no_matching_candidate(self):
          item = _item("app", [
              ActionCandidate(type=ActionType.EXEC, value="firefox", requires=Capability.EXEC),
          ])
          assert resolve_item(item, {"play_video"}) is None

      def test_clears_candidate_list_in_output(self):
          item = _item("g", [
              ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
          ])
          out = resolve_item(item, {"play_video"})
          assert out.actions == []

      def test_legacy_item_without_candidates_passes_through(self):
          item = Item(
              id="legacy",
              title="legacy",
              type=ItemType.MOVIE,
              action=Action(type=ActionType.URL, value="jellyfin://play/x"),
          )
          out = resolve_item(item, {"play_video"})
          assert out is item


  class TestResolveRows:
      def _row(self, items):
          return Row(id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET,
                     priority=50, items=items)

      def test_drops_unmatched_items(self):
          row = self._row([
              _item("playable", [
                  ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
              ]),
              _item("exec_only", [
                  ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
              ]),
          ])
          out = resolve_rows([row], {"play_video"})
          assert len(out) == 1
          assert [i.id for i in out[0].items] == ["playable"]

      def test_hides_emptied_rows(self):
          row = self._row([
              _item("exec_only", [
                  ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
              ]),
          ])
          out = resolve_rows([row], {"play_video"})
          assert out == []

      def test_full_capabilities_keep_everything(self):
          row = self._row([
              _item("exec_only", [
                  ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC),
              ]),
          ])
          out = resolve_rows([row], Capability.all())
          assert len(out) == 1
          assert out[0].items[0].action.type == ActionType.EXEC
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_resolve.py -q`
  Expected: `ModuleNotFoundError: No module named 'home_player.resolve'`.
- [ ] Implement `backend/home_player/resolve.py`:
  ```python
  from __future__ import annotations

  from home_player.models import Action, Item, Row


  def resolve_item(item: Item, capabilities: set[str]) -> Item | None:
      """Resolve an item's ordered candidates to the single best action for a client.

      Returns a copy whose `action` is the first candidate the client supports and
      whose `actions` list is cleared (clients never see candidates). Returns None
      if no candidate matches. Items with no candidates (not yet migrated) pass
      through unchanged so migration can be incremental.
      """
      if not item.actions:
          return item
      for candidate in item.actions:
          if candidate.requires in capabilities:
              return item.model_copy(update={
                  "action": Action(type=candidate.type, value=candidate.value),
                  "actions": [],
              })
      return None


  def resolve_rows(rows: list[Row], capabilities: set[str]) -> list[Row]:
      """Resolve every item in every row for a client; drop unmatched items and
      hide rows that become empty."""
      resolved: list[Row] = []
      for row in rows:
          items = [
              r for r in (resolve_item(i, capabilities) for i in row.items)
              if r is not None
          ]
          if not items:
              continue
          resolved.append(row.model_copy(update={"items": items}))
      return resolved
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_resolve.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: per-request action resolution with item drop and row hide\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 5 — Wire resolution into HTTP endpoints (header-driven)

**Files:**
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_main_capabilities.py`

**Interfaces:**
- Consumes: `parse_client_capabilities`, `resolve_rows`, `resolve_item`.
- Produces: `GET /rows` and `GET /rows/{row_id}` honor `X-Client-Capabilities`. Missing header => full legacy set (existing tests in `test_main.py` keep passing). The emitted item shape is unchanged v1 (`action: {type, value}`), and the candidate `actions` list is stripped from the output.

Steps:

- [ ] Create failing test `backend/tests/test_main_capabilities.py`:
  ```python
  import pytest
  from httpx import ASGITransport, AsyncClient

  from home_player.cache import RowCache
  from home_player.main import create_app
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )


  @pytest.fixture
  def cache():
      c = RowCache()
      c.update("games", [Row(
          id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
          items=[
              Item(
                  id="g:stream", title="Streamable", type=ItemType.GAME,
                  action=Action(type=ActionType.URL, value="placeholder"),
                  actions=[
                      ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                      ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
                  ],
              ),
              Item(
                  id="g:exec", title="Local Only", type=ItemType.APP,
                  action=Action(type=ActionType.URL, value="placeholder"),
                  actions=[
                      ActionCandidate(type=ActionType.EXEC, value="firefox", requires=Capability.EXEC),
                  ],
              ),
          ],
      )])
      return c


  @pytest.fixture
  def app(cache):
      return create_app(cache=cache)


  @pytest.fixture
  async def client(app):
      transport = ASGITransport(app=app)
      async with AsyncClient(transport=transport, base_url="http://test") as c:
          yield c


  class TestRowsCapabilities:
      async def test_play_video_only_drops_exec_item(self, client):
          resp = await client.get("/rows", headers={"X-Client-Capabilities": "play_video"})
          data = resp.json()
          assert len(data) == 1
          ids = [i["id"] for i in data[0]["items"]]
          assert ids == ["g:stream"]
          assert data[0]["items"][0]["action"] == {"type": "url", "value": "u"}

      async def test_output_never_contains_candidate_list(self, client):
          resp = await client.get("/rows", headers={"X-Client-Capabilities": "play_video"})
          item = resp.json()[0]["items"][0]
          assert "actions" not in item

      async def test_full_capabilities_prefers_moonlight(self, client):
          resp = await client.get(
              "/rows", headers={"X-Client-Capabilities": "play_video,exec,dbus,moonlight"}
          )
          stream = next(i for i in resp.json()[0]["items"] if i["id"] == "g:stream")
          assert stream["action"] == {"type": "moonlight", "value": "m"}

      async def test_missing_header_is_legacy_full_set(self, client):
          resp = await client.get("/rows")
          ids = [i["id"] for i in resp.json()[0]["items"]]
          assert ids == ["g:stream", "g:exec"]

      async def test_row_by_id_respects_capabilities(self, client):
          resp = await client.get(
              "/rows/games", headers={"X-Client-Capabilities": "play_video"}
          )
          ids = [i["id"] for i in resp.json()["items"]]
          assert ids == ["g:stream"]

      async def test_row_by_id_emptied_returns_404(self, client):
          # capabilities that match nothing in a single-exec-item row -> row hidden
          c2 = RowCache()
          c2.update("apps", [Row(
              id="apps", title="Apps", card_style=CardStyle.POSTER, priority=80,
              items=[Item(
                  id="a:1", title="A", type=ItemType.APP,
                  action=Action(type=ActionType.URL, value="x"),
                  actions=[ActionCandidate(type=ActionType.EXEC, value="x", requires=Capability.EXEC)],
              )],
          )])
          app2 = create_app(cache=c2)
          transport = ASGITransport(app=app2)
          async with AsyncClient(transport=transport, base_url="http://test") as cl:
              resp = await cl.get("/rows/apps", headers={"X-Client-Capabilities": "play_video"})
          assert resp.status_code == 404
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_main_capabilities.py -q`
  Expected: assertions fail — e.g. `g:exec` still present, or `actions` key present, because endpoints don't resolve yet.
- [ ] Implement. In `backend/home_player/main.py`:
  - Add to imports near the top:
    ```python
    from fastapi import FastAPI, Header, HTTPException, WebSocket, WebSocketDisconnect
    ```
    (replace the existing `from fastapi import FastAPI, HTTPException, WebSocket, WebSocketDisconnect`), and add:
    ```python
    from home_player.capabilities import parse_client_capabilities
    from home_player.resolve import resolve_rows
    ```
  - Replace the `get_rows` and `get_row` endpoints:
    ```python
    @app.get("/rows")
    async def get_rows(x_client_capabilities: str | None = Header(default=None)):
        caps = parse_client_capabilities(x_client_capabilities)
        rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
        resolved = resolve_rows(rows, caps)
        return [row.model_dump() for row in resolved]

    @app.get("/rows/{row_id}")
    async def get_row(row_id: str, x_client_capabilities: str | None = Header(default=None)):
        caps = parse_client_capabilities(x_client_capabilities)
        row = _cache.get(row_id)
        if row is None:
            raise HTTPException(status_code=404, detail="Row not found")
        resolved = resolve_rows([row], caps)
        if not resolved:
            raise HTTPException(status_code=404, detail="Row not found")
        return resolved[0].model_dump()
    ```
- [ ] Run and expect PASS: `uv run pytest tests/test_main_capabilities.py tests/test_main.py -q`
  Expected: all pass (the legacy `test_main.py` still passes because items there have empty `actions` and pass through, and missing header => full set).
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: resolve actions per X-Client-Capabilities on /rows endpoints\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 6 — WebSocket broadcasts a lightweight `rows_updated` refetch signal (R6)

**Files:**
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_ws_resolve.py`

**Interfaces:**
- Produces: on cache change the WebSocket broadcasts a **lightweight signal** `{"type": "rows_updated"}` with **no row payload**. There is NO per-broadcast resolution (the full legacy set is no longer resolved on every change). On receipt the client re-fetches `GET /rows` with its own `X-Client-Capabilities` header, guaranteeing per-client-correct resolution on every live update (closes the dead-card-over-WS gap and removes the per-connection resolution that the old payload broadcast required). The dedupe-by-hash logic keeps suppressing no-op broadcasts, but the hash is now computed over the unresolved cache snapshot so the signal only fires on real changes.

Steps:

- [ ] Create failing test `backend/tests/test_ws_resolve.py`:
  ```python
  import json

  from home_player.cache import RowCache
  from home_player.main import create_app
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )


  class _FakeWS:
      def __init__(self):
          self.sent = []

      async def send_json(self, data):
          self.sent.append(data)


  def _make_cache():
      c = RowCache()
      c.update("games", [Row(
          id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
          items=[Item(
              id="g:stream", title="S", type=ItemType.GAME,
              action=Action(type=ActionType.URL, value="placeholder"),
              actions=[
                  ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                  ActionCandidate(type=ActionType.URL, value="u", requires=Capability.PLAY_VIDEO),
              ],
          )],
      )])
      return c


  async def test_broadcast_emits_signal_only_no_payload():
      cache = _make_cache()
      app = create_app(cache=cache)
      ws = _FakeWS()
      app.state.ws_manager._connections.append(ws)
      # The app exposes the broadcast builder for testing.
      await app.state.broadcast_rows()
      assert len(ws.sent) == 1
      payload = ws.sent[0]
      # Lightweight refetch signal: type only, no row payload.
      assert payload == {"type": "rows_updated"}
      assert "rows" not in payload
      # serializable
      json.dumps(payload)


  async def test_broadcast_deduped_on_unchanged_cache():
      cache = _make_cache()
      app = create_app(cache=cache)
      ws = _FakeWS()
      app.state.ws_manager._connections.append(ws)
      await app.state.broadcast_rows()
      await app.state.broadcast_rows()  # no cache change -> suppressed
      assert len(ws.sent) == 1
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_ws_resolve.py -q`
  Expected: `AttributeError: ... has no attribute 'broadcast_rows'`.
- [ ] Implement. In `backend/home_player/main.py`, refactor the broadcast logic out of the per-provider closure into a single named coroutine and expose it on `app.state`. Replace the `make_notify` block inside `lifespan` and add a module-visible builder.

  First, add imports already covered in Task 5 (`resolve_rows`, `parse_client_capabilities`). The broadcast no longer resolves, so it does NOT need `Capability` or `resolve_rows`.

  Replace the notify-closure section in `lifespan`:
  ```python
        # Start provider poll loops
        if registry is not None:
            await registry.setup_all(_config.providers)
            for provider in registry.all():
                task = asyncio.create_task(
                    poll_provider(provider, _cache, broadcast_rows)
                )
                _poll_tasks.append(task)
  ```
  Define `broadcast_rows` as a closure right before `lifespan` (so it can capture `_cache`, `_config`, `_ws_manager`, and `_last_broadcast_hash`). It hashes the unresolved cache snapshot purely to dedupe, but broadcasts ONLY the lightweight signal — no rows in the payload. Keep the hash in a mutable container to avoid `nonlocal` scoping issues:
  ```python
      _last_broadcast_hash = {"value": ""}

      async def broadcast_rows() -> None:
          # Hash the unresolved cache snapshot only to suppress no-op broadcasts.
          rows = _cache.get_all(order=_config.rows.order, hide_empty=True)
          snapshot = json.dumps([r.model_dump() for r in rows], sort_keys=True)
          h = hashlib.md5(snapshot.encode(), usedforsecurity=False).hexdigest()
          if h == _last_broadcast_hash["value"]:
              return
          _last_broadcast_hash["value"] = h
          # Lightweight refetch signal: clients re-fetch GET /rows with their own
          # X-Client-Capabilities header so resolution is always per-client-correct.
          await _ws_manager.broadcast({"type": "rows_updated"})
  ```
  Delete the old `_last_broadcast_hash: str = ""` line near the top of `create_app`. After `app.state.registry = registry`, expose the builder:
  ```python
      app.state.broadcast_rows = broadcast_rows
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_ws_resolve.py -q`
- [ ] Run the full suite to confirm no regression: `uv run pytest -q`
  Expected: all pass (`... passed`). If a pre-existing WS test asserted a `rows` payload in the broadcast, update it to assert `{"type": "rows_updated"}` with no payload.
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: broadcast lightweight rows_updated refetch signal over websocket\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 6b — Range-aware streaming media endpoint `GET /stream/{provider_id}/{path}` (R4)

**Files:**
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_stream.py`

**Interfaces:**
- Produces: `GET /stream/{provider_id}/{path:path}` — a range-aware STREAMING passthrough to the provider's upstream, separate from the buffered, 20 MB-capped image `/proxy`. It:
  - forwards the incoming `Range` request header to the upstream (so seeking/partial fetches work);
  - returns the upstream status code as-is (notably `206 Partial Content` for range requests, `200` for full requests);
  - forwards the upstream `Content-Range`, `Accept-Ranges`, and `Content-Type` response headers;
  - applies **no size cap** and **streams chunks** (`StreamingResponse` over `aiter_bytes()`), never buffering the whole body;
  - attaches the provider's auth headers (same `X-Emby-Token`/`X-Api-Key` pattern as `/proxy`);
  - applies the same path-traversal rejection as `/proxy`.
- This is the transport behind every `play_video` action value (all `url` candidate values are real `/stream/...` URLs).

Steps:

- [ ] Create failing test `backend/tests/test_stream.py`. Mirror the existing `test_proxy.py` mock-`proxy_client` pattern (a `MagicMock` whose `.stream` is an `@asynccontextmanager` yielding a fake streaming response), since the `/stream` endpoint reuses the same shared `_proxy_client.stream(...)` API:
  ```python
  from contextlib import asynccontextmanager
  from unittest.mock import MagicMock

  from httpx import ASGITransport, AsyncClient

  from home_player.config import AppConfig
  from home_player.main import create_app


  def _make_stream_response(status_code=200, content=b"", headers=None):
      resp = MagicMock()
      resp.status_code = status_code
      resp.headers = headers or {}

      async def aiter_bytes():
          chunk_size = 8192
          for i in range(0, len(content), chunk_size):
              yield content[i:i + chunk_size]

      resp.aiter_bytes = aiter_bytes
      return resp


  def _app_with_mock(stream_response, captured):
      config = AppConfig(providers={
          "jellyfin": {"url": "http://jellyfin.local:8096", "api_token": "secret"},
      })
      mock_client = MagicMock()

      @asynccontextmanager
      async def mock_stream(method, url, headers=None, **kwargs):
          captured["method"] = method
          captured["url"] = url
          captured["headers"] = headers or {}
          yield stream_response

      mock_client.stream = mock_stream
      return create_app(config=config, proxy_client=mock_client)


  async def _client(app):
      transport = ASGITransport(app=app)
      return AsyncClient(transport=transport, base_url="http://test")


  class TestStream:
      async def test_range_request_returns_206_with_content_range(self):
          captured = {}
          resp_obj = _make_stream_response(
              status_code=206,
              content=b"x" * 1024,
              headers={
                  "content-range": "bytes 0-1023/4096",
                  "accept-ranges": "bytes",
                  "content-type": "video/mp4",
              },
          )
          app = _app_with_mock(resp_obj, captured)
          async with await _client(app) as client:
              resp = await client.get(
                  "/stream/jellyfin/Videos/abc/stream.mp4",
                  headers={"Range": "bytes=0-1023"},
              )
          assert resp.status_code == 206
          assert resp.headers["content-range"] == "bytes 0-1023/4096"
          assert resp.headers["accept-ranges"] == "bytes"
          assert resp.headers["content-type"] == "video/mp4"
          # Range header forwarded upstream with provider auth token.
          assert captured["headers"]["Range"] == "bytes=0-1023"
          assert captured["headers"]["X-Emby-Token"] == "secret"

      async def test_full_request_streams_200(self):
          captured = {}
          resp_obj = _make_stream_response(
              status_code=200,
              content=b"y" * 50000,  # larger than the 20MB-free image cap path; no cap here
              headers={"content-type": "video/mp4", "accept-ranges": "bytes"},
          )
          app = _app_with_mock(resp_obj, captured)
          async with await _client(app) as client:
              resp = await client.get("/stream/jellyfin/Videos/abc/stream.mp4")
          assert resp.status_code == 200
          assert resp.headers["content-type"] == "video/mp4"
          assert resp.content == b"y" * 50000

      async def test_rejects_path_traversal(self):
          captured = {}
          app = _app_with_mock(_make_stream_response(), captured)
          async with await _client(app) as client:
              resp = await client.get("/stream/jellyfin/../etc/passwd")
          assert resp.status_code == 400

      async def test_unknown_provider_404(self):
          captured = {}
          app = _app_with_mock(_make_stream_response(), captured)
          async with await _client(app) as client:
              resp = await client.get("/stream/nope/x.mp4")
          assert resp.status_code == 404
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_stream.py -q`
  Expected: `404` for the `/stream/...` route (endpoint not defined yet).
- [ ] Implement. In `backend/home_player/main.py`:
  - Add `StreamingResponse` to the responses import (it currently imports only `Response`):
    ```python
    from fastapi.responses import Response, StreamingResponse
    ```
  - Add `Request` to the FastAPI import line (it already imports `Header`, `HTTPException`, etc. from Task 5):
    ```python
    from fastapi import FastAPI, Header, HTTPException, Request, WebSocket, WebSocketDisconnect
    ```
  - Add the endpoint right after `proxy_image`. It reuses the shared `_proxy_client.stream(...)` async-context API (same as `/proxy`) and the same provider-config/auth-header pattern, but streams without a size cap and is range-aware. The `.stream(...)` context must stay open while `StreamingResponse` consumes the body, so iterate inside the generator:
    ```python
    @app.get("/stream/{provider_id}/{path:path}")
    async def stream_media(provider_id: str, path: str, request: Request):
        # SSRF protection: reject path traversal (same as /proxy).
        if ".." in path.split("/"):
            raise HTTPException(status_code=400, detail="Invalid path")

        provider_config = _config.providers.get(provider_id, {})
        base_url = provider_config.get("url")
        if not base_url:
            raise HTTPException(status_code=404, detail=f"No URL for provider {provider_id}")

        target = f"{base_url}/{path}"
        headers: dict[str, str] = {}
        api_token = provider_config.get("api_token")
        if api_token:
            headers["X-Emby-Token"] = api_token  # Jellyfin
            headers["X-Api-Key"] = api_token      # Sonarr/Radarr
        # Forward the Range header so the client can seek / fetch partial content.
        range_header = request.headers.get("range")
        if range_header:
            headers["Range"] = range_header

        # Open the upstream stream first so we can read its status + headers
        # (notably 206 + Content-Range), then stream the body without buffering.
        cm = _proxy_client.stream("GET", target, headers=headers)
        upstream = await cm.__aenter__()
        passthrough = {}
        for h in ("content-range", "accept-ranges", "content-length"):
            if h in upstream.headers:
                passthrough[h] = upstream.headers[h]

        async def body():
            try:
                async for chunk in upstream.aiter_bytes():
                    yield chunk
            finally:
                await cm.__aexit__(None, None, None)

        return StreamingResponse(
            body(),
            status_code=upstream.status_code,  # 206 for range, 200 for full
            media_type=upstream.headers.get("content-type", "application/octet-stream"),
            headers=passthrough,
        )
    ```
    (The `mock_stream` `@asynccontextmanager` in the test works with `__aenter__`/`__aexit__` exactly as the real `httpx.AsyncClient.stream` does.)
- [ ] Run and expect PASS: `uv run pytest tests/test_stream.py -q`
- [ ] Run full suite + lint: `uv run pytest -q && uv run ruff check .`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: add range-aware streaming media endpoint\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 7 — Migrate providers to populate `actions:[...]`

Each provider step adds candidate lists and removes direct `action=` construction, keeping a single resolved `action` only as the (now placeholder) required field. Because `resolve_item` overwrites `action` from the chosen candidate, set `action` to the most-preferred candidate's `{type, value}` so any unmigrated/legacy path still shows something sensible, and so the model's required `action` field stays valid.

**R5 action-assignment rules (authoritative):**
- **Jellyfin media** → `[{type:"url", value:"<real /stream URL with required Jellyfin params>", requires:"play_video"}, {type:"details", value:"<item-id>", requires:"details"}]`. The `url` value is a real playable `/stream/...` URL (NOT `jellyfin://play/...`).
- **Sonarr/Radarr upcoming, and any browse-only / non-streamable item** → `[{type:"details", value:"<item-id>", requires:"details"}]` only. No `play_video` candidate — these were never playable.
- **GameSync** → `[{type:"moonlight", ...}, {type:"details", value:"<item-id>", requires:"details"}]`. Drop the fake `gamesync://` `play_video` fallback entirely (there is no real game-stream HTTP endpoint yet); not-installed games carry only a `details` candidate.
- **Desktop / Waydroid apps** → `[{type:"exec", ...}, {type:"details", value:"<item-id>", requires:"details"}]`. The `details` candidate guarantees the card never vanishes for a client without `exec`.

Every item carries a `details` candidate LAST, so with `"details"` always in the resolved set nothing is ever dropped — a remote client just sees the detail-overlay action instead of a native-launch one.

Do these one provider at a time, each with its own failing test → impl → pass → commit.

### 7a — Jellyfin (media => real /stream url + details)

**Files:** Modify `backend/home_player/providers/jellyfin.py`; Test `backend/tests/providers/test_jellyfin.py`.

Per R5: Jellyfin media gets a `url`/`play_video` candidate whose value is a **real playable `/stream/...` URL** (routed through Task 6b's streaming endpoint), NOT `jellyfin://play/...`, plus a trailing `details` candidate (value = the full item id). The `/stream` path mirrors the `/proxy` path shape: `/stream/jellyfin/Videos/{item_id}/stream` with Jellyfin's required direct-play params (`static=true`, `api_key=<token>`, a `mediaSourceId`/`deviceId` as needed). The token is the provider's `api_token` (already on `self._token`).

- [ ] Add a failing test (append to `backend/tests/providers/test_jellyfin.py`):
  ```python
  def test_map_item_has_real_stream_url_then_details():
      from home_player.providers.jellyfin import JellyfinProvider
      from home_player.models import Capability
      p = JellyfinProvider()
      p._user_id = "u"
      p._token = "secret"
      raw = {"Id": "abc", "Type": "Movie", "Name": "Dune", "ImageTags": {"Primary": "t"}}
      item = p._map_item(raw)
      reqs = [c.requires for c in item.actions]
      assert reqs == [Capability.PLAY_VIDEO, Capability.DETAILS]
      url_c, details_c = item.actions
      assert url_c.type == "url"
      # Real /stream passthrough URL, not a jellyfin:// scheme.
      assert url_c.value.startswith("/stream/jellyfin/Videos/abc/stream")
      assert "static=true" in url_c.value
      assert "api_key=secret" in url_c.value
      assert "jellyfin://" not in url_c.value
      assert details_c.type == "details"
      assert details_c.value == "jellyfin:movie:abc"
      assert item.action.type == "url"
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_jellyfin.py::test_map_item_has_real_stream_url_then_details -q`
  Expected: assertion fails (actions empty / wrong value).
- [ ] Implement: in `jellyfin.py`, update imports and `_map_item`'s `return`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
          full_id = f"jellyfin:{item_type}:{item_id}"
          # Real, playable direct-play URL routed through the backend /stream
          # passthrough (Task 6b), with Jellyfin's required query params.
          stream_url = (
              f"/stream/jellyfin/Videos/{item_id}/stream"
              f"?static=true&mediaSourceId={item_id}&api_key={self._token}"
          )
          return Item(
              id=full_id,
              title=title,
              subtitle=subtitle,
              type=ItemType(item_type) if item_type in ("episode", "movie") else ItemType.MOVIE,
              image_url=image_url,
              poster_url=poster_url,
              logo_url=logo_url,
              progress=progress,
              metadata=metadata,
              actions=[
                  ActionCandidate(
                      type=ActionType.URL, value=stream_url, requires=Capability.PLAY_VIDEO,
                  ),
                  ActionCandidate(
                      type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
                  ),
              ],
              action=Action(type=ActionType.URL, value=stream_url),
          )
  ```
  Note: the web UI prepends the backend base URL to relative `/stream/...` values exactly as it already does for `/proxy/...` image URLs.
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_jellyfin.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: jellyfin items expose real /stream play_video plus details candidates\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7b — Desktop (apps => exec)

**Files:** Modify `backend/home_player/providers/desktop.py`; Test `backend/tests/providers/test_desktop.py`.

- [ ] Add failing test (append to `test_desktop.py`):
  ```python
      async def test_app_has_exec_then_details_candidate(self, provider):
          from home_player.models import Capability
          rows = await provider.poll()
          item = next(i for i in rows[0].items if i.title == "Firefox")
          reqs = [c.requires for c in item.actions]
          assert reqs == [Capability.EXEC, Capability.DETAILS]
          assert item.actions[0].type == "exec"
          assert "firefox" in item.actions[0].value
          assert item.actions[1].type == "details"
          assert item.actions[1].value == item.id
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_desktop.py::TestDesktopProvider::test_app_has_exec_then_details_candidate -q`
  Expected: assertion fails (actions empty).
- [ ] Implement: in `desktop.py`, update imports and the `return Item(...)`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
          full_id = f"desktop:{app_id}"
          return Item(
              id=full_id,
              title=name,
              type=ItemType.APP,
              poster_url=f"icon://{icon}" if icon else None,
              actions=[
                  ActionCandidate(
                      type=ActionType.EXEC, value=exec_cmd, requires=Capability.EXEC,
                  ),
                  ActionCandidate(
                      type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
                  ),
              ],
              action=Action(type=ActionType.EXEC, value=exec_cmd),
          )
  ```
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_desktop.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: desktop apps expose exec then details action candidates\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7c — Waydroid (apps => exec)

**Files:** Modify `backend/home_player/providers/waydroid.py`; Test `backend/tests/providers/test_waydroid.py`.

- [ ] Add failing test (append to `test_waydroid.py`, matching its existing fixture shape — read the file first to reuse the provider fixture; the test below assumes a `provider` fixture yielding at least one waydroid app):
  ```python
      async def test_waydroid_app_has_exec_then_details_candidate(self, provider):
          from home_player.models import Capability
          rows = await provider.poll()
          item = rows[0].items[0]
          reqs = [c.requires for c in item.actions]
          assert reqs == [Capability.EXEC, Capability.DETAILS]
          assert item.actions[0].type == "exec"
          assert item.actions[1].type == "details"
          assert item.actions[1].value == item.id
  ```
  (If `test_waydroid.py` uses standalone functions rather than a class, add an equivalent standalone test that builds the provider the same way the existing tests do — read the file and mirror its setup exactly.)
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_waydroid.py -q`
  Expected: the new test fails (actions empty / wrong shape).
- [ ] Implement: in `waydroid.py`, update imports and the `return Item(...)`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
          full_id = f"waydroid:{path.stem}"
          return Item(
              id=full_id,
              title=name,
              type=ItemType.APP,
              poster_url=icon,
              actions=[
                  ActionCandidate(
                      type=ActionType.EXEC, value=exec_cmd, requires=Capability.EXEC,
                  ),
                  ActionCandidate(
                      type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
                  ),
              ],
              action=Action(type=ActionType.EXEC, value=exec_cmd),
          )
  ```
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_waydroid.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: waydroid apps expose exec then details action candidates\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7d — GameSync (moonlight, then details — no fake play_video)

**Files:** Modify `backend/home_player/providers/gamesync.py`; Test `backend/tests/providers/test_gamesync.py`.

Per R5: an installed game with a `sunshine_app_name` gets a `moonlight` candidate first, then a `details` candidate (value = the full item id). DROP the fake `gamesync://` `play_video` fallback entirely — there is no real game-stream HTTP endpoint yet, so offering `play_video` would render a dead card on a phone. A not-installed game gets only a `details` candidate (it is browse/request-only). Because `"details"` is universally supported, every game stays actionable and is never dropped.

- [ ] Add failing test (append to `test_gamesync.py`):
  ```python
      async def test_installed_game_has_moonlight_then_details(self, provider):
          from home_player.models import Capability
          with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
              rows = await provider.poll()
              elden = next(i for i in rows[0].items if "Elden" in i.title)
              reqs = [c.requires for c in elden.actions]
              assert reqs == [Capability.MOONLIGHT, Capability.DETAILS]
              assert elden.actions[0].type == "moonlight"
              assert "moonlight" in elden.actions[0].value
              assert elden.actions[1].type == "details"
              assert elden.actions[1].value == elden.id
              # No fake play_video fallback.
              assert Capability.PLAY_VIDEO not in reqs

      async def test_uninstalled_game_has_details_only(self, provider):
          from home_player.models import Capability
          with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
              rows = await provider.poll()
              fortnite = next(i for i in rows[0].items if "Fortnite" in i.title)
              reqs = [c.requires for c in fortnite.actions]
              assert reqs == [Capability.DETAILS]
              assert fortnite.actions[0].type == "details"
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_gamesync.py -q`
  Expected: the two new tests fail (actions empty / wrong shape).
- [ ] Implement: in `gamesync.py`, update imports and the per-game block:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
          for g in games:
              state = g.get("state", "not_installed")
              sunshine_app = g.get("sunshine_app_name")
              full_id = f"gamesync:{g['id']}"
              details_candidate = ActionCandidate(
                  type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
              )

              if state == "installed" and sunshine_app:
                  candidates = [
                      ActionCandidate(
                          type=ActionType.MOONLIGHT,
                          value=f"moonlight stream {vm_host} \"{sunshine_app}\"",
                          requires=Capability.MOONLIGHT,
                      ),
                      details_candidate,
                  ]
              else:
                  # Not installed / not streamable: browse-only, details only.
                  candidates = [details_candidate]

              items.append(Item(
                  id=full_id,
                  title=g["name"],
                  subtitle=g.get("source", "").capitalize(),
                  type=ItemType.GAME,
                  image_url=g.get("cover_url"),
                  poster_url=g.get("cover_url"),
                  metadata={
                      "state": state,
                      "gpu_profile": g.get("gpu_profile_recommended"),
                      "source": g.get("source"),
                  },
                  actions=candidates,
                  action=Action(type=candidates[0].type, value=candidates[0].value),
              ))
  ```
  Note: the existing `test_installed_game_launches_moonlight` test asserts `elden.action.type == ActionType.EXEC`. That assertion changes meaning — update that existing test to assert the candidate instead:
  ```python
      async def test_installed_game_launches_moonlight(self, provider):
          from home_player.models import ActionType as _AT
          with patch.object(provider, "_get", new_callable=AsyncMock, return_value=GAMES_RESPONSE):
              rows = await provider.poll()
              elden = next(i for i in rows[0].items if "Elden" in i.title)
              assert elden.actions[0].type == _AT.MOONLIGHT
              assert "moonlight" in elden.actions[0].value
  ```
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_gamesync.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: gamesync games expose moonlight then details candidates\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7e — Sonarr (upcoming => details only)

**Files:** Modify `backend/home_player/providers/sonarr.py`; Test `backend/tests/providers/test_sonarr.py`.

Per R5: upcoming episodes were never playable — they are browse/manage-only. They carry a SINGLE `details` candidate (value = the full item id; the web UI opens the detail overlay). NO `play_video` candidate.

- [ ] Add failing test (append to `test_sonarr.py`):
  ```python
      async def test_episode_has_details_candidate_only(self, provider):
          from home_player.models import Capability
          # reuse the provider's existing mock setup (read the file; mirror it)
          rows = await provider.poll()
          item = rows[0].items[0]
          reqs = [c.requires for c in item.actions]
          assert reqs == [Capability.DETAILS]
          assert item.actions[0].type == "details"
          assert item.actions[0].value == item.id
          assert Capability.PLAY_VIDEO not in reqs
  ```
  (Read `test_sonarr.py` first and mirror however it mocks `_get`; the assertion body is what matters.)
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_sonarr.py -q`
  Expected: the new test fails on the actions shape.
- [ ] Implement: in `sonarr.py`, update imports and the `items.append(Item(...))`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
              full_id = f"sonarr:episode:{ep['id']}"
              items.append(Item(
                  id=full_id,
                  title=series_title,
                  subtitle=f"S{s_num} E{e_num} · {ep.get('title', '')}",
                  type=ItemType.UPCOMING,
                  image_url=fanart,
                  poster_url=poster,
                  metadata={
                      "air_date": air_date,
                      "status": "downloaded" if ep.get("hasFile") else "pending",
                  },
                  actions=[
                      ActionCandidate(
                          type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
                      ),
                  ],
                  action=Action(type=ActionType.DETAILS, value=full_id),
              ))
  ```
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_sonarr.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: sonarr upcoming episodes expose details candidate only\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7f — Radarr (upcoming => details only)

**Files:** Modify `backend/home_player/providers/radarr.py`; Test `backend/tests/providers/test_radarr.py`.

Per R5: upcoming movies are browse/manage-only — a single `details` candidate, no `play_video`.

- [ ] Add failing test (append to `test_radarr.py`, mirroring its existing mock setup):
  ```python
      async def test_movie_has_details_candidate_only(self, provider):
          from home_player.models import Capability
          rows = await provider.poll()
          item = rows[0].items[0]
          reqs = [c.requires for c in item.actions]
          assert reqs == [Capability.DETAILS]
          assert item.actions[0].type == "details"
          assert item.actions[0].value == item.id
          assert Capability.PLAY_VIDEO not in reqs
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/providers/test_radarr.py -q`
  Expected: new test fails on actions shape.
- [ ] Implement: in `radarr.py`, update imports and the `items.append(Item(...))`:
  ```python
  from home_player.models import (
      Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
  )
  ```
  ```python
              full_id = f"radarr:movie:{movie['id']}"
              items.append(Item(
                  id=full_id,
                  title=movie.get("title", "Unknown"),
                  subtitle=release_date if release_date else None,
                  type=ItemType.UPCOMING,
                  image_url=fanart,
                  poster_url=poster,
                  metadata={
                      "year": movie.get("year"),
                      "status": "downloaded" if movie.get("hasFile") else "pending",
                  },
                  actions=[
                      ActionCandidate(
                          type=ActionType.DETAILS, value=full_id, requires=Capability.DETAILS,
                      ),
                  ],
                  action=Action(type=ActionType.DETAILS, value=full_id),
              ))
  ```
- [ ] Run and expect PASS: `uv run pytest tests/providers/test_radarr.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: radarr upcoming movies expose details candidate only\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7g — Favorites (carry candidates through)

Favorites resolves items by id from other rows. Because it reuses the original `Item` objects, candidates already flow through unchanged — add a regression test only.

**Files:** Test `backend/tests/providers/test_favorites.py`.

- [ ] Add a regression test (append to `test_favorites.py`; read the file first to reuse its cache-population fixture). The test should put an item with an `actions` candidate list into the cache under some row, mark it as a favorite, poll, and assert the favorite item still carries the candidate list:
  ```python
  async def test_favorite_preserves_action_candidates():
      from home_player.cache import RowCache
      from home_player.models import (
          Action, ActionCandidate, ActionType, CardStyle, Capability, Item, ItemType, Row,
      )
      from home_player.providers.favorites import FavoritesProvider

      cache = RowCache()
      cache.update("games", [Row(
          id="games", title="Games", card_style=CardStyle.LANDSCAPE_INSET, priority=50,
          items=[Item(
              id="gamesync:steam-1", title="Elden Ring", type=ItemType.GAME,
              action=Action(type=ActionType.MOONLIGHT, value="m"),
              actions=[
                  ActionCandidate(type=ActionType.MOONLIGHT, value="m", requires=Capability.MOONLIGHT),
                  ActionCandidate(type=ActionType.DETAILS, value="gamesync:steam-1", requires=Capability.DETAILS),
              ],
          )],
      )])
      p = FavoritesProvider(cache=cache)
      await p.setup({"items": ["gamesync:steam-1"]})
      rows = await p.poll()
      fav = rows[0].items[0]
      assert [c.requires for c in fav.actions] == [Capability.MOONLIGHT, Capability.DETAILS]
  ```
- [ ] Run and expect PASS immediately (no impl change needed — this confirms pass-through):
  `uv run pytest tests/providers/test_favorites.py::test_favorite_preserves_action_candidates -q`
  Expected: PASS. If it fails, the favorites provider is copying items and must be fixed to preserve `actions`; otherwise no change.
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'test: favorites preserve action candidates through resolution\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

### 7h — Full suite regression after migration

- [ ] Run the entire suite: `uv run pytest -q`
  Expected: all tests pass (count grows beyond the original 66, e.g. `N passed`).
- [ ] Run ruff: `uv run ruff check .`
  Expected: `All checks passed!`
- [ ] If ruff flags issues, fix and re-run, then commit:
  ```
  git add -A && git commit -m "$(printf 'fix: ruff lint after provider action migration\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 8 — Clean non-loopback bind interface + documentation

**Files:**
- Modify: `backend/home_player/config.py`
- Modify: `backend/home_player/main.py`
- Create: `backend/docs/bind-interface.md`
- Test: `backend/tests/test_bind.py`

**Interfaces:**
- Produces: `BackendConfig.host` stays configurable (default `127.0.0.1`, NOT `0.0.0.0`). A `BackendConfig.bind_summary() -> str` helper for logging, and a startup log line stating the bound interface. Documentation explains binding to an IPID-provided interface.

Steps:

- [ ] Create failing test `backend/tests/test_bind.py`:
  ```python
  from home_player.config import BackendConfig


  class TestBackendBind:
      def test_default_is_loopback_not_wildcard(self):
          cfg = BackendConfig()
          assert cfg.host == "127.0.0.1"
          assert cfg.host != "0.0.0.0"

      def test_accepts_non_loopback_interface(self):
          cfg = BackendConfig(host="10.42.0.1", port=9600)
          assert cfg.host == "10.42.0.1"

      def test_bind_summary_mentions_host_and_port(self):
          cfg = BackendConfig(host="10.42.0.1", port=9600)
          s = cfg.bind_summary()
          assert "10.42.0.1" in s
          assert "9600" in s
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_bind.py -q`
  Expected: `AttributeError: 'BackendConfig' object has no attribute 'bind_summary'`.
- [ ] Implement in `config.py`, replace the `BackendConfig` class:
  ```python
  class BackendConfig(BaseModel):
      # Bind to loopback by default. For remote/IPID reach, set host to the
      # IPID-provided interface address (never 0.0.0.0 by default; the operator
      # or IPID chooses the interface explicitly). See backend/docs/bind-interface.md.
      host: str = "127.0.0.1"
      port: int = 9600

      def bind_summary(self) -> str:
          return f"{self.host}:{self.port}"
  ```
- [ ] Add a startup log in `main.py` `cli()`:
  ```python
  def cli():
      import uvicorn
      app = build_app()
      cfg = app.state.config.backend
      logger.info("Binding Home Player backend to %s", cfg.bind_summary())
      uvicorn.run(app, host=cfg.host, port=cfg.port)
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_bind.py -q`
- [ ] Create `backend/docs/bind-interface.md`:
  ```markdown
  # Backend bind interface

  The backend binds to `backend.host:backend.port` from `~/.config/home-player/config.yaml`.

  - **Default:** `127.0.0.1:9600` (loopback only). Safe out of the box; no remote exposure.
  - **Never** default to `0.0.0.0`. The operator (or IPID) chooses the interface explicitly.

  ## Binding to the IPID-provided interface

  Remote/mobile reach happens over IPID, not a public port or a generic VPN. IPID
  provides a network interface (e.g. a virtual/overlay address); set `backend.host`
  to that address so the backend is reachable only over the IPID fabric:

  ```yaml
  backend:
    host: 10.42.0.1   # the IPID-provided interface address on this host
    port: 9600
  ```

  IPID authenticates callers at the boundary. The backend trusts the verified
  caller identity IPID supplies (see identity passthrough); it writes no auth of
  its own. Do not expose this port publicly.

  On startup the backend logs the bound interface, e.g.:

  ```
  INFO  Binding Home Player backend to 10.42.0.1:9600
  ```
  ```
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: document and log configurable bind interface\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 9 — IPID identity passthrough (trust, no auth)

**Files:**
- Create: `backend/home_player/identity.py`
- Modify: `backend/home_player/main.py`
- Test: `backend/tests/test_identity.py`

**Interfaces:**
- Produces:
  - `read_caller_identity(header_value: str | None) -> str | None` — reads the IPID-provided verified identity from the `X-IPID-Identity` header (the boundary already authenticated it; we only read/trust). Returns the trimmed `DID:IP` string, or `None` if absent/blank.
  - `GET /rows` and `GET /whoami` surface the verified identity. `GET /whoami` returns `{"identity": <did or null>}`. We write NO password/token/OIDC verification — the value is trusted because it arrives over the IPID boundary.

Steps:

- [ ] Create failing test `backend/tests/test_identity.py`:
  ```python
  import pytest
  from httpx import ASGITransport, AsyncClient

  from home_player.cache import RowCache
  from home_player.identity import read_caller_identity
  from home_player.main import create_app


  class TestReadCallerIdentity:
      def test_reads_header(self):
          assert read_caller_identity("did:ip:abc123") == "did:ip:abc123"

      def test_trims_whitespace(self):
          assert read_caller_identity("  did:ip:abc123  ") == "did:ip:abc123"

      def test_absent_is_none(self):
          assert read_caller_identity(None) is None
          assert read_caller_identity("") is None
          assert read_caller_identity("   ") is None


  @pytest.fixture
  async def client():
      app = create_app(cache=RowCache())
      transport = ASGITransport(app=app)
      async with AsyncClient(transport=transport, base_url="http://test") as c:
          yield c


  class TestWhoami:
      async def test_surfaces_verified_identity(self, client):
          resp = await client.get("/whoami", headers={"X-IPID-Identity": "did:ip:abc123"})
          assert resp.status_code == 200
          assert resp.json() == {"identity": "did:ip:abc123"}

      async def test_no_identity_returns_null(self, client):
          resp = await client.get("/whoami")
          assert resp.status_code == 200
          assert resp.json() == {"identity": None}
  ```
- [ ] Run and expect FAIL: `uv run pytest tests/test_identity.py -q`
  Expected: `ModuleNotFoundError: No module named 'home_player.identity'`.
- [ ] Implement `backend/home_player/identity.py`:
  ```python
  from __future__ import annotations

  # The backend writes NO auth. IPID authenticates the caller at the network
  # boundary and supplies the verified DID:IP identity in the X-IPID-Identity
  # header. We read and trust it; we do not verify passwords/tokens/OIDC here.
  IDENTITY_HEADER = "X-IPID-Identity"


  def read_caller_identity(header_value: str | None) -> str | None:
      """Return the IPID-verified caller identity (DID:IP), or None if absent."""
      if header_value is None or not header_value.strip():
          return None
      return header_value.strip()
  ```
- [ ] Implement the `/whoami` endpoint in `main.py`. Add the import (alongside the Task 5 imports):
  ```python
  from home_player.identity import read_caller_identity
  ```
  Add the endpoint after `health`:
  ```python
      @app.get("/whoami")
      async def whoami(x_ipid_identity: str | None = Header(default=None)):
          return {"identity": read_caller_identity(x_ipid_identity)}
  ```
- [ ] Run and expect PASS: `uv run pytest tests/test_identity.py -q`
- [ ] Commit:
  ```
  git add -A && git commit -m "$(printf 'feat: trust and surface IPID-provided caller identity\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```

---

## Task 10 — Final full-suite + lint verification

**Files:** none (verification only).

Steps:

- [ ] Run the complete suite: `uv run pytest -q`
  Expected: all pass (e.g. `N passed in <time>s`), with `N` clearly above the original 66.
- [ ] Run lint: `uv run ruff check .`
  Expected: `All checks passed!`
- [ ] Confirm the legacy path is intact: re-read `backend/tests/test_main.py` results in the run above — `TestGetRows`, `TestGetRowById`, `TestHealth` all green (missing header => full legacy capability set => no items dropped).
- [ ] If everything is green, no further commit is needed (work was committed per task). If lint required fixes, commit:
  ```
  git add -A && git commit -m "$(printf 'fix: final ruff and test cleanup for client-aware actions\n\nCo-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>')"
  ```
