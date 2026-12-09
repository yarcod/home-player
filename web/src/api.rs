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
    /// The video stream's real frame rate, when the server knows it.
    #[serde(default)]
    pub frame_rate: Option<f64>,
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
pub async fn launch_game(
    base: &str,
    item_id: &str,
    profile: Option<&str>,
    replace: bool,
) -> Result<(), LaunchError> {
    let url = format!("{}/games/{}/launch", base.trim_end_matches('/'), item_id);
    post_launch(&url, json!({ "profile": profile, "replace": replace })).await
}

/// Open a store's own client (`steam`, `epic`), the same way as a game.
pub async fn launch_store(base: &str, source: &str, replace: bool) -> Result<(), LaunchError> {
    let url = format!("{}/stores/{}/launch", base.trim_end_matches('/'), source);
    post_launch(&url, json!({ "replace": replace })).await
}

async fn post_launch(url: &str, body: serde_json::Value) -> Result<(), LaunchError> {
    let req = Request::post(url)
        .json(&body)
        .map_err(|e| LaunchError::Other(e.to_string()))?;
    let resp = req
        .send()
        .await
        .map_err(|e| LaunchError::Other(format!("POST {url} failed: {e}")))?;
    if resp.ok() {
        return Ok(());
    }
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    Err(parse_launch_error(status, &text))
}

/// Why a launch didn't start.
#[derive(Debug, Clone, PartialEq)]
pub enum LaunchError {
    /// Something else holds the stream. Moonlight would hang rather than say so.
    AppRunning { item_id: Option<String>, title: Option<String> },
    Other(String),
}

pub fn parse_launch_error(status: u16, body: &str) -> LaunchError {
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("detail").cloned());
    let field = |key: &str| {
        detail.as_ref().and_then(|d| d.get(key)).and_then(|v| v.as_str()).map(str::to_string)
    };
    let code = field("code");
    if code.as_deref() == Some("app_running") {
        return LaunchError::AppRunning {
            item_id: field("running_item_id"),
            title: field("running_title"),
        };
    }
    let text = field("message").or_else(|| detail.as_ref().and_then(|d| d.as_str()).map(str::to_string));
    let text = text.unwrap_or_else(|| crate::i18n::t::error_server_status(status));
    LaunchError::Other(crate::i18n::error(code.as_deref(), &text))
}

/// Store clients the gaming VM has, as `(source, title)`.
pub async fn fetch_stores(base: &str) -> Result<Vec<(String, String)>, String> {
    #[derive(serde::Deserialize)]
    struct Store {
        source: String,
        title: String,
    }
    let url = format!("{}/stores", base.trim_end_matches('/'));
    let resp = Request::get(&url).send().await.map_err(|e| e.to_string())?;
    let stores: Vec<Store> = resp.json().await.map_err(|e| e.to_string())?;
    Ok(stores.into_iter().map(|s| (s.source, s.title)).collect())
}

/// The language the backend is set to.
pub async fn fetch_settings(base: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Settings {
        language: String,
    }
    let url = format!("{}/settings", base.trim_end_matches('/'));
    let resp = Request::get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    let settings: Settings = resp.json().await.map_err(|e| e.to_string())?;
    Ok(settings.language)
}

