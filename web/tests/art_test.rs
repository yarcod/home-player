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
