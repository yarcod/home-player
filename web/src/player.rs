use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlTrackElement, HtmlVideoElement, TextTrack, TextTrackMode};
use js_sys::Reflect;

/// True if the URL points at an HLS playlist.
pub fn is_hls(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path.to_ascii_lowercase().ends_with(".m3u8")
}

/// True if the URL is a backend playback-negotiation endpoint (/play/...),
/// which must be fetched as JSON to obtain the actual stream URL.
pub fn is_negotiation_url(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path.contains("/play/")
}

/// Build the /play request URL carrying this client's decodable codecs.
/// An explicit subtitle index opts into server-side burn-in of that stream;
/// an explicit audio index selects that track in the negotiated job.
/// `media_source_id` pins the session's source on re-negotiation — Jellyfin
/// silently ignores AudioStreamIndex without it.
pub fn negotiation_request_url(
    base: &str,
    action_url: &str,
    video_codecs: &[String],
    audio_codecs: &[String],
    subtitle_stream_index: Option<i64>,
    audio_stream_index: Option<i64>,
    media_source_id: Option<&str>,
) -> String {
    let mut url = format!(
        "{}{}?video_codecs={}&audio_codecs={}",
        base.trim_end_matches('/'),
        action_url,
        video_codecs.join(","),
        audio_codecs.join(","),
    );
    if let Some(idx) = subtitle_stream_index {
        url.push_str(&format!("&subtitle_stream_index={idx}"));
    }
    if let Some(idx) = audio_stream_index {
        url.push_str(&format!("&audio_stream_index={idx}"));
    }
    if let Some(id) = media_source_id {
        url.push_str(&format!("&media_source_id={id}"));
    }
    url
}

fn mse_supports(mime: &str) -> bool {
    web_sys::MediaSource::is_type_supported(mime)
}

/// Video codecs this webview can decode, most-preferred first. h264 is the
/// guaranteed floor: every target webview decodes it, and the backend needs a
/// non-empty list to build a device profile.
pub fn detect_video_codecs() -> Vec<String> {
    let mut codecs = Vec::new();
    // Probe Main 10 (hvc1.2.4) — most of the library is 10-bit x265, and a
    // Main-10-capable decoder handles 8-bit Main too. Claiming hevc from a
    // Main-only decoder would get 10-bit streams it can't render.
    if mse_supports("video/mp4; codecs=\"hvc1.2.4.L153.B0\"")
        || mse_supports("video/mp4; codecs=\"hev1.2.4.L153.B0\"")
    {
        codecs.push("hevc".to_string());
    }
    if mse_supports("video/mp4; codecs=\"av01.0.08M.08\"") {
        codecs.push("av1".to_string());
    }
    codecs.push("h264".to_string());
    codecs
}

/// Audio codecs this webview can decode. aac is the guaranteed floor.
pub fn detect_audio_codecs() -> Vec<String> {
    let mut codecs = vec!["aac".to_string()];
    for (name, mime) in [
        ("mp3", "audio/mp4; codecs=\"mp3\""),
        ("opus", "audio/mp4; codecs=\"opus\""),
        ("flac", "audio/mp4; codecs=\"flac\""),
        ("ac3", "audio/mp4; codecs=\"ac-3\""),
        ("eac3", "audio/mp4; codecs=\"ec-3\""),
    ] {
        if mse_supports(mime) {
            codecs.push(name.to_string());
        }
    }
    codecs
}

/// Select exactly the text track whose data-sub-index matches `active`,
/// disable the rest. The active track is Hidden, not Showing: its cues load and
/// fire `cuechange`, but the app draws them itself (SubtitleLayer). Returns
/// it. Matching by our own attribute (not TextTrack list
/// position) keeps inband tracks hls.js may add out of the equation; a
/// bitmap/burn-in index simply matches nothing and turns all text off.
pub fn apply_text_modes(video: &HtmlVideoElement, active: Option<i64>) -> Option<TextTrack> {
    let nodes = video.query_selector_all("track").ok()?;
    let mut found = None;
    for i in 0..nodes.length() {
        let Some(track_el) = nodes.item(i).and_then(|n| n.dyn_into::<HtmlTrackElement>().ok())
        else {
            continue;
        };
        let idx = track_el
            .get_attribute("data-sub-index")
            .and_then(|s| s.parse::<i64>().ok());
        let is_active = matches!((idx, active), (Some(i), Some(a)) if i == a);
        let mode = if is_active {
            TextTrackMode::Hidden
        } else {
            TextTrackMode::Disabled
        };
        if let Some(track) = track_el.track() {
            track.set_mode(mode);
            if is_active {
                found = Some(track);
            }
        }
    }
    found
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Hls)]
    pub type Hls;

    #[wasm_bindgen(static_method_of = Hls, js_name = isSupported)]
    fn is_supported() -> bool;

    #[wasm_bindgen(constructor, js_class = "Hls")]
    fn new(config: &JsValue) -> Hls;

    #[wasm_bindgen(method, js_name = loadSource)]
    fn load_source(this: &Hls, url: &str);

    #[wasm_bindgen(method, js_name = attachMedia)]
    fn attach_media(this: &Hls, video: &HtmlVideoElement);

    #[wasm_bindgen(method, js_name = destroy)]
    fn destroy(this: &Hls);
}