/// Set the language for every client; the backend tells them all.
pub async fn put_language(base: &str, tag: &str) -> Result<(), String> {
    let url = format!("{}/settings", base.trim_end_matches('/'));
    let req = Request::put(&url).json(&json!({ "language": tag })).map_err(|e| e.to_string())?;
    let resp = req.send().await.map_err(|e| format!("PUT {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Where a played arrival send-off gets reported.
pub fn celebrated_url(base: &str) -> String {
    format!("{}/upcoming/celebrated", base.trim_end_matches('/'))
}

/// Report that an arrival's send-off has played, retiring the title.
///
/// Best-effort by design: a failure means the row says goodbye once more on
/// the next load, which is a far smaller harm than a card that hangs around
/// mid-animation because the report did not land.
pub async fn mark_celebrated(base: &str, key: &str) -> Result<(), String> {
    let url = celebrated_url(base);
    let body = json!({ "id": key });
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

/// Mark an item watched or unwatched. The backend then refreshes the rows.
pub async fn set_played(base: &str, item_id: &str, played: bool) -> Result<(), String> {
    let url = format!("{}/items/{}/played", base.trim_end_matches('/'), item_id);
    let req = if played { Request::post(&url) } else { Request::delete(&url) };
    send_ok(&url, req).await
}

/// Drop an item's resume point, which takes it out of Continue Watching.
pub async fn reset_resume(base: &str, item_id: &str) -> Result<(), String> {
    let url = format!("{}/items/{}/resume/reset", base.trim_end_matches('/'), item_id);
    send_ok(&url, Request::post(&url)).await
}

async fn send_ok(url: &str, req: gloo_net::http::RequestBuilder) -> Result<(), String> {
    let resp = req.send().await.map_err(|e| format!("{url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Leave a game's page: the backend keeps a granted claim (and the waking PC)
/// for a while, and cancels anything earlier.
pub async fn launch_leave(base: &str, item_id: &str) -> Result<(), String> {
    let url = format!("{}/games/{}/launch/leave", base.trim_end_matches('/'), item_id);
    let resp = Request::post(&url)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Quit what runs on the gaming PC, as the in-game menu's "Quit game".
pub async fn close_game_app(base: &str) -> Result<(), String> {
    let url = format!("{}/gaming/close", base.trim_end_matches('/'));
    send_ok(&url, Request::post(&url)).await
}

/// A store's library on the gaming PC, as `/stores` names it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StoreRef {
    pub source: String,
    pub title: String,
}

/// What this box streams, from `GET /gaming/stream`: for the in-game menu to
/// name, and the library its game came from, if quitting can go back there.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Streamed {
    pub item_id: Option<String>,
    pub title: Option<String>,
    pub store: Option<StoreRef>,
}

pub async fn fetch_streamed(base: &str) -> Result<Streamed, String> {
    let url = format!("{}/gaming/stream", base.trim_end_matches('/'));
    let resp = Request::get(&url).send().await.map_err(|e| format!("GET {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    resp.json().await.map_err(|e| format!("decode {url}: {e}"))
}

/// Claim the GPU and wake the gaming PC for a game without streaming it.
pub async fn prepare_game(base: &str, item_id: &str) -> Result<(), LaunchError> {
    let url = format!("{}/games/{}/prepare", base.trim_end_matches('/'), item_id);
    post_launch(&url, json!({})).await
}

/// Tell the backend this box's Moonlight is streaming, so the TV counts as in
/// use. Not on launch: a game's page starts one only to wake the PC.
/// `from_tv` says the stream is on the living-room screen, which the evening
/// lights follow; a browser elsewhere streaming must not dim the room.
pub async fn report_stream_started(base: &str, from_tv: bool) -> Result<(), String> {
    let url = format!("{}/system/stream-started", base.trim_end_matches('/'));
    post_json_ok(&url, json!({ "from_tv": from_tv })).await
}

/// Tell the backend this box's Moonlight has exited, so a game left running on
/// the VM no longer counts as someone using the TV.
pub async fn report_stream_ended(base: &str, from_tv: bool) -> Result<(), String> {
    let url = format!("{}/system/stream-ended", base.trim_end_matches('/'));
    post_json_ok(&url, json!({ "from_tv": from_tv })).await
}

async fn post_json_ok(url: &str, body: serde_json::Value) -> Result<(), String> {
    let req = Request::post(url).json(&body).map_err(|e| e.to_string())?;
    let resp = req.send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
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

/// One page of the owned game catalogue.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Catalogue {
    /// Size of the whole filtered set, not of this page — the browse grid
    /// needs it to know whether another page exists.
    pub total: usize,
    pub items: Vec<crate::model::Item>,
    /// Where each letter starts in the whole filtered set. Absent from lists
    /// that aren't alphabetical, which then simply get no A–Z rail.
    #[serde(default)]
    pub letters: crate::components::alpha_rail::Letters,
    /// Every genre in the whole list, which a filter doesn't narrow. Movies and
    /// series only.
    #[serde(default)]
    pub genres: Vec<String>,
}

/// One season of a series, in viewing order.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Season {
    pub number: i32,
    pub title: String,
    /// Home Player made the title up (Season N, Specials), so it may be said
    /// in the user's language.
    #[serde(default)]
    pub title_generated: bool,
    pub episodes: Vec<crate::model::Item>,
}

/// A series with all its episodes, for the seasons screen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SeriesDetail {
    pub series: crate::model::Item,
    pub seasons: Vec<Season>,
    /// The episode to carry on with, as an item id.
    #[serde(default)]
    pub next_up: Option<String>,
}

/// Percent-encode a query value. Only the characters that would actually
/// break a query string; a full URL encoder would be more machinery than
/// this one call needs.
fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn catalogue_url(
    base: &str,
    source: Option<&str>,
    q: Option<&str>,
    installed: bool,
    limit: usize,
    offset: usize,
) -> String {
    let mut url = format!(
        "{}/catalogue?limit={}&offset={}",
        base.trim_end_matches('/'),
        limit,
        offset
    );
    if let Some(s) = source.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&source={}", encode_query(s)));
    }
    if let Some(query) = q.filter(|s| !s.is_empty()) {
        url.push_str(&format!("&q={}", encode_query(query)));
    }
    if installed {
        url.push_str("&installed=true");
    }
    url
}

pub fn library_url(base: &str, kind: &str, genre: Option<&str>, limit: usize, offset: usize) -> String {
    let mut url = format!(
        "{}/library?kind={}&limit={}&offset={}",
        base.trim_end_matches('/'),
        encode_query(kind),
        limit,
        offset
    );
    if let Some(g) = genre.filter(|g| !g.is_empty()) {
        url.push_str(&format!("&genre={}", encode_query(g)));
    }
    url
}

pub fn series_url(base: &str, series_id: &str) -> String {
    format!("{}/series/{}", base.trim_end_matches('/'), encode_query(series_id))
}

pub fn install_url(base: &str, item_id: &str) -> String {
    format!("{}/games/{}/install", base.trim_end_matches('/'), item_id)
}

pub fn cancel_install_url(base: &str, item_id: &str, job_id: &str) -> String {
    format!(
        "{}/games/{}/install/{}",
        base.trim_end_matches('/'),
        item_id,
        job_id
    )
}

pub fn requests_url(base: &str, media: &str, limit: usize, offset: usize) -> String {
    format!(
        "{}/requests?media={}&limit={}&offset={}",
        base.trim_end_matches('/'),
        encode_query(media),
        limit,
        offset
    )
}

/// Requested-but-unapproved titles, held back from the upcoming row.
/// Shares `Catalogue`'s shape so the browse grid can render either.
pub async fn fetch_requests(
    base: &str,
    caps: &[Capability],
    media: &str,
    limit: usize,
    offset: usize,
) -> Result<Catalogue, String> {
    let (name, value) = build_request_headers(caps);
    let url = requests_url(base, media, limit, offset);
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /requests failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/requests returned {}", resp.status()));
    }
    resp.json::<Catalogue>()
        .await
        .map_err(|e| format!("decode /requests: {e}"))
}

pub async fn fetch_catalogue(
    base: &str,
    caps: &[Capability],
    source: Option<&str>,
    q: Option<&str>,
    installed: bool,
    limit: usize,
    offset: usize,
) -> Result<Catalogue, String> {
    let (name, value) = build_request_headers(caps);
    let url = catalogue_url(base, source, q, installed, limit, offset);
    let resp = Request::get(&url)
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /catalogue failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/catalogue returned {}", resp.status()));
    }
    resp.json::<Catalogue>()
        .await
        .map_err(|e| format!("decode /catalogue: {e}"))
}

/// Queue an install. The backend's error detail is surfaced verbatim: it
/// carries game-sync's own explanation, which is the actionable one.
pub async fn fetch_library(
    base: &str,
    caps: &[Capability],
    kind: &str,
    genre: Option<&str>,
    limit: usize,
    offset: usize,
) -> Result<Catalogue, String> {
    let (name, value) = build_request_headers(caps);
    let resp = Request::get(&library_url(base, kind, genre, limit, offset))
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /library failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/library returned {}", resp.status()));
    }
    resp.json::<Catalogue>().await.map_err(|e| format!("decode /library: {e}"))
}

pub async fn fetch_series(
    base: &str,
    caps: &[Capability],
    series_id: &str,
) -> Result<SeriesDetail, String> {
    let (name, value) = build_request_headers(caps);
    let resp = Request::get(&series_url(base, series_id))
        .header(name, &value)
        .send()
        .await
        .map_err(|e| format!("fetch /series failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/series returned {}", resp.status()));
    }
    resp.json::<SeriesDetail>().await.map_err(|e| format!("decode /series: {e}"))
}

pub async fn start_install(base: &str, item_id: &str) -> Result<String, String> {
    let url = install_url(base, item_id);
    let resp = Request::post(&url)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(match parse_launch_error(status, &body) {
            LaunchError::Other(text) => text,
            LaunchError::AppRunning { .. } => crate::i18n::t::error_server_status(status),
        });
    }
    #[derive(Deserialize)]
    struct Started {
        job_id: String,
    }
    resp.json::<Started>()
        .await
        .map(|s| s.job_id)
        .map_err(|e| format!("decode install response: {e}"))
}

