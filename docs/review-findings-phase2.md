# Phase 2 Halfway Review Findings

## Critical

- **C1**: `config.py:27` — `resolve_secrets` uses `fullmatch`, so embedded `${op://...}` in strings silently ignored. Use `re.sub`.
- **C2**: `main.py:96-120` — Proxy endpoint is an open SSRF vector (no path validation). Also creates new httpx client per request (no pooling).
- **C3**: `jellyfin.py:157` — `logo_url` set unconditionally without checking if logo image exists. Will produce 404s.

## Important

- **I1**: `main.py:122` — `@app.on_event("startup")` is deprecated. Migrate to `lifespan` context manager.
- **I2**: `waydroid.py:39` + `desktop.py:44` — Both produce `id="apps"` rows. Cache collision means `/rows/apps` returns random one. Need to merge items.
- **I3**: All HTTP providers create `httpx.AsyncClient` in `setup()` but never close. No teardown hook.
- **I4**: `cache.py:32-36` — Wildcard pattern sorting has no test coverage.
- **I5**: `main.py:139-143` — `cli()` does not set up provider registry. Backend won't poll anything.
- **I6**: `main.py:127-133` — WebSocket broadcasts full rows payload on every poll. Redundant.
- **I7**: No test for WebSocket endpoint or ConnectionManager.
- **I8**: `sonarr.py:44-45` + `radarr.py:38-39` — Images use raw `remoteUrl`, not proxied through `/proxy/`.

## Minor

- **M1**: `models.py:29` — `Item.type` is unvalidated `str`, not enum.
- **M2**: `providers/__init__.py` — No `__all__` exports.
- **M3**: `desktop.py:66` — `split("%")` truncates legit `%` in commands. Should use XDG field code regex.
- **M4**: `main.py:33` — `ConnectionManager.disconnect` raises `ValueError` if WS already removed.
- **M5**: `cache.py:3,9` — `threading.Lock` unnecessary for asyncio-only usage.
