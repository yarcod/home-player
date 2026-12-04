use home_player_web::reporter::{report_body, resume_seconds, ticks_from_seconds, ReportContext};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn ctx() -> ReportContext {
    ReportContext {
        report_url: "http://127.0.0.1:9600/play/jellyfin/abc/report".to_string(),
        play_session_id: "ps1".to_string(),
        media_source_id: "ms9".to_string(),
        play_method: "hls".to_string(),
        runtime_ticks: 33000000000,
        from_tv: false,
    }
}

#[wasm_bindgen_test]
fn ticks_from_seconds_rounds_and_guards_invalid() {
    assert_eq!(ticks_from_seconds(12.3456), 123456000);
    assert_eq!(ticks_from_seconds(0.0), 0);
    assert_eq!(ticks_from_seconds(f64::NAN), 0);
    assert_eq!(ticks_from_seconds(-5.0), 0);
}

#[wasm_bindgen_test]
fn resume_seconds_none_when_zero_or_missing() {
    assert_eq!(resume_seconds(None), None);
    assert_eq!(resume_seconds(Some(0)), None);
    assert_eq!(resume_seconds(Some(1230000000)), Some(123.0));
}

#[wasm_bindgen_test]
fn started_body_has_session_and_position() {
    let body = report_body(&ctx(), "started", 0.0, false);
    assert_eq!(body["event"], "started");
    assert_eq!(body["position_ticks"], 0);
    assert_eq!(body["play_session_id"], "ps1");
    assert_eq!(body["media_source_id"], "ms9");
    assert_eq!(body["play_method"], "hls");
    assert_eq!(body["runtime_ticks"], 33000000000u64);
}

#[wasm_bindgen_test]
fn progress_body_carries_pause_state_and_ticks() {
    let body = report_body(&ctx(), "progress", 300.0, true);
    assert_eq!(body["event"], "progress");
    assert_eq!(body["position_ticks"], 3000000000u64);
    assert_eq!(body["is_paused"], true);
}

#[wasm_bindgen_test]
fn stopped_body_keeps_final_position() {
    let body = report_body(&ctx(), "stopped", 1500.5, false);
    assert_eq!(body["event"], "stopped");
    assert_eq!(body["position_ticks"], 15005000000u64);
}

#[wasm_bindgen_test]
fn report_body_carries_from_tv() {
    assert_eq!(report_body(&ctx(), "progress", 1.0, false)["from_tv"], false);
    let tv = ReportContext { from_tv: true, ..ctx() };
    assert_eq!(report_body(&tv, "progress", 1.0, false)["from_tv"], true);
}
