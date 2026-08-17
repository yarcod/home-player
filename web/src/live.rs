use crate::api::fetch_rows;
use crate::config::Capability;
use crate::model::{InstallJobMsg, LaunchSession, Row, RowsUpdated};
use futures::StreamExt;
use gloo_net::websocket::{futures::WebSocket, Message};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen_futures::spawn_local;
use web_sys::console;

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

/// Open the WS; on each `rows_updated` signal, RE-FETCH `GET /rows` with this client's
/// capability header (spec R6) and hand the fresh rows to `on_rows`. `launch_session`
/// messages are handed to `on_launch` instead of triggering a refetch. On failure or
/// close, fall back to polling every 15s.
pub fn spawn_live_updates<F, L, I>(
    base: String,
    caps: Vec<Capability>,
    on_rows: F,
    on_launch: L,
    on_install: I,
) where
    F: Fn(Vec<Row>) + Clone + 'static,
    L: Fn(LaunchSession) + 'static,
    I: Fn(InstallJobMsg) + 'static,
{
    spawn_local(async move {
        match WebSocket::open(&ws_url(&base)) {
            Ok(mut ws) => {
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
                        if is_refetch_signal(&text) {
                            // The WS carries no rows; re-fetch with our own capabilities.
                            if let Ok(rows) = fetch_rows(&base, &caps).await {
                                on_rows(rows);
                            }
                        }
                    }
                }
                // WS closed: fall through to polling.
                console::warn_1(&"home-player: WebSocket closed, falling back to polling".into());
                poll_loop(base, caps, on_rows).await;
            }
            Err(_) => {
                console::warn_1(&"home-player: WebSocket unavailable, falling back to polling".into());
                poll_loop(base, caps, on_rows).await;
            }
        }
    });
}

async fn poll_loop<F>(base: String, caps: Vec<Capability>, on_rows: F)
where
    F: Fn(Vec<Row>) + 'static,
{
    loop {
        TimeoutFuture::new(15_000).await;
        if let Ok(rows) = fetch_rows(&base, &caps).await {
            on_rows(rows);
        }
    }
}
