use wasm_bindgen::prelude::*;
use web_sys::HtmlVideoElement;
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
pub fn negotiation_request_url(
    base: &str,
    action_url: &str,
    video_codecs: &[String],
    audio_codecs: &[String],
) -> String {
    format!(
        "{}{}?video_codecs={}&audio_codecs={}",
        base.trim_end_matches('/'),
        action_url,
        video_codecs.join(","),
        audio_codecs.join(","),
    )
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

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Hls)]
    pub type Hls;

    #[wasm_bindgen(static_method_of = Hls, js_name = isSupported)]
    fn is_supported() -> bool;

    #[wasm_bindgen(constructor, js_class = "Hls")]
    fn new() -> Hls;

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
pub fn attach_source(video: &HtmlVideoElement, url: &str) -> AttachHandle {
    if is_hls(url) {
        // Native HLS (WebKit/Safari) plays .m3u8 directly.
        if video.can_play_type("application/vnd.apple.mpegurl") != "" {
            video.set_src(url);
            return AttachHandle::Direct;
        }
        // Only attempt hls.js if the Hls global is present and supported.
        if hls_global_present() && Hls::is_supported() {
            let hls = Hls::new();
            hls.load_source(url);
            hls.attach_media(video);
            return AttachHandle::HlsJs(hls);
        }
    }
    video.set_src(url);
    AttachHandle::Direct
}
