use gloo_timers::future::TimeoutFuture;
use home_player_web::input::{
    classify_press, key_to_direction, mouse_button_to_direction, parse_input_event, register_input, Press,
};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use home_player_web::nav::{move_focus, Direction, Focus, Grid};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn evt(dir: &str, source: &str) -> JsValue {
    let o = js_sys::Object::new();
    js_sys::Reflect::set(&o, &"dir".into(), &dir.into()).unwrap();
    js_sys::Reflect::set(&o, &"source".into(), &source.into()).unwrap();
    o.into()
}

#[wasm_bindgen_test]
fn parses_gamepad_event() {
    assert_eq!(parse_input_event(&evt("up", "gamepad")), Some(Direction::Up));
    assert_eq!(parse_input_event(&evt("select", "cec")), Some(Direction::Select));
    // Spec R7: shells forward gamepad Y / CEC info as dir:"info".
    assert_eq!(parse_input_event(&evt("info", "gamepad")), Some(Direction::Info));
}

#[wasm_bindgen_test]
fn ignores_unknown_dir() {
    assert_eq!(parse_input_event(&evt("twist", "key")), None);
}

#[wasm_bindgen_test]
fn maps_keyboard_keys() {
    assert_eq!(key_to_direction("ArrowUp"), Some(Direction::Up));
    assert_eq!(key_to_direction("ArrowDown"), Some(Direction::Down));
    assert_eq!(key_to_direction("ArrowLeft"), Some(Direction::Left));
    assert_eq!(key_to_direction("ArrowRight"), Some(Direction::Right));
    assert_eq!(key_to_direction("Enter"), Some(Direction::Select));
    assert_eq!(key_to_direction("Escape"), Some(Direction::Back));
    assert_eq!(key_to_direction("Backspace"), Some(Direction::Back));
    assert_eq!(key_to_direction("Delete"), Some(Direction::Back));
    assert_eq!(key_to_direction("i"), Some(Direction::Info));
    assert_eq!(key_to_direction("I"), Some(Direction::Info));
    assert_eq!(key_to_direction("a"), None);
}

// --- media transport --------------------------------------------------------

#[wasm_bindgen_test]
fn space_is_play_pause() {
    assert_eq!(key_to_direction(" "), Some(Direction::PlayPause));
}

#[wasm_bindgen_test]
fn the_usual_video_shortcuts_also_toggle() {
    // k is what every video site trains people on; MediaPlayPause is what a
    // remote or headset transport key sends.
    assert_eq!(key_to_direction("k"), Some(Direction::PlayPause));
    assert_eq!(key_to_direction("K"), Some(Direction::PlayPause));
    assert_eq!(key_to_direction("MediaPlayPause"), Some(Direction::PlayPause));
}

#[wasm_bindgen_test]
fn play_pause_is_not_confused_with_select() {
    // Enter must stay activation: on a remote, OK and play/pause are
    // different buttons and conflating them makes Enter unusable in menus.
    assert_eq!(key_to_direction("Enter"), Some(Direction::Select));
}

#[wasm_bindgen_test]
fn play_pause_never_moves_focus() {
    // Space while a video plays must not scroll the homescreen underneath.
    let grid = Grid::new(vec![3, 3]);
    let f = Focus { row: 1, col: 2, on_hero: false };
    assert_eq!(move_focus(&grid, f, Direction::PlayPause), f);
}

#[wasm_bindgen_test]
fn shell_can_forward_play_pause_over_the_input_channel() {
    // The shell speaks the same vocabulary, so a remote's transport key can
    // arrive the same way its d-pad does.
    assert_eq!(Direction::from_str("play_pause"), Some(Direction::PlayPause));
}

// --- air mouse remote ---------------------------------------------------------

#[wasm_bindgen_test]
fn remote_shared_back_home_key_is_home() {
    // The remote has one key marked both; whichever AC code it sends, under
    // current and older WebKit names, it is Home.
    for key in ["BrowserBack", "GoBack", "BrowserHome", "GoHome"] {
        assert_eq!(key_to_direction(key), Some(Direction::Home), "{key}");
    }
}

#[wasm_bindgen_test]
fn remote_del_key_is_back() {
    assert_eq!(key_to_direction("Delete"), Some(Direction::Back));
}

#[wasm_bindgen_test]
fn keyboard_home_key_is_not_the_homescreen() {
    // "Home" is the keyboard's start-of-line key, not the remote's house key.
    assert_eq!(key_to_direction("Home"), None);
}

#[wasm_bindgen_test]
fn remote_menu_key_is_menu() {
    assert_eq!(key_to_direction("ContextMenu"), Some(Direction::Menu));
    assert_eq!(Direction::from_str("menu"), Some(Direction::Menu));
}

#[wasm_bindgen_test]
fn separate_play_and_pause_keys_toggle() {
    assert_eq!(key_to_direction("MediaPlay"), Some(Direction::PlayPause));
    assert_eq!(key_to_direction("MediaPause"), Some(Direction::PlayPause));
}

