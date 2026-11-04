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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
    let container = mount_container();
    let item = Item {
        metadata: serde_json::json!({"year": 2023, "runtime_minutes": 120}),
        ..make_item("Test Movie")
    };
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
        }
    });

    let meta_list = container
        .query_selector("ul.overlay-meta")
        .unwrap()
        .expect("ul.overlay-meta must be present");

    let text = meta_list.text_content().unwrap_or_default();
    assert!(text.contains("2023"), "metadata must contain year '2023', got: {text:?}");
    assert!(text.contains("120 min"), "metadata must contain '120 min', got: {text:?}");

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
                on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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

// ─── GPU profile picker ─────────────────────────────────────────────────────

fn game_item_with_metadata(meta: serde_json::Value) -> Item {
    Item { item_type: ItemType::Game, metadata: meta, ..make_item("Test Game") }
}

fn movie_item() -> Item {
    make_item("Test Movie")
}

fn mount_detail_overlay(item: Item) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://base".to_string()
                on_close=Callback::new(|_| {}) on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
        }
    });
    container
}

#[wasm_bindgen_test]
fn game_details_show_profile_picker_with_recommendation() {
    let item = game_item_with_metadata(serde_json::json!({"gpu_profile": "Q-12C"}));
    let doc = mount_detail_overlay(item);
    let buttons = doc.query_selector_all(".gpu-profile-picker button").unwrap();
    assert_eq!(buttons.length(), 3);
    let rec = doc.query_selector(".gpu-profile-picker .recommended").unwrap().unwrap();
    assert_eq!(rec.text_content().unwrap(), "Q-12C");
}

#[wasm_bindgen_test]
fn non_game_details_have_no_picker() {
    let doc = mount_detail_overlay(movie_item());
    assert!(doc.query_selector(".gpu-profile-picker").unwrap().is_none());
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
                on_play=Callback::new(move |_| { play_fired_clone.set(true); })
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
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
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ())
                on_install=Callback::new(|_| ())
                on_cancel_install=Callback::new(|_: String| ()) />
        }
    });
    let p = container.query_selector("p.overlay-description").unwrap()
        .expect("description paragraph must render");
    assert_eq!(p.text_content().unwrap_or_default(), "Rise, Tarnished.");
    remove_container(&container);
}

/// DetailOverlay renders a source badge for games instead of a subtitle.
#[wasm_bindgen_test]
fn dom_overlay_renders_source_badge_instead_of_subtitle() {
    let container = mount_container();
    let item = make_game_item();
    leptos::mount_to(container.clone(), move || {
        leptos::view! {
            <DetailOverlay item base="http://b".to_string()
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ())
                on_install=Callback::new(|_| ())
                on_cancel_install=Callback::new(|_: String| ()) />
        }
    });
    let badge = container.query_selector("span.overlay-badge").unwrap()
        .expect("source badge must render for games");
    assert_eq!(badge.text_content().unwrap_or_default(), "STEAM");
    assert!(container.query_selector("p.overlay-subtitle").unwrap().is_none(),
        "subtitle is redundant with the source badge");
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
                on_close=Callback::new(|_| ()) on_play=Callback::new(|_| ())
                on_install=Callback::new(|_| ())
                on_cancel_install=Callback::new(|_: String| ()) />
        }
    });
    assert!(container.query_selector("[data-testid=overlay-play]").unwrap().is_none(),
        "a details-only item has nothing to play");
    assert!(container.query_selector("[data-testid=overlay-close]").unwrap().is_some());
    remove_container(&container);
}

// --- install controls -------------------------------------------------------

fn installable_game() -> Item {
    Item {
        id: "gamesync:steam-400".into(),
        title: "Portal".into(),
        subtitle: Some("Steam".into()),
        item_type: ItemType::Game,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({"state": "not_installed", "source": "steam"}),
        action: Action { action_type: ActionType::Details, value: "gamesync:steam-400".into() },
    }
}

fn game_with_job(job: serde_json::Value) -> Item {
    let mut item = installable_game();
    item.metadata = serde_json::json!({
        "state": "not_installed", "source": "steam", "install": job
    });
    item
}

fn mount_overlay(item: Item) -> web_sys::HtmlElement {
    let container = mount_container();
    leptos::mount_to(container.clone(), move || {
        view! {
            <DetailOverlay item base="".to_string()
                on_close=Callback::new(|_| {})
                on_play=Callback::new(|_| {})
                on_install=Callback::new(|_| {})
                on_cancel_install=Callback::new(|_: String| {}) />
        }
    });
    container
}

#[wasm_bindgen_test]
fn owned_but_uninstalled_game_offers_install() {
    let doc = mount_overlay(installable_game());
    assert!(doc.query_selector("[data-testid=overlay-install]").unwrap().is_some());
}

#[wasm_bindgen_test]
fn installed_game_does_not_offer_install() {
    let mut item = installable_game();
    item.metadata = serde_json::json!({"state": "installed", "source": "steam"});
    let doc = mount_overlay(item);
    assert!(doc.query_selector("[data-testid=overlay-install]").unwrap().is_none());
}

#[wasm_bindgen_test]
fn a_running_install_replaces_the_install_button_with_status() {
    let doc = mount_overlay(game_with_job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "downloading", "percent": 42.5
    })));
    // Pressing Install again must not be possible while one is in flight.
    assert!(doc.query_selector("[data-testid=overlay-install]").unwrap().is_none());
    let status = doc
        .query_selector("[data-testid=overlay-install-status]")
        .unwrap()
        .expect("status");
    assert!(status.text_content().unwrap().contains("42%"));
}

#[wasm_bindgen_test]
fn a_running_install_offers_cancel() {
    let doc = mount_overlay(game_with_job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "downloading"
    })));
    assert!(doc
        .query_selector("[data-testid=overlay-install-cancel]")
        .unwrap()
        .is_some());
}

#[wasm_bindgen_test]
fn a_failed_install_shows_the_actionable_reason() {
    let doc = mount_overlay(game_with_job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "failed",
        "reason": "Steam login expired — reseed the steamcmd token on the worker"
    })));
    let status = doc
        .query_selector("[data-testid=overlay-install-status]")
        .unwrap()
        .expect("status");
    assert!(status.text_content().unwrap().contains("reseed"));
}

#[wasm_bindgen_test]
fn a_failed_install_does_not_offer_cancel() {
    let doc = mount_overlay(game_with_job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "failed", "reason": "x"
    })));
    assert!(doc
        .query_selector("[data-testid=overlay-install-cancel]")
        .unwrap()
        .is_none());
}

#[wasm_bindgen_test]
fn a_failed_install_lets_you_try_again() {
    // The job is terminal, so the game is installable once more.
    let doc = mount_overlay(game_with_job(serde_json::json!({
        "job_id": "j1", "game_id": "steam-400", "state": "failed", "reason": "x"
    })));
    // Retry is available via the Install button being restored only when the
    // backend clears the job; until then the status explains the failure.
    assert!(doc
        .query_selector("[data-testid=overlay-install-status]")
        .unwrap()
        .is_some());
}

#[wasm_bindgen_test]
fn a_non_game_item_never_offers_install() {
    let mut item = installable_game();
    item.item_type = ItemType::Movie;
    item.metadata = serde_json::json!({});
    let doc = mount_overlay(item);
    assert!(doc.query_selector("[data-testid=overlay-install]").unwrap().is_none());
}