/// Handle to an attached media source. Must be detached on player close:
/// a dropped hls.js instance keeps fetching segments (resurrecting the
/// server transcode after we reported Stopped), and a lingering src keeps
/// the direct-play range request open.
pub enum AttachHandle {
    Direct,
    HlsJs(Hls),
}

impl AttachHandle {
    pub fn is_hls(&self) -> bool {
        matches!(self, AttachHandle::HlsJs(_))
    }

    /// `video` may already be unmounted at cleanup time; hls.js teardown
    /// doesn't need it, direct src removal is skipped without it.
    pub fn detach(&self, video: Option<&HtmlVideoElement>) {
        match self {
            AttachHandle::HlsJs(hls) => hls.destroy(),
            AttachHandle::Direct => {
                if let Some(video) = video {
                    let _ = video.remove_attribute("src");
                    video.load();
                }
            }
        }
    }
}

/// Check if the Hls global object is available.
fn hls_global_present() -> bool {
    match Reflect::get(&web_sys::window().unwrap(), &"Hls".into()) {
        Ok(hls_obj) => !hls_obj.is_undefined() && !hls_obj.is_null(),
        Err(_) => false,
    }
}

/// Attach a media source to a <video>. HLS via hls.js where needed; direct otherwise.
/// The returned handle must be detached when playback ends.
///
/// `start_at`: resume position in seconds. hls.js must get it as
/// startPosition config — it enforces its own start (0 for VOD) once the
/// first fragment loads, so a plain currentTime seek around loadedmetadata
/// races it and only sometimes survives. Direct/native playback ignores it
/// here; the caller seeks on loadedmetadata instead.
pub fn attach_source(
    video: &HtmlVideoElement,
    url: &str,
    start_at: Option<f64>,
) -> AttachHandle {
    if is_hls(url) {
        // hls.js first even where native HLS exists (Chromium with bundled
        // ffmpeg answers "maybe"): the native player treats Jellyfin's
        // growing event playlist as live and clamps early seeks, so resume
        // lands at 0 depending on timing. hls.js honors startPosition
        // deterministically.
        if hls_global_present() && Hls::is_supported() {
            let config = js_sys::Object::new();
            if let Some(secs) = start_at {
                let _ = Reflect::set(&config, &"startPosition".into(), &secs.into());
            }
            let hls = Hls::new(&config);
            hls.load_source(url);
            hls.attach_media(video);
            return AttachHandle::HlsJs(hls);
        }
        // Native HLS fallback (e.g. iOS Safari without MSE).
        if video.can_play_type("application/vnd.apple.mpegurl") != "" {
            video.set_src(url);
            return AttachHandle::Direct;
        }
    }
    video.set_src(url);
    AttachHandle::Direct
}

/// Frames dropped and displayed since the previous reading. A counter that
/// went backwards means the element restarted its count, so `now` is the delta.
pub fn dropped_since(previous: (u32, u32), now: (u32, u32)) -> (u32, u32) {
    if now.0 < previous.0 || now.1 < previous.1 {
        return now;
    }
    (now.0 - previous.0, now.1 - previous.1)
}

/// The element's (dropped, displayed) frame counters, or None when this
/// webview has no playback-quality API.
fn frame_counters(video: &HtmlVideoElement) -> Option<(u32, u32)> {
    let has_api = Reflect::get(video, &JsValue::from_str("getVideoPlaybackQuality"))
        .map(|f| f.is_function())
        .unwrap_or(false);
    if !has_api {
        return None;
    }
    let q = video.get_video_playback_quality();
    Some((q.dropped_video_frames(), q.total_video_frames().saturating_sub(q.dropped_video_frames())))
}

const STATS_INTERVAL_MS: u32 = 30_000;

/// Every 30 s while the film plays, post the dropped/displayed frame deltas
/// to the backend log. Quiet while paused or without the API; failures are
/// ignored; ends when `alive` clears.
pub fn spawn_stats_loop(base: String, video: HtmlVideoElement, alive: std::rc::Rc<std::cell::Cell<bool>>) {
    leptos::spawn_local(async move {
        let mut previous = frame_counters(&video).unwrap_or((0, 0));
        loop {
            gloo_timers::future::TimeoutFuture::new(STATS_INTERVAL_MS).await;
            if !alive.get() {
                break;
            }
            if video.paused() {
                continue;
            }
            let Some(now) = frame_counters(&video) else { continue };
            let (dropped, displayed) = dropped_since(previous, now);
            previous = now;
            let url = format!("{}/system/playback-stats", base.trim_end_matches('/'));
            if let Ok(req) = gloo_net::http::Request::post(&url)
                .json(&serde_json::json!({"dropped": dropped, "displayed": displayed}))
            {
                let _ = req.send().await;
            }
        }
    });
}
