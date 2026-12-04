//! Playback state reporting to the backend /play/.../report endpoint.
//!
//! Pure helpers are unit-tested; the network/timer glue is thin and follows
//! the spawn_local + TimeoutFuture loop idiom from live.rs.

use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use leptos::{logging, spawn_local};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use web_sys::HtmlVideoElement;

const TICKS_PER_SECOND: f64 = 10_000_000.0;
const PROGRESS_INTERVAL_MS: u32 = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub struct ReportContext {
    /// Absolute URL of the backend report endpoint (already base-resolved).
    pub report_url: String,
    pub play_session_id: String,
    pub media_source_id: String,
    pub play_method: String,
    pub runtime_ticks: u64,
    /// Played on the living-room TV, which the evening lights follow. Passed
    /// in rather than read here, so the body stays a pure function.
    pub from_tv: bool,
}

/// Jellyfin ticks (100ns) from video.currentTime seconds. NaN/negative → 0.
pub fn ticks_from_seconds(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * TICKS_PER_SECOND).round() as u64
}

/// Seconds to seek to on resume; None when there is nothing to resume.
pub fn resume_seconds(resume_ticks: Option<u64>) -> Option<f64> {
    match resume_ticks {
        Some(t) if t > 0 => Some(t as f64 / TICKS_PER_SECOND),
        _ => None,
    }
}

/// Body for the backend PlaybackReport model (uniform for all events; the
/// backend maps per-event shapes for Jellyfin).
pub fn report_body(ctx: &ReportContext, event: &str, position_seconds: f64, is_paused: bool) -> Value {
    json!({
        "event": event,
        "position_ticks": ticks_from_seconds(position_seconds),
        "play_session_id": ctx.play_session_id,
        "media_source_id": ctx.media_source_id,
        "play_method": ctx.play_method,
        "is_paused": is_paused,
        "runtime_ticks": ctx.runtime_ticks,
        "from_tv": ctx.from_tv,
    })
}

/// Fire-and-forget report; failures are logged and never break playback.
pub async fn send_report(ctx: &ReportContext, event: &str, position_seconds: f64, is_paused: bool) {
    let body = report_body(ctx, event, position_seconds, is_paused);
    let result = Request::post(&ctx.report_url).json(&body);
    let sent = match result {
        Ok(req) => req.send().await.map(|_| ()).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = sent {
        logging::error!("playback report ({event}) failed: {e}");
    }
}

/// Periodic progress reports while `alive` holds. Skips sends while the
/// position is invalid (pre-metadata) so a stray 0 never clobbers a freshly
/// restored resume position.
pub fn spawn_progress_loop(ctx: Rc<ReportContext>, video: HtmlVideoElement, alive: Rc<Cell<bool>>) {
    spawn_local(async move {
        loop {
            TimeoutFuture::new(PROGRESS_INTERVAL_MS).await;
            if !alive.get() {
                break;
            }
            let position = video.current_time();
            if !position.is_finite() || position <= 0.0 {
                continue;
            }
            send_report(&ctx, "progress", position, video.paused()).await;
        }
    });
}
