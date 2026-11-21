//! The launch screen's controller test: the pads, keyboards and mice used
//! since the launch began, and what is pressed on them.

use home_player_web::components::launch_overlay::LaunchOverlay;
use home_player_web::model::LaunchSession;
use home_player_web::pads::{parse_pad_event, DeviceInfo, PadEvent, Pads};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn js(src: &str) -> wasm_bindgen::JsValue {
    js_sys::eval(&format!("({src})")).unwrap()
}

fn dev(id: &str, kind: &str) -> DeviceInfo {
    DeviceInfo { id: id.into(), kind: kind.into() }
}

fn press(id: &str, control: &str, down: bool) -> PadEvent {
    PadEvent::Button { id: id.into(), control: control.into(), down }
}

#[wasm_bindgen_test]
fn parses_each_event_kind() {
    assert_eq!(
        parse_pad_event(&js(r#"{"kind":"connected","devices":[{"id":"pad:1","type":"xbox"},{"id":"keyboard:1","type":"keyboard"}]}"#)),
        Some(PadEvent::Connected(vec![dev("pad:1", "xbox"), dev("keyboard:1", "keyboard")]))
    );
    assert_eq!(parse_pad_event(&js(r#"{"kind":"connected","devices":[]}"#)), Some(PadEvent::Connected(vec![])));
    assert_eq!(
        parse_pad_event(&js(r#"{"kind":"input","id":"pad:1","control":"south","down":true}"#)),
        Some(press("pad:1", "south", true))
    );
    assert_eq!(
        parse_pad_event(&js(r#"{"kind":"input","id":"pad:1","control":"lstick","x":0.42,"y":-1}"#)),
        Some(PadEvent::Stick { id: "pad:1".into(), control: "lstick".into(), x: 0.42, y: -1.0 })
    );
    assert_eq!(
        parse_pad_event(&js(r#"{"kind":"input","id":"mouse:1","control":"motion","dx":3,"dy":-1}"#)),
        Some(PadEvent::Motion { id: "mouse:1".into(), dx: 3, dy: -1 })
    );
    assert_eq!(parse_pad_event(&js(r#"{"kind":"other"}"#)), None);
    assert_eq!(parse_pad_event(&js(r#"{"kind":"input","id":"pad:1"}"#)), None);
}

#[wasm_bindgen_test]
fn nothing_is_shown_until_used() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Connected(vec![dev("pad:1", "xbox"), dev("keyboard:1", "keyboard")]));
    assert!(pads.shown().is_empty(), "a receiver with its pad off is not a player");
    pads.apply(press("pad:1", "south", true));
    let shown = pads.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, "pad:1");
    assert_eq!(shown[0].kind, "xbox");
    assert_eq!(shown[0].label, Some(1));
    assert!(shown[0].present);
    assert_eq!(shown[0].held, vec!["south".to_string()]);
}

#[wasm_bindgen_test]
fn release_unlights() {
    let mut pads = Pads::default();
    pads.apply(press("pad:2", "l1", true));
    pads.apply(press("pad:2", "l1", false));
    let shown = pads.shown();
    assert_eq!(shown.len(), 1, "still shown");
    assert!(shown[0].held.is_empty());
}

#[wasm_bindgen_test]
fn devices_are_shown_in_the_order_first_used() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Connected(vec![dev("pad:1", "xbox"), dev("keyboard:1", "keyboard")]));
    pads.apply(press("keyboard:1", "letters", true));
    pads.apply(press("pad:1", "south", true));
    let ids: Vec<String> = pads.shown().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, vec!["keyboard:1", "pad:1"]);
    assert_eq!(pads.shown()[0].label, None, "only pads are numbered");
}

#[wasm_bindgen_test]
fn a_device_that_leaves_stays_dimmed() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Connected(vec![dev("pad:1", "nintendo")]));
    pads.apply(press("pad:1", "east", true));
    pads.apply(PadEvent::Connected(vec![]));
    let shown = pads.shown();
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].present);
    assert!(shown[0].held.is_empty(), "nothing is held on a pad that went");
    pads.apply(PadEvent::Connected(vec![dev("pad:1", "nintendo")]));
    assert!(pads.shown()[0].present);
}

#[wasm_bindgen_test]
fn new_launch_forgets_devices_and_held() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Connected(vec![dev("pad:1", "xbox")]));
    pads.apply(press("pad:1", "south", true));
    pads.new_launch();
    assert!(pads.shown().is_empty());
    // Still known as connected: its next press shows it as what it is.
    pads.apply(press("pad:1", "north", true));
    assert_eq!(pads.shown()[0].kind, "xbox");
    assert_eq!(pads.shown()[0].held, vec!["north".to_string()]);
}

#[wasm_bindgen_test]
fn a_stick_at_rest_does_not_show_a_device() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Stick { id: "pad:1".into(), control: "lstick".into(), x: 0.0, y: 0.0 });
    assert!(pads.shown().is_empty());
    pads.apply(PadEvent::Stick { id: "pad:1".into(), control: "rstick".into(), x: 0.5, y: -1.0 });
    assert_eq!(pads.shown()[0].sticks, [(0.0, 0.0), (0.5, -1.0)]);
}

#[wasm_bindgen_test]
fn motion_moves_the_cursor_within_bounds() {
    let mut pads = Pads::default();
    pads.apply(PadEvent::Motion { id: "mouse:1".into(), dx: 10, dy: -5 });
    let shown = pads.shown();
    assert_eq!(shown[0].kind, "mouse", "known by its id before it is listed");
    assert!((shown[0].cursor.0 - 0.2).abs() < 1e-9);
    assert!((shown[0].cursor.1 + 0.1).abs() < 1e-9);
    pads.apply(PadEvent::Motion { id: "mouse:1".into(), dx: 1000, dy: 1000 });
    assert_eq!(pads.shown()[0].cursor, (1.0, 1.0));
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

fn q(m: &Mounted, sel: &str) -> Option<web_sys::Element> {
    m.container.query_selector(sel).unwrap()
}

fn connected(devices: &[(&str, &str)]) -> Pads {
    let mut p = Pads::default();
    p.apply(PadEvent::Connected(devices.iter().map(|(i, k)| dev(i, k)).collect()));
    p
}

#[wasm_bindgen_test]
fn the_hint_shows_until_a_device_is_used() {
    home_player_web::i18n::set_language("en");
    let m = mount("waking_vm", connected(&[("pad:1", "xbox")]), false);
    let hint = q(&m, "[data-testid=device-hint]").expect("the hint");
    assert_eq!(hint.text_content().as_deref(), Some("Press a button to test your controller"));
    assert!(q(&m, "[data-testid=device]").is_none(), "no one shown before they press");
    m.pads.update(|p| p.apply(press("pad:1", "south", true)));
    assert!(q(&m, "[data-testid=device-hint]").is_none());
    assert!(q(&m, "[data-testid=device]").is_some());
}

#[wasm_bindgen_test]
fn a_pad_tile_lights_the_held_button() {
    home_player_web::i18n::set_language("en");
    let m = mount("waking_vm", connected(&[("pad:1", "xbox")]), false);
    m.pads.update(|p| p.apply(press("pad:1", "south", true)));
    let tile = q(&m, "[data-testid=device]").unwrap();
    assert_eq!(tile.get_attribute("data-kind").as_deref(), Some("xbox"));
    assert_eq!(q(&m, "[data-control=south]").unwrap().get_attribute("data-held").as_deref(), Some("true"));
    assert_eq!(q(&m, "[data-control=east]").unwrap().get_attribute("data-held").as_deref(), Some("false"));
    assert!(tile.text_content().unwrap().contains('A'), "Xbox's letters");
    assert_eq!(q(&m, ".device-name").unwrap().text_content().as_deref(), Some("P1"));
    m.pads.update(|p| p.apply(press("pad:1", "south", false)));
    assert_eq!(q(&m, "[data-control=south]").unwrap().get_attribute("data-held").as_deref(), Some("false"));
}

#[wasm_bindgen_test]
fn a_stick_moves_its_cap() {
    let m = mount("waking_vm", connected(&[("pad:1", "nintendo")]), false);
    m.pads.update(|p| p.apply(PadEvent::Stick { id: "pad:1".into(), control: "lstick".into(), x: 1.0, y: -0.5 }));
    let cap = q(&m, "[data-control=l3]").unwrap();
    assert!(cap.get_attribute("style").unwrap_or_default().contains("translate(4px, -2px)"), "{:?}", cap.get_attribute("style"));
}

#[wasm_bindgen_test]
fn a_keyboard_tile_lights_its_region() {
    home_player_web::i18n::set_language("en");
    let m = mount("waking_vm", connected(&[("keyboard:1", "keyboard")]), false);
    m.pads.update(|p| p.apply(press("keyboard:1", "letters", true)));
    assert_eq!(q(&m, "[data-testid=device]").unwrap().get_attribute("data-kind").as_deref(), Some("keyboard"));
    assert_eq!(q(&m, "[data-control=letters]").unwrap().get_attribute("data-held").as_deref(), Some("true"));
    assert_eq!(q(&m, ".device-name").unwrap().text_content().as_deref(), Some("Keyboard"));
}

#[wasm_bindgen_test]
fn a_mouse_tile_has_a_moving_dot() {
    let m = mount("waking_vm", connected(&[("mouse:1", "mouse")]), false);
    m.pads.update(|p| p.apply(PadEvent::Motion { id: "mouse:1".into(), dx: 50, dy: 25 }));
    let dot = q(&m, "[data-testid=device-dot]").unwrap();
    assert!(dot.get_attribute("style").unwrap_or_default().contains("translate(14px, 8px)"), "{:?}", dot.get_attribute("style"));
}

#[wasm_bindgen_test]
fn a_departed_device_is_dimmed() {
    let m = mount("waking_vm", connected(&[("pad:1", "xbox")]), false);
    m.pads.update(|p| p.apply(press("pad:1", "south", true)));
    m.pads.update(|p| p.apply(PadEvent::Connected(vec![])));
    assert_eq!(q(&m, "[data-testid=device]").unwrap().get_attribute("data-present").as_deref(), Some("false"));
}

#[wasm_bindgen_test]
fn the_panel_outlasts_the_steps() {
    let mut pads = connected(&[("pad:1", "xbox")]);
    pads.apply(press("pad:1", "south", true));
    let m = mount("allocating", pads, true);
    m.session.set(Some(session("connecting")));
    assert!(q(&m, "[data-testid=device]").is_some());
}

/// The remote alone: nothing to test.
#[wasm_bindgen_test]
fn nothing_without_devices() {
    let m = mount("waking_vm", Pads::default(), false);
    assert!(q(&m, "[data-testid=device-panel]").is_none());
}

/// A prompt is answered with the remote or a pad alike; no panel over it.
#[wasm_bindgen_test]
fn nothing_over_a_prompt() {
    let m = mount("pending_confirmation", connected(&[("pad:1", "xbox")]), false);
    assert!(q(&m, "[data-testid=device-panel]").is_none());
}

#[wasm_bindgen_test]
fn the_panel_speaks_swedish() {
    home_player_web::i18n::set_language("sv");
    let m = mount("waking_vm", connected(&[("pad:2", "nintendo"), ("mouse:1", "mouse")]), false);
    assert!(m.container.text_content().unwrap().contains("Tryck på en knapp för att testa din kontroll"));
    m.pads.update(|p| p.apply(press("pad:2", "east", true)));
    m.pads.update(|p| p.apply(press("mouse:1", "left", true)));
    let names: Vec<String> = {
        let found = m.container.query_selector_all(".device-name").unwrap();
        (0..found.length()).filter_map(|i| found.item(i)).filter_map(|n| n.text_content()).collect()
    };
    assert_eq!(names, vec!["Spelare 2", "Mus"]);
    home_player_web::i18n::set_language("en");
}