pub async fn cancel_install(base: &str, item_id: &str, job_id: &str) -> Result<(), String> {
    let url = cancel_install_url(base, item_id, job_id);
    let resp = Request::delete(&url)
        .send()
        .await
        .map_err(|e| format!("DELETE {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Ask the backend to re-poll its providers now.
///
/// The backend debounces, so calling this from several triggers at once is
/// cheap and needs no coordination on this side.
pub async fn refresh(base: &str) -> Result<(), String> {
    let url = format!("{}/refresh", base.trim_end_matches('/'));
    let resp = Request::post(&url)
        .send()
        .await
        .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

// --- Home Assistant -------------------------------------------------------------

fn ha_url(base: &str, path: &str) -> String {
    format!("{}/home-assistant{path}", base.trim_end_matches('/'))
}

/// What `/system/update-status` says: a line to show, or nothing.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct UpdateStatus {
    pub notice: Option<Notice>,
}

/// An update notice: a code to translate, and the backend's English as a fallback.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Notice {
    pub code: String,
    pub message: String,
}

pub async fn fetch_update_status(base: &str) -> Result<UpdateStatus, String> {
    let url = format!("{}/system/update-status", base.trim_end_matches('/'));
    let resp = Request::get(&url).send().await.map_err(|e| format!("GET {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

async fn ha_post(url: String, body: Option<serde_json::Value>) -> Result<(), String> {
    let req = Request::post(&url);
    let resp = match body {
        Some(body) => req.json(&body).map_err(|e| e.to_string())?.send().await,
        None => req.send().await,
    }
    .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Step the receiver's volume: "up", "down" or "mute".
pub async fn receiver_volume(base: &str, step: &str) -> Result<(), String> {
    ha_post(ha_url(base, "/receiver/volume"), Some(json!({ "step": step }))).await
}

/// Yes to going louder than the safe limit: lifts it and takes one step up.
pub async fn receiver_volume_unlock(base: &str) -> Result<(), String> {
    ha_post(ha_url(base, "/receiver/volume/unlock"), None).await
}

/// Turn the TV "on" or "off".
pub async fn tv_power(base: &str, action: &str) -> Result<(), String> {
    ha_post(ha_url(base, &format!("/tv/{action}")), None).await
}

// --- Home (moods, house, rooms, evening lights) ----------------------------------

/// A light, switch, lock or media device, as the backend's `Device` has it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HomeDevice {
    /// Home Assistant's id, e.g. `light.kok_kok`.
    pub id: String,
    pub name: String,
    /// "light", "switch", "lock", "media" or "other".
    pub kind: String,
    /// On or off; for a lock, true is unlocked.
    pub on: Option<bool>,
    /// Brightness 0–100, lights only.
    pub level: Option<u8>,
    pub reachable: bool,
    /// A whole room's light group.
    pub group: bool,
    /// The raw word, for states with no on/off ("jammed").
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HomeRoom {
    pub id: String,
    pub name: String,
    pub devices: Vec<HomeDevice>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HomeMood {
    pub id: String,
    pub name: String,
    /// A Home Player glyph key; older backends send none.
    #[serde(default)]
    pub icon: String,
}

/// Where the evening lights stand: whether they follow the film tonight.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct EveningStatus {
    pub in_window: bool,
    pub following: bool,
    /// "HH:MM".
    pub start: String,
    pub end: String,
    /// The rules' current run, e.g. "idle" or "dimmed".
    pub run: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HomeStatus {
    pub configured: bool,
    pub moods: Vec<HomeMood>,
    pub house: Vec<HomeDevice>,
    pub rooms: Vec<HomeRoom>,
    pub evening: Option<EveningStatus>,
}

fn home_url(base: &str, path: &str) -> String {
    format!("{}/home{path}", base.trim_end_matches('/'))
}

async fn home_post<T: serde::de::DeserializeOwned>(url: String, body: Option<serde_json::Value>) -> Result<T, String> {
    let req = Request::post(&url);
    let resp = match body {
        Some(body) => req.json(&body).map_err(|e| e.to_string())?.send().await,
        None => req.send().await,
    }
    .map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    resp.json().await.map_err(|e| format!("decode {url}: {e}"))
}

pub async fn fetch_home(base: &str) -> Result<HomeStatus, String> {
    let url = home_url(base, "");
    let resp = Request::get(&url).send().await.map_err(|e| format!("GET {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    resp.json().await.map_err(|e| format!("decode {url}: {e}"))
}

/// The obvious thing for a device (toggle a light, power a receiver), and the
/// device as it is now. Not for a lock: the backend refuses.
pub async fn activate_device(base: &str, id: &str) -> Result<HomeDevice, String> {
    home_post(home_url(base, &format!("/devices/{id}/activate")), None).await
}

pub async fn set_device_level(base: &str, id: &str, pct: u8) -> Result<HomeDevice, String> {
    home_post(home_url(base, &format!("/devices/{id}/level")), Some(json!({ "pct": pct.min(100) }))).await
}

pub async fn lock_device(base: &str, id: &str) -> Result<HomeDevice, String> {
    home_post(home_url(base, &format!("/devices/{id}/lock")), None).await
}

/// Only after someone said yes on screen. The backend wants the explicit flag
/// in a JSON body, so nothing opens the door by accident.
pub async fn unlock_device(base: &str, id: &str) -> Result<HomeDevice, String> {
    home_post(home_url(base, &format!("/devices/{id}/unlock")), Some(json!({ "confirmed": true }))).await
}

pub async fn run_mood(base: &str, id: &str) -> Result<(), String> {
    let url = home_url(base, &format!("/moods/{id}/run"));
    send_ok(&url, Request::post(&url)).await
}

/// Whether the evening lights follow the film tonight.
pub async fn set_following(base: &str, on: bool) -> Result<EveningStatus, String> {
    home_post(home_url(base, "/evening"), Some(json!({ "following": on }))).await
}

/// Lights out for the night.
pub async fn goodnight(base: &str) -> Result<(), String> {
    let url = home_url(base, "/goodnight");
    send_ok(&url, Request::post(&url)).await
}

/// The box is about to sleep: the evening run ends where it stands.
pub async fn evening_sleeping(base: &str) -> Result<(), String> {
    let url = home_url(base, "/evening/sleeping");
    send_ok(&url, Request::post(&url)).await
}

/// `GET /search/local` or `/search/wishes` for `q`, URL-encoded.
pub fn search_url(base: &str, which: &str, q: &str) -> String {
    format!("{}/search/{which}?q={}", base.trim_end_matches('/'), encode_query(q))
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct LocalResults {
    #[serde(default)]
    items: Vec<crate::model::Item>,
}

/// What Seerr has for a search: titles that can be wished for, and whether
/// Seerr answered at all.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct WishResults {
    #[serde(default)]
    pub items: Vec<crate::model::Item>,
    #[serde(default)]
    pub unavailable: bool,
}

async fn search_get<T: serde::de::DeserializeOwned>(
    base: &str,
    which: &str,
    q: &str,
    caps: &[Capability],
    signal: &web_sys::AbortSignal,
) -> Result<T, String> {
    let (name, value) = build_request_headers(caps);
    let resp = Request::get(&search_url(base, which, q))
        .header(name, &value)
        .abort_signal(Some(signal))
        .send()
        .await
        .map_err(|e| format!("fetch /search/{which} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("/search/{which} returned {}", resp.status()));
    }
    resp.json::<T>().await.map_err(|e| format!("decode /search/{which}: {e}"))
}

/// Films, series, games and apps already here that match `q`.
pub async fn search_local(
    base: &str,
    q: &str,
    caps: &[Capability],
    signal: &web_sys::AbortSignal,
) -> Result<Vec<crate::model::Item>, String> {
    search_get::<LocalResults>(base, "local", q, caps, signal).await.map(|r| r.items)
}

/// Titles that match `q` and could be wished for.
pub async fn search_wishes(
    base: &str,
    q: &str,
    caps: &[Capability],
    signal: &web_sys::AbortSignal,
) -> Result<WishResults, String> {
    search_get::<WishResults>(base, "wishes", q, caps, signal).await
}

/// Wish for a title. Seerr files it as the household's wish account, so an
/// adult still has to approve it. The request's id on success.
pub async fn post_wish(base: &str, media_type: &str, tmdb_id: i64) -> Result<i64, String> {
    let url = format!("{}/wishes", base.trim_end_matches('/'));
    let body = json!({ "media_type": media_type, "tmdb_id": tmdb_id });
    let req = Request::post(&url).json(&body).map_err(|e| e.to_string())?;
    let resp = req.send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    #[derive(Deserialize)]
    struct Wished {
        request_id: i64,
    }
    resp.json::<Wished>()
        .await
        .map(|w| w.request_id)
        .map_err(|e| format!("decode wish response: {e}"))
}

/// What `/voice/start` answers when the backend has no `voice` configured.
pub const VOICE_NOT_CONFIGURED: &str = "voice not configured";

/// Start listening on the remote's microphone. A second start restarts it.
/// `Err(VOICE_NOT_CONFIGURED)` means there is no voice here at all, as
/// opposed to a microphone that failed.
pub async fn voice_start(base: &str) -> Result<(), String> {
    let url = format!("{}/voice/start", base.trim_end_matches('/'));
    let resp = Request::post(&url).send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        if resp.status() == 503 && resp.text().await.is_ok_and(|t| t.contains(VOICE_NOT_CONFIGURED)) {
            return Err(VOICE_NOT_CONFIGURED.to_string());
        }
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Wait until the recording has ended by itself (silence after speech, no
/// speech, or the backend's cap).
pub async fn voice_wait(base: &str) -> Result<(), String> {
    post_empty(base, "voice/wait").await
}

/// End the recording now, keeping what it heard.
pub async fn voice_finish(base: &str) -> Result<(), String> {
    post_empty(base, "voice/finish").await
}

async fn post_empty(base: &str, path: &str) -> Result<(), String> {
    let url = format!("{}/{path}", base.trim_end_matches('/'));
    let resp = Request::post(&url).send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    Ok(())
}

/// Stop listening and get what was said ("" when nothing was heard).
pub async fn voice_stop(base: &str) -> Result<String, String> {
    let url = format!("{}/voice/stop", base.trim_end_matches('/'));
    let resp = Request::post(&url).send().await.map_err(|e| format!("POST {url} failed: {e}"))?;
    if !resp.ok() {
        return Err(format!("{url} returned {}", resp.status()));
    }
    #[derive(Deserialize)]
    struct Heard {
        text: String,
    }
    resp.json::<Heard>().await.map(|h| h.text).map_err(|e| format!("decode voice text: {e}"))
}
