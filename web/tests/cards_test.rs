use home_player_web::components::cards::card_image_src;
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item() -> Item {
    Item {
        id: "i".into(),
        title: "T".into(),
        subtitle: None,
        item_type: ItemType::Episode,
        image_url: Some("/proxy/j/Backdrop".into()),
        poster_url: Some("/proxy/j/Primary".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

#[wasm_bindgen_test]
fn poster_style_uses_poster_url() {
    let src = card_image_src(&item(), &CardStyle::Poster, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Primary");
}

#[wasm_bindgen_test]
fn landscape_style_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::Landscape, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}

#[wasm_bindgen_test]
fn landscape_inset_uses_image_url() {
    let src = card_image_src(&item(), &CardStyle::LandscapeInset, "http://b").unwrap();
    assert_eq!(src, "http://b/proxy/j/Backdrop");
}
