use home_player_web::api::build_request_headers;
use home_player_web::config::Capability;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn header_name_and_value_are_correct() {
    let (name, value) = build_request_headers(&[Capability::PlayVideo, Capability::Exec]);
    assert_eq!(name, "X-Client-Capabilities");
    assert_eq!(value, "play_video,exec");
}
