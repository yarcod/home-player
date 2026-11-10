use wasm_bindgen::JsCast;
use home_player_web::art::{ink_bounds, palette_from_name, palette_from_pixels};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn pixels(rgb: (u8, u8, u8), count: usize) -> Vec<u8> {
    std::iter::repeat([rgb.0, rgb.1, rgb.2, 255]).take(count).flatten().collect()
}

fn hue_of(css: &str) -> i32 {
    css.trim_start_matches("hsl(").split(' ').next().unwrap().parse().unwrap()
}

#[wasm_bindgen_test]
fn the_room_takes_the_arts_main_colour() {
    let palette = palette_from_pixels(&pixels((30, 60, 200), 100)).unwrap();
    assert!((225..=240).contains(&hue_of(&palette.base)), "{}", palette.base);
}

#[wasm_bindgen_test]
fn a_second_colour_lights_the_room_if_there_is_one() {
    let mut art = pixels((30, 60, 200), 100);
    art.extend(pixels((200, 40, 30), 40));
    let palette = palette_from_pixels(&art).unwrap();
    assert!((225..=240).contains(&hue_of(&palette.base)));
    assert!(hue_of(&palette.light) < 15, "{}", palette.light);
}

#[wasm_bindgen_test]
fn grey_art_has_no_colour_to_offer() {
    assert!(palette_from_pixels(&pixels((128, 128, 128), 100)).is_none());
}

#[wasm_bindgen_test]
fn the_room_stays_dark_enough_for_the_text() {
    let palette = palette_from_pixels(&pixels((255, 240, 80), 100)).unwrap();
    assert!(palette.base.ends_with(" 17%)"), "{}", palette.base);
}

#[wasm_bindgen_test]
fn a_title_keeps_its_colour_when_its_art_cant_be_read() {
    assert_eq!(palette_from_name("Arcane"), palette_from_name("Arcane"));
    assert_ne!(palette_from_name("Arcane"), palette_from_name("Severance"));
}

/// A `width`×`height` image, opaque only inside the given box.
fn logo(width: u32, height: u32, ink: (u32, u32, u32, u32)) -> Vec<u8> {
    let mut data = vec![0u8; (width * height * 4) as usize];
    for y in ink.1..ink.1 + ink.3 {
        for x in ink.0..ink.0 + ink.2 {
            data[((y * width + x) * 4 + 3) as usize] = 255;
        }
    }
    data
}

#[wasm_bindgen_test]
fn padding_around_a_logo_is_found() {
    assert_eq!(ink_bounds(&logo(100, 50, (20, 10, 30, 5)), 100, 50), Some((20, 10, 30, 5)));
}

#[wasm_bindgen_test]
fn a_logo_with_no_padding_is_left_alone() {
    assert_eq!(ink_bounds(&logo(100, 50, (0, 0, 100, 50)), 100, 50), None);
}

#[wasm_bindgen_test]
fn a_blank_logo_is_left_alone() {
    assert_eq!(ink_bounds(&vec![0u8; 400], 10, 10), None);
}

#[wasm_bindgen_test]
fn root_colours_do_not_transition() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(!SCSS.contains("transition: --a1"), "per-frame restyle of the whole page");
}

