use home_player_web::transition::{timeout_ms, Effect, Event, Kind, Phase, Transition};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn pressed() -> Transition {
    let mut t = Transition::idle();
    t.step(Event::Pressed(Kind::Film));
    t
}

fn holding() -> Transition {
    let mut t = pressed();
    t.step(Event::LiftDone);
    t
}

fn committing() -> Transition {
    let mut t = holding();
    t.step(Event::Ready);
    t
}

#[wasm_bindgen_test]
fn pressed_starts_load_and_lift_together() {
    let mut t = Transition::idle();
    let fx = t.step(Event::Pressed(Kind::Film));
    assert_eq!(fx, vec![Effect::StartLoad, Effect::StartLift]);
    assert_eq!(t.phase, Phase::Lifting);
    assert_eq!(t.kind, Kind::Film);
}

#[wasm_bindgen_test]
fn pressed_while_not_idle_is_ignored() {
    let mut t = pressed();
    assert_eq!(t.step(Event::Pressed(Kind::Game)), vec![]);
    assert_eq!(t.kind, Kind::Film);
    assert_eq!(t.phase, Phase::Lifting);
}

#[wasm_bindgen_test]
fn ready_before_lift_done_skips_hold() {
    let mut t = pressed();
    assert_eq!(t.step(Event::Ready), vec![]);
    assert_eq!(t.phase, Phase::Lifting);
    assert_eq!(t.step(Event::LiftDone), vec![Effect::StartCommit]);
    assert_eq!(t.phase, Phase::Committing);
}

#[wasm_bindgen_test]
fn lift_done_before_ready_holds() {
    let mut t = pressed();
    assert_eq!(t.step(Event::LiftDone), vec![Effect::ShowWaiting]);
    assert_eq!(t.phase, Phase::Holding);
    assert_eq!(t.step(Event::Ready), vec![Effect::StartCommit]);
    assert_eq!(t.phase, Phase::Committing);
}

#[wasm_bindgen_test]
fn commit_done_reveals() {
    let mut t = committing();
    assert_eq!(t.step(Event::CommitDone), vec![Effect::RevealContent]);
    assert_eq!(t.phase, Phase::Content);
}

#[wasm_bindgen_test]
fn back_while_lifting_aborts() {
    let mut t = pressed();
    assert_eq!(t.step(Event::Back), vec![Effect::AbortLoad, Effect::ReturnHome]);
    assert_eq!(t.phase, Phase::Idle);
}

#[wasm_bindgen_test]
fn back_while_holding_aborts() {
    let mut t = holding();
    assert_eq!(t.step(Event::Back), vec![Effect::AbortLoad, Effect::ReturnHome]);
    assert_eq!(t.phase, Phase::Idle);
}

#[wasm_bindgen_test]
fn back_during_commit_returns_home_and_unmounts() {
    let mut t = committing();
    assert_eq!(t.step(Event::Back), vec![Effect::AbortLoad, Effect::ReturnHome]);
    assert_eq!(t.phase, Phase::Idle);
}

#[wasm_bindgen_test]
fn back_from_failed_returns_home() {
    let mut t = holding();
    t.step(Event::Timeout);
    assert_eq!(t.step(Event::Back), vec![Effect::ReturnHome]);
    assert_eq!(t.phase, Phase::Idle);
}

#[wasm_bindgen_test]
fn timeout_while_holding_shows_error() {
    home_player_web::i18n::set_language("en");
    let mut t = holding();
    let fx = t.step(Event::Timeout);
    assert_eq!(fx, vec![Effect::ShowError("Couldn't start. Press Back to go home.".into())]);
    assert!(matches!(t.phase, Phase::Failed(_)));
}

#[wasm_bindgen_test]
fn failed_event_aborts_and_shows_message() {
    for mut t in [pressed(), holding(), committing()] {
        let fx = t.step(Event::Failed("boom".into()));
        assert_eq!(fx, vec![Effect::AbortLoad, Effect::ShowError("boom".into())]);
        assert_eq!(t.phase, Phase::Failed("boom".into()));
    }
}

#[wasm_bindgen_test]
fn ready_while_idle_is_ignored() {
    let mut t = Transition::idle();
    assert_eq!(t.step(Event::Ready), vec![]);
    assert_eq!(t.phase, Phase::Idle);
}

#[wasm_bindgen_test]
fn timeouts_per_kind() {
    assert_eq!(timeout_ms(Kind::Film), 45_000);
    assert_eq!(timeout_ms(Kind::App), 30_000);
    assert_eq!(timeout_ms(Kind::Game), 120_000);
}
