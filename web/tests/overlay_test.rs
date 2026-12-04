use home_player_web::components::overlay::metadata_lines;
use home_player_web::model::{Action, ActionType, Item, ItemType};
use leptos::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item_with(meta: serde_json::Value) -> Item {
    Item {
        id: "i".into(), title: "T".into(), subtitle: None, item_type: ItemType::Movie,
        image_url: None, poster_url: None, logo_url: None, progress: None,
        metadata: meta,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

#[wasm_bindgen_test]
fn formats_year_and_runtime() {
    home_player_web::i18n::set_language("en");
    let it = item_with(serde_json::json!({"year": 2025, "runtime_minutes": 52}));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"2025".to_string()));
    assert!(lines.contains(&"52 min".to_string()));
}

#[wasm_bindgen_test]
fn formats_status_and_air_date() {
    let it = item_with(serde_json::json!({"status": "downloaded", "air_date": "2025-03-15"}));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"downloaded".to_string()));
    assert!(lines.contains(&"2025-03-15".to_string()));
}

#[wasm_bindgen_test]
fn empty_metadata_yields_no_lines() {
    let it = item_with(serde_json::Value::Null);
    assert!(metadata_lines(&it).is_empty());
}

#[wasm_bindgen_test]
fn formats_rating_genres_and_install_state() {
    home_player_web::i18n::set_language("en");
    let it = item_with(serde_json::json!({
        "rating": 89.0, "genres": ["RPG", "Adventure"], "state": "installed"
    }));
    let lines = metadata_lines(&it);
    assert!(lines.contains(&"★ 8.9".to_string()), "{lines:?}");
    assert!(lines.contains(&"RPG · Adventure".to_string()));
    assert!(lines.contains(&"Installed".to_string()));
}

#[wasm_bindgen_test]
fn formats_not_installed_state() {
    let it = item_with(serde_json::json!({"state": "not_installed"}));
    assert!(metadata_lines(&it).contains(&"Not installed".to_string()));
}

// ─── DetailOverlay DOM tests ────────────────────────────────────────────────

use home_player_web::components::overlay::DetailOverlay;
use leptos::Callback;
use wasm_bindgen::JsCast;
use std::rc::Rc;
use std::cell::Cell;

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc
        .create_element("div")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn remove_container(container: &web_sys::HtmlElement) {
    let doc = web_sys::window().unwrap().document().unwrap();
    doc.body().unwrap().remove_child(container).unwrap();
}

