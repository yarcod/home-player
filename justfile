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
    echo "Waiting for web UI (first WASM build can take ~1 min)..."
    timeout 300 bash -c 'until curl -sf http://127.0.0.1:8085 >/dev/null; do sleep 2; done'
    xdg-open http://127.0.0.1:8085
    wait

# Backend test suite
test-backend:
    cd backend && uv run pytest

# Web (wasm) test suite — needs geckodriver or chromedriver
test-web:
    cd web && cargo test --target wasm32-unknown-unknown
