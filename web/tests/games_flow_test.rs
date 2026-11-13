use gloo_timers::future::TimeoutFuture;
use home_player_web::api::{parse_launch_error, LaunchError};
use home_player_web::components::pc_pill::PcPill;
use home_player_web::launch_flow::{page_back, PageBack};
use home_player_web::model::LaunchSession;
use leptos::*;
use wasm_bindgen::JsCast;
use home_player_web::dom_nav::next_index;
use home_player_web::model::InstallJob;
use home_player_web::nav::Direction;
use home_player_web::stream_events::{parse_stream_event, StreamEvent};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn focus_stops_at_the_ends_instead_of_wrapping() {
    assert_eq!(next_index(None, 3, Direction::Down), Some(0));
    assert_eq!(next_index(Some(0), 3, Direction::Right), Some(1));
    assert_eq!(next_index(Some(2), 3, Direction::Right), Some(2));
    assert_eq!(next_index(Some(0), 3, Direction::Up), Some(0));
    assert_eq!(next_index(None, 0, Direction::Down), None);
}

#[wasm_bindgen_test]
fn something_running_is_told_apart_from_other_errors() {
    let body = r#"{"detail":{"code":"app_running","running_item_id":"gamesync:1","running_title":"Portal"}}"#;
    assert_eq!(
        parse_launch_error(409, body),
        LaunchError::AppRunning { item_id: Some("gamesync:1".into()), title: Some("Portal".into()) }
    );
    let unknown = r#"{"detail":{"code":"app_running","running_item_id":null,"running_title":null}}"#;
    assert_eq!(parse_launch_error(409, unknown), LaunchError::AppRunning { item_id: None, title: None });
}

