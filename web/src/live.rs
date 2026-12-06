use crate::api::fetch_rows;
use crate::config::Capability;
use crate::game_state::{parse_game_state, GameState};
use crate::model::{Download, DownloadsMsg, InstallJobMsg, LaunchSession, ReceiverVolume, Row, RowsUpdated};
use futures::StreamExt;
use gloo_net::websocket::{futures::WebSocket, Message};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen_futures::spawn_local;
use web_sys::console;

/// Quick enough that a launch in progress hardly notices a backend restart.
const RECONNECT_MS: u32 = 3_000;

pub fn ws_url(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    let scheme_swapped = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        trimmed.to_string()
    };
    format!("{scheme_swapped}/ws")
}

/// Spec R6: the `/ws` message is a bare refetch SIGNAL — `{type:"rows_updated"}`, no rows.
/// Returns true when the signal indicates the client should re-fetch `GET /rows`.
pub fn is_refetch_signal(text: &str) -> bool {
    matches!(
        serde_json::from_str::<RowsUpdated>(text),
        Ok(RowsUpdated { msg_type }) if msg_type == "rows_updated"
    )
}

/// Parses a `/ws` message as a `launch_session` event; `None` for any other message
/// type (e.g. `rows_updated`) or malformed input.
pub fn parse_launch_session(text: &str) -> Option<LaunchSession> {
    let msg: LaunchSession = serde_json::from_str(text).ok()?;
    (msg.msg_type == "launch_session").then_some(msg)
}

pub fn parse_install_job(text: &str) -> Option<InstallJobMsg> {
    let msg: InstallJobMsg = serde_json::from_str(text).ok()?;
    (msg.msg_type == "install_job").then_some(msg)
}

/// Parses a `/ws` message as the download snapshot; `None` for anything else.
pub fn parse_downloads(text: &str) -> Option<std::collections::HashMap<String, Download>> {
    let msg: DownloadsMsg = serde_json::from_str(text).ok()?;
    (msg.msg_type == "downloads").then_some(msg.items)
}

/// Parses a `/ws` message as the receiver's volume; `None` for anything else.
pub fn parse_receiver_volume(text: &str) -> Option<ReceiverVolume> {
    #[derive(serde::Deserialize)]
    struct Msg {
        #[serde(rename = "type")]
        msg_type: String,
        #[serde(flatten)]
        volume: ReceiverVolume,
    }
    let msg: Msg = serde_json::from_str(text).ok()?;
    (msg.msg_type == "receiver_volume").then_some(msg.volume)
}

/// Parses a `/ws` message as a language change; `None` for anything else.
pub fn parse_settings_updated(text: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Msg {
        #[serde(rename = "type")]
        msg_type: String,
        language: Option<String>,
    }
    let msg: Msg = serde_json::from_str(text).ok()?;
    if msg.msg_type == "settings_updated" { msg.language } else { None }
}

/// A connection of its own for language changes, so every window (the
/// homescreen and the overlay) follows the setting without sharing a socket.
pub fn spawn_settings_listener<F>(base: String, on_language: F)
where
    F: Fn(String) + 'static,
{
    spawn_local(async move {
        loop {
            if let Ok(mut ws) = WebSocket::open(&ws_url(&base)) {
                // A change made while this was not connected was missed: ask
                // for the setting again, so each (re)connect corrects it.
                if let Ok(tag) = crate::api::fetch_settings(&base).await {
                    on_language(tag);
                }
                while let Some(Ok(msg)) = ws.next().await {
                    if let Message::Text(text) = msg {
                        if let Some(tag) = parse_settings_updated(&text) {
                            on_language(tag);
                        }
                    }
                }
            }
            TimeoutFuture::new(RECONNECT_MS).await;
        }
    });
}

/// A connection of its own for the receiver's volume, so both the homescreen
/// and the overlay window can draw the bar without sharing the rows' socket.
pub fn spawn_receiver_volume<F>(base: String, on_volume: F)
where
    F: Fn(ReceiverVolume) + 'static,
{
    spawn_local(async move {
        loop {
            if let Ok(mut ws) = WebSocket::open(&ws_url(&base)) {
                while let Some(Ok(msg)) = ws.next().await {
                    if let Message::Text(text) = msg {
                        if let Some(volume) = parse_receiver_volume(&text) {
                            on_volume(volume);
                        }
                    }
                }
            }
            TimeoutFuture::new(RECONNECT_MS).await;
        }
    });
}

/// Open the WS; on each `rows_updated` signal, RE-FETCH `GET /rows` with this client's
/// capability header (spec R6) and hand the fresh rows to `on_rows`. `launch_session`
/// messages are handed to `on_launch` instead of triggering a refetch. If it closes or
/// can't open, keep trying and catch up on rows meanwhile: launch and install progress
/// only ever arrive here, so a client that settled for polling would stop seeing them.
/// What the gaming PC says of a streamed game goes to `on_game_state`.
/// Download progress for incoming films and series goes to `on_downloads`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_live_updates<F, L, I, G, D>(
    base: String,
    caps: Vec<Capability>,
    on_rows: F,
    on_launch: L,
    on_install: I,
    on_game_state: G,
    on_downloads: D,
) where
    F: Fn(Vec<Row>) + Clone + 'static,
    L: Fn(LaunchSession) + 'static,
    I: Fn(InstallJobMsg) + 'static,
    G: Fn(GameState) + 'static,
    D: Fn(std::collections::HashMap<String, Download>) + 'static,
{
    spawn_local(async move {
        loop {
            if let Ok(mut ws) = WebSocket::open(&ws_url(&base)) {
                while let Some(Ok(msg)) = ws.next().await {
                    if let Message::Text(text) = msg {
                        if let Some(launch) = parse_launch_session(&text) {
                            on_launch(launch);
                            continue;
                        }
                        // Terminal install states arrive here and nowhere else:
                        // GET /games only carries jobs that are still running,
                        // so without this a failed install would silently
                        // restore the Install button with no explanation.
                        if let Some(job) = parse_install_job(&text) {
                            on_install(job);
                            continue;
                        }
                        if let Some(state) = parse_game_state(&text) {
                            on_game_state(state);
                            continue;
                        }
                        if let Some(downloads) = parse_downloads(&text) {
                            on_downloads(downloads);
                            continue;
                        }
                        if is_refetch_signal(&text) {
                            // The WS carries no rows; re-fetch with our own capabilities.
                            if let Ok(rows) = fetch_rows(&base, &caps).await {
                                on_rows(rows);
                            }
                        }
                    }
                }
            }
            console::warn_1(&"home-player: WebSocket closed, reconnecting".into());
            TimeoutFuture::new(RECONNECT_MS).await;
            if let Ok(rows) = fetch_rows(&base, &caps).await {
                on_rows(rows);
            }
        }
    });
}
