use home_player_web::player_fmt::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn span(text: &str, italic: bool) -> CueSpan {
    CueSpan { text: text.to_string(), italic }
}

#[wasm_bindgen_test]
fn clock_formats_elapsed_time() {
    assert_eq!(format_clock(5560.0).as_deref(), Some("1:32:40"));
    assert_eq!(format_clock(245.0).as_deref(), Some("4:05"));
    assert_eq!(format_clock(7.4).as_deref(), Some("0:07"));
    assert_eq!(format_clock(f64::NAN), None);
    assert_eq!(format_clock(-1.0), None);
}

#[wasm_bindgen_test]
fn remaining_rounds_up_and_needs_a_duration() {
    assert_eq!(format_remaining(5560.0, 10691.0).as_deref(), Some("\u{2212}1:25:31"));
    assert_eq!(format_remaining(10.0, 10.2).as_deref(), Some("\u{2212}0:01"));
    assert_eq!(format_remaining(10.0, f64::INFINITY), None);
    assert_eq!(format_remaining(10.0, f64::NAN), None);
    assert_eq!(format_remaining(10.0, 0.0), None);
}

#[wasm_bindgen_test]
fn ends_at_wraps_past_midnight() {
    assert_eq!(ends_at(20.0 * 60.0 + 49.0, 5131.0).as_deref(), Some("22:14"));
    assert_eq!(ends_at(23.0 * 60.0 + 30.0, 3600.0).as_deref(), Some("00:30"));
    assert_eq!(ends_at(600.0, f64::NAN), None);
}

#[wasm_bindgen_test]
fn now_is_a_minute_of_the_day() {
    let m = now_minutes_of_day();
    assert!((0.0..1440.0).contains(&m));
}

#[wasm_bindgen_test]
fn cues_split_lines_and_clean_markup() {
    assert_eq!(cue_lines("Hello\nworld"), vec![vec![span("Hello", false)], vec![span("world", false)]]);
    assert_eq!(cue_lines("<i>Run</i>, Frodo"), vec![vec![span("Run", true), span(", Frodo", false)]]);
    assert_eq!(cue_lines("<v Gandalf>Fly, you fools &amp; go"), vec![vec![span("Fly, you fools & go", false)]]);
    assert_eq!(cue_lines("<c.yellow>Gold</c> <b>bold</b>"), vec![vec![span("Gold bold", false)]]);
}

#[wasm_bindgen_test]
fn seek_delta_reads_as_a_signed_change() {
    assert_eq!(format_seek_delta(10.0), "+10 s");
    assert_eq!(format_seek_delta(-10.0), "\u{2212}10 s");
    assert_eq!(format_seek_delta(30.0), "+30 s");
    assert_eq!(format_seek_delta(80.0), "+1 min 20 s");
    assert_eq!(format_seek_delta(120.0), "+2 min");
    assert_eq!(format_seek_delta(-125.4), "\u{2212}2 min 5 s");
    assert_eq!(format_seek_delta(0.0), "0 s");
    assert_eq!(format_seek_delta(0.4), "0 s");
}
