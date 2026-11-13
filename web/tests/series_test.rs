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

#[wasm_bindgen_test]
async fn episodes_and_genres_follow_a_live_language_change() {
    use home_player_web::components::series::SeriesScreen;
    use leptos::*;
    use wasm_bindgen::JsCast;
    home_player_web::i18n::set_language("en");
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let body = r#"{"series":{"id":"jellyfin:series:s","title":"S","type":"series","metadata":{"genres":["Animation"]},"action":{"type":"details","value":"x"}},
        "seasons":[{"number":1,"title":"Season 1","episodes":[
            {"id":"a","title":"S","type":"episode","metadata":{"played":true},"action":{"type":"url","value":"u"}},
            {"id":"b","title":"S","type":"episode","metadata":{"episode_number":2},"action":{"type":"url","value":"u"}}]}],
        "next_up":"b"}"#;
    js_sys::Reflect::set(&js_sys::global(), &"__seriesBody".into(), &body.into()).unwrap();
    js_sys::eval(r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.fetch = function () {
            return Promise.resolve(new Response(window.__seriesBody, { status: 200, headers: { "content-type": "application/json" } }));
        };
    "#).unwrap();
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), || {
        view! {
            <SeriesScreen base="http://b".to_string() caps=vec![] series_id="s".to_string()
                playing=Signal::derive(|| false) on_play=Callback::new(|_| {}) />
        }
    });
    TimeoutFuture::new(300).await;
    js_sys::eval("window.fetch = window.__realFetch").unwrap();
    let text_of = |selector: &str| {
        container.query_selector(selector).unwrap().expect(selector).text_content().unwrap_or_default()
    };
    assert_eq!(text_of(".hero-facts"), "Animerat");
    let headings = || {
        let list = container.query_selector_all(".episode-heading").unwrap();
        (0..list.length()).map(|i| list.item(i).unwrap().text_content().unwrap_or_default()).collect::<Vec<_>>()
    };
    assert_eq!(headings(), vec!["Avsnitt 1".to_string(), "Avsnitt 2".to_string()]);
    assert_eq!(text_of(".episode-next"), "Nästa");
    assert_eq!(text_of("[data-testid=episode-played]"), "Sedd");
    home_player_web::i18n::set_language("en");
    assert_eq!(text_of(".hero-facts"), "Animation");
    assert_eq!(headings(), vec!["Episode 1".to_string(), "Episode 2".to_string()]);
    assert_eq!(text_of(".episode-next"), "Up next");
    assert_eq!(text_of("[data-testid=episode-played]"), "Watched");
    container.remove();
}

#[wasm_bindgen_test]
fn a_season_title_home_player_made_up_follows_the_language() {
    use home_player_web::components::series::season_label;
    home_player_web::i18n::set_language("sv");
    assert_eq!(season_label("Season 2", 2, true), "Säsong 2");
    assert_eq!(season_label("Specials", 0, true), "Extramaterial");
    home_player_web::i18n::set_language("en");
    assert_eq!(season_label("Säsong 2", 2, true), "Season 2");
    assert_eq!(season_label("Specials", 0, true), "Specials");
    // A name that came from the library stays as it is, and so does a missing flag.
    assert_eq!(season_label("Book One: Water", 1, false), "Book One: Water");
}
