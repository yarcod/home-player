use home_player_web::config::{capabilities_header, resolve_image_url, Capability};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn header_is_comma_separated_vocabulary() {
    let caps = [Capability::PlayVideo, Capability::Exec, Capability::Dbus, Capability::Moonlight, Capability::Details];
    assert_eq!(capabilities_header(&caps), "play_video,exec,dbus,moonlight,details");
}

#[wasm_bindgen_test]
fn header_for_browser_only_is_play_video_and_details() {
    // `details` is universally supported (spec R5), so a browser client still advertises it.
    assert_eq!(capabilities_header(&[Capability::PlayVideo, Capability::Details]), "play_video,details");
}

#[wasm_bindgen_test]
fn resolves_relative_proxy_path() {
    assert_eq!(
        resolve_image_url("http://127.0.0.1:9600", "/proxy/jellyfin/x/Images/Primary"),
        "http://127.0.0.1:9600/proxy/jellyfin/x/Images/Primary"
    );
}

#[wasm_bindgen_test]
fn maps_icon_scheme_to_backend_icon_endpoint() {
    assert_eq!(
        resolve_image_url("http://127.0.0.1:9600", "icon://firefox"),
        "http://127.0.0.1:9600/icon/firefox"
    );
}

#[wasm_bindgen_test]
fn leaves_absolute_url_untouched() {
    assert_eq!(
        resolve_image_url("http://127.0.0.1:9600", "https://cdn/x.jpg"),
        "https://cdn/x.jpg"
    );
}
