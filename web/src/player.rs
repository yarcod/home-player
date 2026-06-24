use wasm_bindgen::prelude::*;
use web_sys::HtmlVideoElement;
use js_sys::Reflect;

/// True if the URL points at an HLS playlist.
pub fn is_hls(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path.to_ascii_lowercase().ends_with(".m3u8")
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = Hls)]
    type Hls;

    #[wasm_bindgen(static_method_of = Hls, js_name = isSupported)]
    fn is_supported() -> bool;

    #[wasm_bindgen(constructor, js_class = "Hls")]
    fn new() -> Hls;

    #[wasm_bindgen(method, js_name = loadSource)]
    fn load_source(this: &Hls, url: &str);

    #[wasm_bindgen(method, js_name = attachMedia)]
    fn attach_media(this: &Hls, video: &HtmlVideoElement);
}

/// Check if the Hls global object is available.
fn hls_global_present() -> bool {
    match Reflect::get(&web_sys::window().unwrap(), &"Hls".into()) {
        Ok(hls_obj) => !hls_obj.is_undefined() && !hls_obj.is_null(),
        Err(_) => false,
    }
}

/// Attach a media source to a <video>. HLS via hls.js where needed; direct otherwise.
pub fn attach_source(video: &HtmlVideoElement, url: &str) {
    if is_hls(url) {
        // Native HLS (WebKit/Safari) plays .m3u8 directly.
        if video.can_play_type("application/vnd.apple.mpegurl") != "" {
            video.set_src(url);
            return;
        }
        // Only attempt hls.js if the Hls global is present and supported.
        if hls_global_present() && Hls::is_supported() {
            let hls = Hls::new();
            hls.load_source(url);
            hls.attach_media(video);
            return;
        }
    }
    video.set_src(url);
}
