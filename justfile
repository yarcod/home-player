default:
    @just --list

# Start backend (:9600) + web UI (:8085) and open the app in the browser.
# Skips whichever half is already running; Ctrl-C stops what it started.
run:
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'kill $(jobs -p) 2>/dev/null' EXIT
    if ! curl -sf http://127.0.0.1:9600/health >/dev/null; then
        (cd backend && uv run home-player-backend) &
    fi
    if ! curl -sf http://127.0.0.1:8085 >/dev/null; then
        (cd web && trunk serve) &
    fi
    # Both halves, not just the web one. Opening the browser on the web UI
    # alone shows "Can't reach the backend" for as long as the backend is
    # still starting — which reads as a broken app rather than a slow one.
    echo "Waiting for the backend (slow while 1Password references resolve)..."
    timeout 300 bash -c 'until curl -sf http://127.0.0.1:9600/health >/dev/null; do sleep 2; done'
    echo "Waiting for web UI (first WASM build can take ~1 min)..."
    timeout 300 bash -c 'until curl -sf http://127.0.0.1:8085 >/dev/null; do sleep 2; done'
    xdg-open http://127.0.0.1:8085
    wait

# Backend test suite
test-backend:
    cd backend && uv run pytest

# Web (wasm) test suite — needs geckodriver or chromedriver
test-web:
    # Debug info makes the test binaries too large for Firefox to compile.
    cd web && CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --target wasm32-unknown-unknown
