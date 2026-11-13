//! The launch screen's controller check-in: which pads the TV sees, and
//! which have pressed a button since the launch began.

use home_player_web::components::launch_overlay::LaunchOverlay;
use home_player_web::model::LaunchSession;
use home_player_web::pads::{parse_pad_event, PadEvent, Pads};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn js(src: &str) -> wasm_bindgen::JsValue {
    js_sys::eval(&format!("({src})")).unwrap()
}

#[wasm_bindgen_test]
fn reads_what_the_shell_says() {
    assert_eq!(parse_pad_event(&js(r#"{"kind":"connected","slots":[1,3]}"#)), Some(PadEvent::Connected(vec![1, 3])));
    assert_eq!(parse_pad_event(&js(r#"{"kind":"connected","slots":[]}"#)), Some(PadEvent::Connected(vec![])));
    assert_eq!(parse_pad_event(&js(r#"{"kind":"pressed","slot":2}"#)), Some(PadEvent::Pressed(2)));
    assert_eq!(parse_pad_event(&js(r#"{"kind":"other"}"#)), None);
    assert_eq!(parse_pad_event(&js(r#"{"kind":"pressed"}"#)), None);
}

#[wasm_bindgen_test]
fn a_press_lights_its_pad_for_the_launch() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Connected(vec![1, 2]));
    pads.apply(PadEvent::Pressed(2));
    pads.apply(PadEvent::Pressed(2));
    assert_eq!(pads.connected, vec![1, 2]);
    assert_eq!(pads.ready, vec![2]);
    // A pad that drops off and back on stays lit.
    pads.apply(PadEvent::Connected(vec![1]));
    pads.apply(PadEvent::Connected(vec![1, 2]));
    assert_eq!(pads.ready, vec![2]);
    // The next launch checks everyone in afresh.
    pads.new_launch();
    assert_eq!(pads.ready, Vec::<u8>::new());
    assert_eq!(pads.connected, vec![1, 2]);
}

/// A press is from a pad that is there, even if its connecting wasn't heard.
#[wasm_bindgen_test]
fn a_press_from_a_pad_not_heard_of_shows_it() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Pressed(1));
    assert_eq!(pads.connected, vec![1]);
    assert_eq!(pads.ready, vec![1]);
}

fn session(phase: &str) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:1".into(),
        phase: phase.into(),
        reason: None,
        blocked_by: vec![],
        action: None,
        profile: None,
        release_at: None,
    }
}

struct Mounted {
    container: web_sys::HtmlElement,
    session: RwSignal<Option<LaunchSession>>,
    pads: RwSignal<Pads>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        self.container.remove();
    }
}

fn mount(phase: &str, pads: Pads, spotlight: bool) -> Mounted {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let session = create_rw_signal(Some(session(phase)));
    let pads = create_rw_signal(pads);
    let signal = Signal::from(pads);
    leptos::mount_to(container.clone(), move || {
        if spotlight {
            view! {
                <LaunchOverlay session poster="http://p/poster.jpg".to_string() pads=signal
                    on_confirm=Callback::new(|_| {}) on_cancel=Callback::new(|_| {}) />
            }
        } else {
            view! {
                <LaunchOverlay session pads=signal on_confirm=Callback::new(|_| {}) on_cancel=Callback::new(|_| {}) />
            }
        }
    });
    Mounted { container, session, pads }
}

/// Each slot as `(name, state)`.
fn slots(m: &Mounted) -> Vec<(String, String)> {
    let found = m.container.query_selector_all("[data-testid=\"pad-check-in\"] [data-slot]").unwrap();
    (0..found.length())
        .filter_map(|i| found.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|e| {
            let name = e.query_selector(".pad-slot-name").unwrap().unwrap().text_content().unwrap();
            (name, e.get_attribute("data-state").unwrap_or_default())
        })
        .collect()
}

fn pads(connected: &[u8], ready: &[u8]) -> Pads {
    Pads { connected: connected.to_vec(), ready: ready.to_vec() }
}

#[wasm_bindgen_test]
fn one_slot_per_pad_lit_once_pressed() {
    home_player_web::i18n::set_language("en");
    let m = mount("waking_vm", pads(&[1, 2], &[]), false);
    assert_eq!(slots(&m), vec![("P1".into(), "waiting".into()), ("P2".into(), "waiting".into())]);
    m.pads.update(|p| p.apply(PadEvent::Pressed(2)));
    assert_eq!(slots(&m), vec![("P1".into(), "waiting".into()), ("P2".into(), "ready".into())]);
    let p2 = m.container.query_selector("[data-slot=\"2\"]").unwrap().unwrap();
    assert!(p2.text_content().unwrap().contains("Ready"));
    // A pad connecting mid-wait joins the row.
    m.pads.update(|p| p.apply(PadEvent::Connected(vec![1, 2, 3])));
    assert_eq!(slots(&m).len(), 3);
}

#[wasm_bindgen_test]
fn the_slots_outlast_the_steps() {
    home_player_web::i18n::set_language("en");
    let m = mount("allocating", pads(&[1], &[1]), true);
    m.session.set(Some(session("connecting")));
    assert_eq!(slots(&m), vec![("P1".into(), "ready".into())]);
}

/// The remote alone: no row of empty slots.
#[wasm_bindgen_test]
fn nothing_without_gamepads() {
    let m = mount("waking_vm", Pads::default(), false);
    assert!(m.container.query_selector("[data-testid=\"pad-check-in\"]").unwrap().is_none());
}

/// A prompt is answered with the remote or a pad alike; no check-in over it.
#[wasm_bindgen_test]
fn nothing_over_a_prompt() {
    let m = mount("pending_confirmation", pads(&[1], &[]), false);
    assert!(m.container.query_selector("[data-testid=\"pad-check-in\"]").unwrap().is_none());
}

#[wasm_bindgen_test]
fn the_slots_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    let m = mount("waking_vm", pads(&[1, 2], &[2]), false);
    assert_eq!(slots(&m), vec![("Spelare 1".into(), "waiting".into()), ("Spelare 2".into(), "ready".into())]);
    let p2 = m.container.query_selector("[data-slot=\"2\"]").unwrap().unwrap();
    assert!(p2.text_content().unwrap().contains("Redo"));
    assert_eq!(p2.get_attribute("title").as_deref(), Some("Handkontroll 2"));
    assert!(m.container.text_content().unwrap().contains("Tryck på valfri knapp"));
    home_player_web::i18n::set_language("en");
}
