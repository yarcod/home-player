use home_player_web::components::volume_bar::{bar_fraction, marantz_display, VolumeBar};
use home_player_web::live::parse_receiver_volume;
use home_player_web::model::ReceiverVolume;
use leptos::SignalSet;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// The Marantz front panel's 0-98 scale, in its half steps.
#[wasm_bindgen_test]
fn shows_the_receivers_own_number() {
    home_player_web::i18n::set_language("en");
    assert_eq!(marantz_display(0.45), "45");
    assert_eq!(marantz_display(0.455), "45.5");
    assert_eq!(marantz_display(0.0), "0");
    assert_eq!(marantz_display(0.98), "98");
    // HA's float noise must not show as 45.499999.
    assert_eq!(marantz_display(0.454_999_9), "45.5");
}

/// Full bar at the receiver's top, 98.
#[wasm_bindgen_test]
fn bar_fills_to_the_receivers_maximum() {
    home_player_web::i18n::set_language("en");
    assert_eq!(bar_fraction(0.0), 0.0);
    assert!((bar_fraction(0.49) - 0.5).abs() < 1e-9);
    assert_eq!(bar_fraction(0.98), 1.0);
    assert_eq!(bar_fraction(1.2), 1.0);
}

#[wasm_bindgen_test]
fn reads_the_ws_message() {
    home_player_web::i18n::set_language("en");
    let v = parse_receiver_volume(r#"{"type":"receiver_volume","level":0.455,"muted":false}"#)
        .expect("a receiver_volume message");
    assert_eq!(v, ReceiverVolume { level: 0.455, muted: false, ..Default::default() });
    assert!(parse_receiver_volume(r#"{"type":"rows_updated"}"#).is_none());
    assert!(parse_receiver_volume("not json").is_none());
}

fn mount_container() -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

#[wasm_bindgen_test]
async fn appears_with_the_level_and_number() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let volume = leptos::create_rw_signal(None::<ReceiverVolume>);
    leptos::mount_to(container.clone(), move || leptos::view! { <VolumeBar volume=volume /> });

    let bar = container.query_selector("[data-testid='volume-bar']").unwrap().expect("bar");
    assert!(!bar.class_list().contains("shown"), "hidden until a level arrives");

    volume.set(Some(ReceiverVolume { level: 0.455, muted: false, ..Default::default() }));
    gloo_timers::future::TimeoutFuture::new(0).await;
    assert!(bar.class_list().contains("shown"));
    let number = container.query_selector("[data-testid='volume-number']").unwrap().unwrap();
    assert_eq!(number.text_content().unwrap(), "45.5");

    volume.set(Some(ReceiverVolume { level: 0.455, muted: true, ..Default::default() }));
    gloo_timers::future::TimeoutFuture::new(0).await;
    assert_eq!(number.text_content().unwrap(), "Muted");
    container.remove();
}

#[wasm_bindgen_test]
fn reads_the_limit() {
    home_player_web::i18n::set_language("en");
    let v = parse_receiver_volume(
        r#"{"type":"receiver_volume","level":0.6,"muted":false,"limit":0.6,"at_limit":true}"#,
    )
    .unwrap();
    assert!(v.at_limit);
    assert_eq!(v.limit, Some(0.6));
}

/// At the limit the bar says so, and marks where the limit is.
#[wasm_bindgen_test]
async fn at_the_limit_says_so() {
    home_player_web::i18n::set_language("en");
    let container = mount_container();
    let volume = leptos::create_rw_signal(None::<ReceiverVolume>);
    leptos::mount_to(container.clone(), move || leptos::view! { <VolumeBar volume=volume /> });
    volume.set(Some(ReceiverVolume { level: 0.6, muted: false, limit: Some(0.6), at_limit: true }));
    gloo_timers::future::TimeoutFuture::new(0).await;
    let bar = container.query_selector("[data-testid='volume-bar']").unwrap().unwrap();
    assert!(bar.class_list().contains("at-limit"));
    assert!(container.query_selector("[data-testid='volume-limit-mark']").unwrap().is_some());
    container.remove();
}
