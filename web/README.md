# home-player-web

The single source-of-truth Home Player UI: a Leptos (Rust → WASM) app rendering the
Netflix-style homescreen. Hosted by the Tauri shells (`../shell`) or run standalone in a browser.

## Prerequisites

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk
cargo install wasm-bindgen-cli
# headless test runner (one of):
#   geckodriver (Firefox)  or  chromedriver (Chrome)
```

## Develop

```bash
trunk serve        # http://127.0.0.1:8085
```

Point at a backend by setting the global before load (Trunk: edit index.html or inject):
`window.__HOMEPLAYER_BACKEND__ = "http://127.0.0.1:9600"` (default).

## Test

```bash
cargo test --target wasm32-unknown-unknown    # runs wasm-bindgen-test in a headless browser
```

## Build for shells

```bash
trunk build --release   # outputs dist/, consumed by ../shell (Tauri)
```

## Architecture

- `model.rs` — DTOs mirroring the backend's resolved row/item/action shape.
- `config.rs` — capability vocabulary, `X-Client-Capabilities` header, backend base URL, image URL resolution.
- `bridge.rs` — `window.__HOMEPLAYER_BRIDGE__` bindings + a browser-only stub (`play_video` only).
- `nav.rs` — pure spatial-navigation focus state machine (up/down/left/right/select/back/info).
- `hero.rs` — binge-velocity hero selection.
- `api.rs` — `fetch_rows` / `fetch_row` with the capability header.
- `live.rs` — WebSocket `/ws` refetch signal + polling fallback.
- `player.rs` — HLS-vs-direct decision + hls.js attach (degrades gracefully if the hls.js global is absent).
- `dispatch.rs` — routes a resolved action: `url`→play, `details`→overlay, `exec`/`dbus`/`moonlight`→bridge launch.
- `input.rs` — registers `window.__HOMEPLAYER_INPUT__` + keyboard and mouse-button fallbacks (an air mouse remote's Back, Home and Menu keys, and right-click as Back).
- `components/` — `Card` (landscape/landscape-inset/poster), `ContentRow`, `HeroBanner`, `DetailOverlay`, `PlayerView`.
- `lib.rs` — the `App` shell wiring rows, hero, focus, input, dispatch, overlays, player, and live updates.

Cross-plan contracts: the HTTP/WS API (backend, Plan B) and the JS Bridge/Input globals (Tauri shells, Plans D/E).