#[wasm_bindgen_test]
async fn relighting_swaps_the_room_layer_and_sets_colours_at_once() {
    use wasm_bindgen::JsCast;
    let document = gloo_utils::document();
    let room = document.create_element("div").unwrap();
    room.set_class_name("room");
    room.set_inner_html(r#"<div class="room-layer in"></div><div class="room-layer"></div>"#);
    document.body().unwrap().append_child(&room).unwrap();

    home_player_web::art::light_by(None, "A".into());
    gloo_timers::future::TimeoutFuture::new(50).await;
    home_player_web::art::light_by(None, "B".into());
    gloo_timers::future::TimeoutFuture::new(50).await;

    let want = palette_from_name("B").base;
    let layers = room.query_selector_all(".room-layer").unwrap();
    assert_eq!(layers.length(), 2);
    assert_eq!(room.query_selector_all(".room-layer.in").unwrap().length(), 1);
    let first: web_sys::HtmlElement = layers.item(0).unwrap().dyn_into().unwrap();
    // Each relight lights the other layer: A took the second, so B took the first back.
    assert!(first.class_list().contains("in"));
    assert_eq!(first.style().get_property_value("--a1").unwrap(), want);
    let root: web_sys::HtmlElement = document.document_element().unwrap().dyn_into().unwrap();
    assert_eq!(root.style().get_property_value("--a1").unwrap(), want);
    room.remove();
}

/// A room whose layers really do cross-fade: the stylesheet isn't loaded here.
fn fading_room() -> (web_sys::Element, web_sys::Element) {
    let document = gloo_utils::document();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(
        ".room-layer { opacity: 0; transition: opacity 300ms linear; } .room-layer.in { opacity: 1; }",
    ));
    document.body().unwrap().append_child(&style).unwrap();
    let room = document.create_element("div").unwrap();
    room.set_class_name("room");
    room.set_inner_html(r#"<div class="room-layer in"></div><div class="room-layer"></div>"#);
    document.body().unwrap().append_child(&room).unwrap();
    (room, style)
}

fn a1(el: &web_sys::Element) -> String {
    use wasm_bindgen::JsCast;
    el.clone().dyn_into::<web_sys::HtmlElement>().unwrap().style().get_property_value("--a1").unwrap()
}

#[wasm_bindgen_test]
async fn a_layer_still_fading_out_keeps_its_colours_and_only_the_latest_comes_after() {
    use gloo_timers::future::TimeoutFuture;
    use home_player_web::art::light_by;
    let (room, style) = fading_room();
    let root = gloo_utils::document().document_element().unwrap();
    TimeoutFuture::new(50).await;

    light_by(None, "Aaa".into());
    TimeoutFuture::new(60).await;
    let layers = room.query_selector_all(".room-layer").unwrap();
    let first = layers.item(0).unwrap().dyn_into::<web_sys::Element>().unwrap();
    let second = layers.item(1).unwrap().dyn_into::<web_sys::Element>().unwrap();
    assert!(second.class_list().contains("in"), "the first relight lit the other layer");
    let before = a1(&first);

    // Two more relights while `first` is still on its way out.
    light_by(None, "Bbb".into());
    TimeoutFuture::new(30).await;
    light_by(None, "Ccc".into());
    TimeoutFuture::new(30).await;
    let latest = palette_from_name("Ccc").base;
    assert_eq!(a1(&first), before, "a layer mid-fade must not change colour");
    assert!(second.class_list().contains("in"), "and the swap waits");
    assert_eq!(a1(&root), latest, "the root's colours change at once");

    TimeoutFuture::new(600).await;
    assert_eq!(a1(&first), latest, "the latest palette goes on once it has faded");
    assert!(first.class_list().contains("in"));
    assert!(!second.class_list().contains("in"));

    room.remove();
    style.remove();
}

#[wasm_bindgen_test]
async fn the_outgoing_layer_keeps_its_colours_through_the_first_relight() {
    use wasm_bindgen::JsCast;
    let document = gloo_utils::document();
    let root: web_sys::HtmlElement = document.document_element().unwrap().dyn_into().unwrap();
    root.style().set_property("--a1", "rgb(1, 2, 3)").unwrap();
    let room = document.create_element("div").unwrap();
    room.set_class_name("room");
    room.set_inner_html(r#"<div class="room-layer in"></div><div class="room-layer"></div>"#);
    document.body().unwrap().append_child(&room).unwrap();

    home_player_web::art::light_by(None, "C".into());
    gloo_timers::future::TimeoutFuture::new(50).await;

    let first: web_sys::HtmlElement =
        room.query_selector(".room-layer").unwrap().unwrap().dyn_into().unwrap();
    let held = first.style().get_property_value("--a1").unwrap();
    assert!(!held.is_empty(), "outgoing layer would follow the root and not fade");
    assert_ne!(held, palette_from_name("C").base);
    room.remove();
}