fn make_item(title: &str) -> Item {
    Item {
        id: "i1".into(),
        title: title.into(),
        subtitle: None,
        item_type: ItemType::Movie,
        image_url: Some("/proxy/j/Backdrop".into()),
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

fn make_game_item() -> Item {
    Item {
        id: "gamesync:steam-1".into(),
        title: "Elden Ring".into(),
        subtitle: Some("Steam".into()),
        item_type: ItemType::Game,
        image_url: Some("/proxy/gamesync/backdrops/steam-1.jpg".into()),
        poster_url: Some("/proxy/gamesync/covers/steam-1.jpg".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({
            "description": "Rise, Tarnished.",
            "source": "steam",
            "state": "installed",
        }),
        action: Action { action_type: ActionType::Details, value: "gamesync:steam-1".into() },
    }
}

/// DetailOverlay renders the overlay scrim with data-testid="detail-overlay".
#[wasm_bindgen_test]
fn dom_overlay_renders_root() {
    let container = mount_container();
    let item = make_item("Test Movie");
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let overlay = container
        .query_selector("[data-testid='detail-overlay']")
        .unwrap()
        .expect("[data-testid='detail-overlay'] must be present");

    let cls = overlay.get_attribute("class").unwrap_or_default();
    assert!(
        cls.split_whitespace().any(|c| c == "overlay-scrim"),
        "overlay root must have class 'overlay-scrim', got: {cls:?}"
    );

    remove_container(&container);
}

/// DetailOverlay renders the item title as an h1.overlay-title.
#[wasm_bindgen_test]
fn dom_overlay_renders_title() {
    let container = mount_container();
    let item = make_item("Test Movie");
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let h1 = container
        .query_selector("h1.overlay-title")
        .unwrap()
        .expect("h1.overlay-title must be present");

    assert_eq!(h1.text_content().unwrap_or_default(), "Test Movie");

    remove_container(&container);
}

/// DetailOverlay renders subtitle when present.
#[wasm_bindgen_test]
fn dom_overlay_renders_subtitle() {
    let container = mount_container();
    let item = Item {
        subtitle: Some("Season 1 • Episode 2".into()),
        ..make_item("Show Title")
    };
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let sub = container
        .query_selector("p.overlay-subtitle")
        .unwrap()
        .expect("p.overlay-subtitle must be present when subtitle is set");

    assert_eq!(sub.text_content().unwrap_or_default(), "Season 1 • Episode 2");

    remove_container(&container);
}

/// DetailOverlay renders the Play button.
#[wasm_bindgen_test]
fn dom_overlay_renders_play_button() {
    let container = mount_container();
    let item = make_item("Test Movie");
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='overlay-play']")
        .unwrap()
        .expect("[data-testid='overlay-play'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default(), "Play");

    remove_container(&container);
}

/// DetailOverlay renders the Close button.
#[wasm_bindgen_test]
fn dom_overlay_renders_close_button() {
    let container = mount_container();
    let item = make_item("Test Movie");
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let btn = container
        .query_selector("[data-testid='overlay-close']")
        .unwrap()
        .expect("[data-testid='overlay-close'] must be present");

    assert_eq!(btn.text_content().unwrap_or_default(), "Close");

    remove_container(&container);
}

/// DetailOverlay resolves and renders the backdrop art with correct src.
#[wasm_bindgen_test]
fn dom_overlay_backdrop_src() {
    let container = mount_container();
    let item = make_item("Test Movie");
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let img = container
        .query_selector("img.overlay-art")
        .unwrap()
        .expect("img.overlay-art must be present when image_url is set");

    let src = img.get_attribute("src").expect("img.overlay-art must have src");
    assert_eq!(src, "http://base/proxy/j/Backdrop");

    remove_container(&container);
}

/// DetailOverlay renders metadata lines for year and runtime.
#[wasm_bindgen_test]
fn dom_overlay_renders_metadata_lines() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let item = Item {
        metadata: serde_json::json!({"year": 2023, "runtime_minutes": 120}),
        ..make_item("Test Movie")
    };
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
        }
    });

    let meta_list = container
        .query_selector("ul.overlay-meta")
        .unwrap()
        .expect("ul.overlay-meta must be present");

    let text = meta_list.text_content().unwrap_or_default();
    assert!(text.contains("2023"), "metadata must contain year '2023', got: {text:?}");
    assert!(text.contains("2 h"), "metadata must contain the running time, got: {text:?}");

    remove_container(&container);
}

/// DetailOverlay fires on_close callback when Close button is clicked.
#[wasm_bindgen_test]
fn callback_on_close_fires() {
    let container = mount_container();
    let item = make_item("Test Movie");
    let close_fired = Rc::new(Cell::new(false));
    let close_fired_clone = close_fired.clone();

    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(move |_| { close_fired_clone.set(true); })
                on_play=Callback::new(|_| {}) />
        }
    });

    let close_btn = container
        .query_selector("[data-testid='overlay-close']")
        .unwrap()
        .expect("[data-testid='overlay-close'] must be present");

    let html_elem = close_btn
        .dyn_into::<web_sys::HtmlElement>()
        .expect("close button must be an HtmlElement");

    html_elem.click();

    assert!(
        close_fired.get(),
        "on_close callback must fire when Close button is clicked"
    );

    remove_container(&container);
}

/// DetailOverlay fires on_play callback when Play button is clicked.
#[wasm_bindgen_test]
fn callback_on_play_fires() {
    let container = mount_container();
    let item = make_item("Test Movie");
    let play_fired = Rc::new(Cell::new(false));
    let play_fired_clone = play_fired.clone();

    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {})
                on_play=Callback::new(move |_| { play_fired_clone.set(true); }) />
        }
    });

    let play_btn = container
        .query_selector("[data-testid='overlay-play']")
        .unwrap()
        .expect("[data-testid='overlay-play'] must be present");

    let html_elem = play_btn
        .dyn_into::<web_sys::HtmlElement>()
        .expect("play button must be an HtmlElement");

    html_elem.click();

    assert!(
        play_fired.get(),
        "on_play callback must fire when Play button is clicked"
    );

    remove_container(&container);
}

/// DetailOverlay renders the description paragraph for items with metadata.description.
#[wasm_bindgen_test]
fn dom_overlay_renders_description() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ()) />
        }
    });
    let p = container.query_selector("p.overlay-description").unwrap()
        .expect("description paragraph must render");
    assert_eq!(p.text_content().unwrap_or_default(), "Rise, Tarnished.");
    remove_container(&container);
}

