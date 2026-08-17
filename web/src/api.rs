use crate::config::{capabilities_header, Capability};
use crate::model::Row;
use gloo_net::http::Request;
use serde::Deserialize;
use serde_json::json;

pub const CAP_HEADER: &str = "X-Client-Capabilities";

/// Session context for playback reporting, negotiated by the backend.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlaySession {
    pub play_session_id: String,
    pub media_source_id: String,
    pub runtime_ticks: Option<u64>,
    pub resume_ticks: Option<u64>,
    pub report_url: String,
}

/// One subtitle stream of the negotiated media source. Text tracks carry a
/// delivery URL for <track> side-loading; bitmap tracks (url: None) can only
/// be burned in server-side via re-negotiation.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SubtitleTrack {
    pub index: i64,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub is_text: bool,
    pub url: Option<String>,
}

/// One audio stream of the negotiated media source. Switching tracks means
/// re-negotiating with an explicit audio_stream_index.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AudioTrack {
    pub index: i64,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<i64>,
    pub codec: Option<String>,
}

/// Backend /play response: the negotiated stream URL for this client.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PlayResolution {
    pub url: String,
    pub play_method: String,
    #[serde(default)]
    pub session: Option<PlaySession>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrack>,
    #[serde(default)]
    pub audio_tracks: Vec<AudioTrack>,
    /// The audio stream the negotiated job actually plays.
    #[serde(default)]
    pub audio_stream_index: Option<i64>,
}

/// Negotiate playback: GET the /play request URL (built with this client's
/// codecs) and return the resolved stream target.
pub async fn negotiate_play(request_url: &str) -> Result<PlayResolution, String> {
    let resp = Request::get(request_url)
        .send()
        .await
        .map_err(|e| format!("fetch {request_url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{request_url} returned {}", resp.status()));
    }
    resp.json::<PlayResolution>()
        .await
        .map_err(|e| format!("decode play resolution: {e}"))
}

/// Returns (header_name, header_value) for the capability set.
pub fn build_request_headers(caps: &[Capability]) -> (&'static str, String) {
    (CAP_HEADER, capabilities_header(caps))
}

pub async fn fetch_rows(base: &str, caps: &[Capability]) -> Result<Vec<Row>, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows", base.trim_end_matches('/'));
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows returned {}", resp.status()));
    }
    resp.json::<Vec<Row>>().await.map_err(|e| format!("decode /rows: {e}"))
}

pub async fn fetch_row(base: &str, id: &str, caps: &[Capability]) -> Result<Row, String> {
    let (name, value) = build_request_headers(caps);
    let url = format!("{}/rows/{}", base.trim_end_matches('/'), id);
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /rows/{id} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/rows/{id} returned {}", resp.status()));
    }
    resp.json::<Row>().await.map_err(|e| format!("decode /rows/{id}: {e}"))
}

/// Response body of `GET /games/{id}/gpu-profile`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct GpuProfileResponse {
    profile: Option<String>,
}

/// Kick off a game launch (spec: GPU orchestration). `profile` overrides any
/// server-stored/per-item default for this one launch.
pub async fn launch_game(base: &str, item_id: &str, profile: Option<&str>) -> Result<(), String> {
    let url = format!("{}/games/{}/launch", base.trim_end_matches('/'), item_id);
    let body = json!({ "profile": profile });
    let req = Request::post(&url).json(&body).map_err(|e| e.to_string())?;
    let resp = req.send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Confirm preempting a blocking session so the pending launch can proceed.
pub async fn launch_confirm(base: &str, item_id: &str) -> Result<(), String> {
    let url = format!(
        "{}/games/{}/launch/confirm-preempt",
        base.trim_end_matches('/'),
        item_id
    );
    let resp = Request::post(&url)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Cancel a pending or in-flight launch.
pub async fn launch_cancel(base: &str, item_id: &str) -> Result<(), String> {
    let url = format!("{}/games/{}/launch/cancel", base.trim_end_matches('/'), item_id);
    let resp = Request::post(&url)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Fetch the server-stored GPU profile override for a game, if any.
pub async fn get_gpu_profile(base: &str, item_id: &str) -> Result<Option<String>, String> {
    let url = format!("{}/games/{}/gpu-profile", base.trim_end_matches('/'), item_id);
    let resp = Request::get(&url)
        .send()
        .await
        .map_err(|e| format!("GET {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    resp.json::<GpuProfileResponse>()
        .await
        .map(|r| r.profile)
        .map_err(|e| format!("decode {url}: {e}"))
}

/// Set the server-stored GPU profile override for a game (backend requires a concrete
/// profile name here; there is no "clear" — unset happens via the per-item metadata path).
pub async fn put_gpu_profile(base: &str, item_id: &str, profile: &str) -> Result<(), String> {
    let url = format!("{}/games/{}/gpu-profile", base.trim_end_matches('/'), item_id);
    let body = json!({ "profile": profile });
    let req = Request::put(&url).json(&body).map_err(|e| e.to_string())?;
    let resp = req.send().await.map_err(|e| format!("PUT {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}