#[wasm_bindgen_test]
fn other_errors_keep_their_message() {
    let message = r#"{"detail":{"code":"some_new_code","message":"A game is downloading."}}"#;
    assert_eq!(parse_launch_error(409, message), LaunchError::Other("A game is downloading.".into()));
    assert_eq!(parse_launch_error(404, r#"{"detail":"unknown game"}"#), LaunchError::Other("unknown game".into()));
    home_player_web::i18n::set_language("en");
    assert_eq!(parse_launch_error(500, "nope"), LaunchError::Other("The server answered 500.".into()));
}

#[wasm_bindgen_test]
fn coded_errors_show_swedish_and_uncoded_keep_their_message() {
    home_player_web::i18n::set_language("sv");
    let coded = r#"{"detail":{"code":"no_launch_session","message":"no launch session"}}"#;
    assert_eq!(parse_launch_error(404, coded), LaunchError::Other("Inget håller på att startas.".into()));
    assert_eq!(parse_launch_error(404, r#"{"detail":"unknown thing"}"#), LaunchError::Other("unknown thing".into()));
    assert_eq!(parse_launch_error(500, "nope"), LaunchError::Other("Servern svarade 500.".into()));
}

#[wasm_bindgen_test]
fn coded_errors_follow_the_language() {
    let body = r#"{"detail":{"code":"close_failed","message":"Couldn't stop what's running."}}"#;
    home_player_web::i18n::set_language("sv");
    assert_eq!(parse_launch_error(502, body), LaunchError::Other("Det gick inte att stoppa det som körs.".into()));
    home_player_web::i18n::set_language("en");
    assert_eq!(parse_launch_error(502, body), LaunchError::Other("Couldn't stop what's running.".into()));
}

fn event(json: &str) -> JsValue {
    js_sys::JSON::parse(json).unwrap()
}

#[wasm_bindgen_test]
fn stream_events_are_read() {
    assert_eq!(parse_stream_event(&event(r#"{"event":"started"}"#)), Some(StreamEvent::Started));
    assert_eq!(
        parse_stream_event(&event(r#"{"event":"ended","code":0,"started":true}"#)),
        Some(StreamEvent::Ended { clean: true, started: true })
    );
    assert_eq!(
        parse_stream_event(&event(r#"{"event":"ended","code":null,"started":false}"#)),
        Some(StreamEvent::Ended { clean: false, started: false })
    );
    assert_eq!(parse_stream_event(&event(r#"{"event":"other"}"#)), None);
}

#[wasm_bindgen_test]
fn jobs_are_cancellable_unless_they_say_otherwise() {
    let old: InstallJob = serde_json::from_str(r#"{"job_id":"j","game_id":"epic-1","state":"queued"}"#).unwrap();
    assert!(old.cancellable);
    let steam: InstallJob =
        serde_json::from_str(r#"{"job_id":"j","game_id":"steam-1","state":"downloading","cancellable":false}"#).unwrap();
    assert!(!steam.cancellable);
}

#[wasm_bindgen_test]
fn a_store_page_is_named_for_the_store() {
    use home_player_web::components::browse::heading;
    home_player_web::i18n::set_language("en");
    assert_eq!(heading(false, "steam"), "Steam library");
    assert_eq!(heading(false, "epic"), "Epic library");
    assert_eq!(heading(false, ""), "Your library");
    assert_eq!(heading(true, "steam"), "Requests");
    home_player_web::i18n::set_language("sv");
    assert_eq!(heading(true, "steam"), "Förfrågningar");
    assert_eq!(heading(false, "local"), "PC-klassiker");
}

/// Swap `window.fetch` for one that records `METHOD url` and answers 204, so
/// nothing here reaches a real backend (and no real gaming PC is claimed).
fn stub_fetch() {
    js_sys::eval(
        r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.__fetched = [];
        window.fetch = function (input, init) {
            const url = typeof input === "string" ? input : input.url;
            const method = (init && init.method) || (typeof input === "string" ? "GET" : input.method);
            window.__fetched.push(method + " " + url);
            return Promise.resolve(new Response(null, { status: 204 }));
        };
        "#,
    )
    .unwrap();
}

fn fetched() -> Vec<String> {
    let list = js_sys::eval("window.__fetched").unwrap();
    js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect()
}

fn unstub_fetch() {
    js_sys::eval("window.fetch = window.__realFetch;").unwrap();
}

fn waking(release_at: Option<f64>) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:7".into(),
        phase: "waking_vm".into(),
        reason: None,
        blocked_by: vec![],
        action: None,
        profile: Some("Q-8C".into()),
        release_at,
    }
}

#[wasm_bindgen_test]
async fn back_from_game_page_calls_leave_and_shows_pill() {
    stub_fetch();
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let session = create_rw_signal(Some(waking(None)));
    leptos::mount_to(container.clone(), move || view! { <PcPill session=Signal::from(session) /> });
    TimeoutFuture::new(20).await;
    // The page's own session: no pill while the page is still up.
    assert!(container.query_selector("[data-testid=pc-pill]").unwrap().is_none());

    // Back on a page whose claim is under way keeps it.
    assert_eq!(page_back(session.get_untracked().as_ref()), PageBack::Leave);
    home_player_web::api::launch_leave("http://127.0.0.1:1", "gamesync:7").await.unwrap();
    assert_eq!(fetched(), vec!["POST http://127.0.0.1:1/games/gamesync:7/launch/leave".to_string()]);

    // The backend answers with when it lets go, and home says how the PC is doing.
    let now = js_sys::Date::now() / 1000.0;
    home_player_web::launch_flow::clear_waking();
    home_player_web::launch_flow::note_waking(&waking(None), now - 49.0);
    session.set(Some(waking(Some(now + 600.0))));
    TimeoutFuture::new(20).await;
    let pill = container.query_selector("[data-testid=pc-pill]").unwrap().expect("the pill");
    assert_eq!(pill.text_content().as_deref(), Some("Gaming PC waking · 41 s"));
    // It's not in the way of the rows.
    assert!(!pill.has_attribute("tabindex") && !pill.has_attribute("data-nav"));

    let mut ready = waking(Some(now + 600.0));
    ready.phase = "ready".into();
    session.set(Some(ready));
    TimeoutFuture::new(20).await;
    let pill = container.query_selector("[data-testid=pc-pill]").unwrap().expect("the pill");
    assert_eq!(pill.text_content().as_deref(), Some("Gaming PC ready"));

    // Once the claim is let go, the pill goes.
    let mut released = waking(Some(now - 1.0));
    released.phase = "ready".into();
    session.set(Some(released));
    TimeoutFuture::new(20).await;
    assert!(container.query_selector("[data-testid=pc-pill]").unwrap().is_none());

    unstub_fetch();
    container.remove();
}

#[wasm_bindgen_test]
async fn a_leave_waits_for_the_claim_it_follows() {
    use home_player_web::launch_flow::{claim_settled, track_claim};
    use std::cell::Cell;
    use std::rc::Rc;
    let (answer, answered) = futures::channel::oneshot::channel::<()>();
    track_claim("gamesync:9", async move {
        let _ = answered.await;
    });
    let left = Rc::new(Cell::new(false));
    let flag = left.clone();
    wasm_bindgen_futures::spawn_local(async move {
        claim_settled("gamesync:9").await;
        flag.set(true);
    });
    TimeoutFuture::new(20).await;
    assert!(!left.get(), "the leave went before the claim was answered");
    answer.send(()).unwrap();
    TimeoutFuture::new(20).await;
    assert!(left.get());
    // Nothing in flight: no wait at all.
    claim_settled("gamesync:none").await;
}

/// Back after the stream was dispatched: the claim is kept as a ready launch,
/// the active one again, so the leave's answer (with when it lets go) reaches
/// it and home shows the pill.
#[wasm_bindgen_test]
fn a_launch_backed_out_of_after_dispatch_still_shows_the_pill() {
    use home_player_web::components::pc_pill::pill_shown;
    use home_player_web::launch_flow::{classify_launch_msg, kept_session, LaunchMsgAction};
    let kept = kept_session("gamesync:7");
    // Leaving it keeps the claim rather than cancelling.
    assert_eq!(page_back(Some(&kept)), PageBack::Leave);
    let now = js_sys::Date::now() / 1000.0;
    let mut later = waking(Some(now + 600.0));
    later.phase = "ready".into();
    assert_eq!(classify_launch_msg(Some("gamesync:7"), &later, false), LaunchMsgAction::Show);
    assert!(pill_shown(Some(&later), now, None));
}

/// Play on a game, from its page, the hero or a card's menu, given the launch
/// already there for it. A claim kept after Back is about to be let go: Play
/// on it must claim again (which stops the countdown), not stream on it.
#[wasm_bindgen_test]
fn play_on_a_kept_claim_claims_again() {
    use home_player_web::launch_flow::{kept_session, page_play, PagePlay};
    let now = js_sys::Date::now() / 1000.0;
    let ready = |release_at: Option<f64>| {
        let mut s = waking(release_at);
        s.phase = "ready".into();
        s.action = Some(serde_json::from_str(r#"{"type":"moonlight","value":"gaming\tSteam"}"#).unwrap());
        s
    };
    // The leave's answer: ready, with its action, and when it lets go.
    assert_eq!(page_play(Some(&ready(Some(now + 600.0))), true), PagePlay::Start);
    // Kept, before that answer is in.
    assert_eq!(page_play(Some(&kept_session("gamesync:7")), true), PagePlay::Start);
    // The page's own claim, ready: in at once.
    assert_eq!(page_play(Some(&ready(None)), true), PagePlay::Dispatch);
    // Still getting ready: in when it is.
    assert_eq!(page_play(Some(&waking(None)), true), PagePlay::Wait);
    // Failed, someone else's, or none: start afresh.
    let mut failed = waking(None);
    failed.phase = "failed".into();
    assert_eq!(page_play(Some(&failed), true), PagePlay::Start);
    assert_eq!(page_play(Some(&ready(None)), false), PagePlay::Start);
    assert_eq!(page_play(None, false), PagePlay::Start);
}

/// A game's stream ended (by itself or from the in-game menu): the backend
/// keeps its claim counting down, as after Back, and home takes that up as a
/// kept launch so the pill shows, unless something else is under way.
#[wasm_bindgen_test]
fn a_stream_ending_keeps_its_game_like_back_does() {
    use home_player_web::launch_flow::kept_after_stream;
    let last = Some("gamesync:7");
    assert_eq!(kept_after_stream(true, None, None, last).as_deref(), Some("gamesync:7"));
    // Never up: its launch says what went wrong instead.
    assert_eq!(kept_after_stream(false, None, None, last), None);
    // Another game's page or launch is already being followed.
    assert_eq!(kept_after_stream(true, Some(&waking(None)), None, last), None);
    assert_eq!(kept_after_stream(true, None, Some("gamesync:8"), last), None);
    assert_eq!(kept_after_stream(true, None, None, None), None);
}

/// "Prepare the gaming PC" held up by something that outranks a game on the
/// GPU: the pill says so, naming it, rather than waiting without a word.
#[wasm_bindgen_test]
fn a_prepare_held_up_says_what_holds_the_gpu() {
    home_player_web::i18n::set_language("en");
    use home_player_web::components::pc_pill::{pill_shown, pill_text};
    let now = js_sys::Date::now() / 1000.0;
    let mut blocked = waking(Some(now + 600.0));
    blocked.phase = "pending_confirmation".into();
    blocked.blocked_by = vec!["ai-vm".into()];
    assert_eq!(pill_text(Some(&blocked), now, None).as_deref(), Some("Gaming PC waiting · GPU busy with ai-vm"));
    assert!(pill_shown(Some(&blocked), now, None));
    blocked.blocked_by = vec![];
    assert_eq!(pill_text(Some(&blocked), now, None).as_deref(), Some("Gaming PC waiting · GPU busy"));
}

#[wasm_bindgen_test]
async fn prepare_asks_the_backend_for_that_game() {
    stub_fetch();
    home_player_web::api::prepare_game("http://backend", "gamesync:7").await.unwrap();
    assert_eq!(fetched(), vec!["POST http://backend/games/gamesync:7/prepare"]);
    unstub_fetch();
}

/// A kept claim says how the PC is getting on at every step, so a prepare
/// that has to resize the GPU's share isn't silent (or uncancellable) for the
/// minutes that takes.
#[wasm_bindgen_test]
fn the_pill_follows_every_step_of_a_kept_claim() {
    home_player_web::i18n::set_language("en");
    use home_player_web::components::pc_pill::pill_text;
    let now = js_sys::Date::now() / 1000.0;
    let at = |phase: &str| {
        let mut s = waking(Some(now + 600.0));
        s.phase = phase.into();
        pill_text(Some(&s), now, None)
    };
    assert_eq!(at("allocating").as_deref(), Some("Gaming PC waking"));
    assert_eq!(at("starting_stream").as_deref(), Some("Gaming PC waking"));
    assert_eq!(at("reconfiguring_gpu").as_deref(), Some("Gaming PC resizing its graphics share"));
    assert_eq!(at("failed"), None);
}

#[wasm_bindgen_test]
fn the_pill_speaks_swedish() {
    use home_player_web::components::pc_pill::pill_text;
    home_player_web::i18n::set_language("sv");
    let now = 1000.0;
    let mut blocked = home_player_web::model::LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "g".into(),
        phase: "pending_confirmation".into(),
        reason: None,
        blocked_by: vec!["ai-vm".into()],
        action: None,
        profile: None,
        release_at: Some(now + 60.0),
    };
    assert_eq!(
        pill_text(Some(&blocked), now, None).as_deref(),
        Some("Speldatorn väntar · grafikkortet används av ai-vm")
    );
    blocked.phase = "ready".into();
    assert_eq!(pill_text(Some(&blocked), now, None).as_deref(), Some("Speldatorn är redo"));
    home_player_web::i18n::set_language("en");
}