#[wasm_bindgen_test]
fn right_click_is_home() {
    // The air mouse's shared Back/Home key arrives as the right mouse button.
    assert_eq!(mouse_button_to_direction(2), Some(Direction::Home));
}

#[wasm_bindgen_test]
fn left_and_middle_click_are_left_to_the_pointer() {
    assert_eq!(mouse_button_to_direction(0), None);
    assert_eq!(mouse_button_to_direction(1), None);
    // The side Back button goes through session history instead.
    assert_eq!(mouse_button_to_direction(3), None);
}

#[wasm_bindgen_test]
fn shell_can_forward_home() {
    assert_eq!(Direction::from_str("home"), Some(Direction::Home));
}

#[wasm_bindgen_test]
fn home_never_moves_focus() {
    let grid = Grid::new(vec![3, 3]);
    let f = Focus { row: 1, col: 2, on_hero: false };
    assert_eq!(move_focus(&grid, f, Direction::Home), f);
}

// --- long press -----------------------------------------------------------------

#[wasm_bindgen_test]
fn classify_press_threshold() {
    assert_eq!(classify_press(0), Press::Short);
    assert_eq!(classify_press(499), Press::Short);
    assert_eq!(classify_press(500), Press::Long);
    assert_eq!(classify_press(2000), Press::Long);
}

fn key(kind: &str, key: &str, repeat: bool) {
    let dispatch = js_sys::Function::new_with_args(
        "kind,key,repeat",
        "window.dispatchEvent(new KeyboardEvent(kind, { key, repeat, cancelable: true }))",
    );
    dispatch
        .call3(&JsValue::NULL, &kind.into(), &key.into(), &repeat.into())
        .unwrap();
}

fn recorder() -> Rc<RefCell<Vec<Direction>>> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    register_input(move |d| sink.borrow_mut().push(d));
    seen
}

#[wasm_bindgen_test]
async fn short_select_fires_on_release() {
    let seen = recorder();
    key("keydown", "Enter", false);
    // Nothing yet: it could still turn into a long press.
    assert!(seen.borrow().is_empty());
    key("keyup", "Enter", false);
    assert_eq!(*seen.borrow(), vec![Direction::Select]);
}

#[wasm_bindgen_test]
async fn long_select_opens_menu_not_select() {
    let seen = recorder();
    key("keydown", "Enter", false);
    TimeoutFuture::new(300).await;
    key("keydown", "Enter", true); // typematic repeat
    TimeoutFuture::new(300).await;
    assert_eq!(*seen.borrow(), vec![Direction::Menu]);
    key("keyup", "Enter", false);
    // The release after a long press is not also a Select.
    assert_eq!(*seen.borrow(), vec![Direction::Menu]);
}

#[wasm_bindgen_test]
async fn held_arrow_keeps_repeating() {
    let seen = recorder();
    key("keydown", "ArrowRight", false);
    key("keydown", "ArrowRight", true);
    key("keydown", "ArrowRight", true);
    assert_eq!(*seen.borrow(), vec![Direction::Right; 3]);
}

#[wasm_bindgen_test]
fn pointer_clicks_are_not_key_presses() {
    // A click on a card is a DOM click, which never passes through the key
    // timer: it activates at once.
    let doc = web_sys::window().unwrap().document().unwrap();
    let btn = doc.create_element("button").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    let clicks = Rc::new(RefCell::new(0));
    let sink = clicks.clone();
    let cb = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || *sink.borrow_mut() += 1);
    btn.set_onclick(Some(cb.as_ref().unchecked_ref()));
    let _seen = recorder();
    btn.click();
    assert_eq!(*clicks.borrow(), 1);
}

/// OK in a text field leaves it for the first result. Held, its repeats and
/// release land outside the field and must not also activate that result.
#[wasm_bindgen_test]
async fn held_ok_in_a_field_never_selects_where_it_lands() {
    let seen = recorder();
    let doc = gloo_utils::document();
    let input = doc.create_element("input").unwrap().dyn_into::<web_sys::HtmlInputElement>().unwrap();
    doc.body().unwrap().append_child(&input).unwrap();
    input.focus().unwrap();
    key("keydown", "Enter", false);
    assert_eq!(*seen.borrow(), vec![Direction::Down]);
    // The app has moved focus onto the first result.
    input.blur().unwrap();
    input.remove();
    key("keydown", "Enter", true);
    key("keyup", "Enter", false);
    TimeoutFuture::new(600).await;
    assert_eq!(*seen.borrow(), vec![Direction::Down], "no Select, and no long-press Menu");
    // The next press is an ordinary one again.
    key("keydown", "Enter", false);
    key("keyup", "Enter", false);
    assert_eq!(*seen.borrow(), vec![Direction::Down, Direction::Select]);
}
