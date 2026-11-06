use gloo_timers::future::TimeoutFuture;
use home_player_web::api::SeriesDetail;
use home_player_web::components::series::{next_episode, opening_season};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn detail(next_up: &str) -> SeriesDetail {
    let episode = |id: &str| {
        format!(r#"{{"id":"{id}","title":"S","type":"episode","action":{{"type":"url","value":"u"}}}}"#)
    };
    serde_json::from_str(&format!(
        r#"{{"series":{{"id":"jellyfin:series:s","title":"S","type":"series","action":{{"type":"details","value":"x"}}}},
             "seasons":[{{"number":1,"title":"Season 1","episodes":[{}]}},
                        {{"number":2,"title":"Season 2","episodes":[{}]}}],
             "next_up":{next_up}}}"#,
        episode("a"),
        episode("b"),
    ))
    .unwrap()
}

#[wasm_bindgen_test]
fn opens_on_the_season_of_the_next_episode() {
    assert_eq!(opening_season(&detail(r#""b""#), None), 1);
}

#[wasm_bindgen_test]
fn opens_on_the_first_season_when_everything_is_watched() {
    let mut found = detail("null");
    for season in found.seasons.iter_mut() {
        season.episodes[0].metadata = serde_json::json!({"played": true});
    }
    assert_eq!(next_episode(&found), None);
    assert_eq!(opening_season(&found, None), 0);
}

#[wasm_bindgen_test]
fn with_nothing_next_the_first_unwatched_episode_stands_in() {
    // Jellyfin reports nothing next for some series that are only part watched.
    let mut found = detail("null");
    assert_eq!(next_episode(&found).as_deref(), Some("a"));
    found.seasons[0].episodes[0].metadata = serde_json::json!({"played": true});
    found.seasons[1].episodes[0].metadata = serde_json::json!({});
    assert_eq!(next_episode(&found).as_deref(), Some("b"));
    assert_eq!(opening_season(&found, None), 1);
}

#[wasm_bindgen_test]
fn opening_season_prefers_wanted() {
    let mut found = detail(r#""b""#);
    let third = found.seasons[1].clone();
    found.seasons.push(home_player_web::api::Season { number: 3, title: "Season 3".into(), ..third });
    // Asked for by number, as an episode's page knows its season.
    assert_eq!(opening_season(&found, Some(3)), 2);
    // A season the series doesn't have falls back to the next episode's.
    assert_eq!(opening_season(&found, Some(9)), 1);
}

#[wasm_bindgen_test]
async fn a_failed_load_says_so() {
    use home_player_web::components::series::SeriesScreen;
    use leptos::*;
    use wasm_bindgen::JsCast;
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), || {
        view! {
            <SeriesScreen base="http://127.0.0.1:1".to_string() caps=vec![] series_id="s".to_string()
                playing=Signal::derive(|| false) on_play=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(200).await;
    assert!(container.query_selector("[data-testid=series-error]").unwrap().is_some());
    container.remove();
}