/// DetailOverlay hides the Play button for items with action_type Details.
#[wasm_bindgen_test]
fn dom_overlay_hides_play_for_details_only_action() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ()) />
        }
    });
    assert!(container.query_selector("[data-testid=overlay-play]").unwrap().is_none(),
        "a details-only item has nothing to play");
    assert!(container.query_selector("[data-testid=overlay-close]").unwrap().is_some());
    remove_container(&container);
}

// --- install status (shown on a game's page) -------------------------------

fn job(json: serde_json::Value) -> home_player_web::model::InstallJob {
    serde_json::from_value(json).unwrap()
}

#[wasm_bindgen_test]
fn a_running_install_says_how_far_it_is() {
    use home_player_web::components::overlay::install_status_text;
    let text = install_status_text(&job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "downloading", "percent": 42.5
    })));
    assert_eq!(text, "Installing — 42%");
}

#[wasm_bindgen_test]
fn a_failed_install_says_the_actionable_reason() {
    use home_player_web::components::overlay::install_status_text;
    let text = install_status_text(&job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "failed",
        "reason": "Steam login expired — reseed the steamcmd token on the worker"
    })));
    assert!(text.contains("reseed"), "{text}");
}

/// No game opens this overlay (a game opens its page), so it offers nothing of
/// a game's: no install, GPU share or store link.
#[wasm_bindgen_test]
fn the_overlay_has_nothing_of_a_game_s() {
    let container = mount_container();
    let mut item = make_game_item();
    item.metadata = serde_json::json!({"state": "not_installed", "source": "steam", "gpu_profile": "Q-12C"});
    leptos::mount_to(container.clone(), move || {
        view! {
            <DetailOverlay item base="".to_string()
                on_close=Callback::new(|_| {})
                on_play=Callback::new(|_| {}) />
        }
    });
    for selector in [".gpu-profile-picker", "[data-testid=overlay-install]", "[data-testid=overlay-source]"] {
        assert!(container.query_selector(selector).unwrap().is_none(), "{selector}");
    }
    remove_container(&container);
}

#[wasm_bindgen_test]
fn overlay_genres_are_said_in_the_current_language() {
    home_player_web::i18n::set_language("sv");
    let lines = metadata_lines(&item_with(serde_json::json!({"genres": ["Animation", "Anime"]})));
    assert!(lines.contains(&"Animerat · Anime".to_string()), "{lines:?}");
}

#[wasm_bindgen_test]
fn overlay_lines_and_buttons_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    let lines = metadata_lines(&item_with(serde_json::json!({"runtime_minutes": 52, "state": "not_installed"})));
    assert!(lines.contains(&"52 min".to_string()), "{lines:?}");
    assert!(lines.contains(&"Inte installerad".to_string()), "{lines:?}");
}

#[wasm_bindgen_test]
fn overlay_follows_a_live_language_change() {
    home_player_web::i18n::set_language("en");
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    let item = item_with(serde_json::json!({"genres": ["Animation"]}));
    leptos::mount_to(container.clone().unchecked_into(), move || view! {
        <DetailOverlay item=item base="http://b".to_string()
            on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {}) />
    });
    let text_of = |selector: &str| {
        container.query_selector(selector).unwrap().expect(selector).text_content().unwrap_or_default()
    };
    assert_eq!(text_of(".overlay-meta"), "Animerat");
    assert_eq!(text_of("[data-testid=overlay-play]"), "Spela upp");
    assert_eq!(text_of("[data-testid=overlay-close]"), "Stäng");
    home_player_web::i18n::set_language("en");
    assert_eq!(text_of(".overlay-meta"), "Animation");
    assert_eq!(text_of("[data-testid=overlay-play]"), "Play");
    container.remove();
}

// ─── The Godnatt prompt (system overlay) ───────────────────────────────────

use home_player_web::components::system_overlay::{goodnight_timeout_choice, OverlayMode as SystemMode};

#[wasm_bindgen_test]
fn goodnight_mode_parses() {
    assert_eq!(SystemMode::from_str("goodnight"), Some(SystemMode::Goodnight));
}

#[wasm_bindgen_test]
fn timeout_is_just_sleep() {
    assert_eq!(goodnight_timeout_choice(), "just-sleep");
}

use home_player_web::components::system_overlay::choice_still_wanted;

#[wasm_bindgen_test]
fn a_choice_is_called_off_by_the_overlay_closing_or_reopening() {
    assert!(choice_still_wanted(3, 3), "nothing happened to the overlay: sleep as chosen");
    assert!(!choice_still_wanted(3, 4), "closed (Back, Home) or opened on something else");
}
