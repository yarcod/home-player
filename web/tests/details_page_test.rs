use gloo_timers::future::TimeoutFuture;
use home_player_web::components::details_page::{
    default_picture, resume_label, DetailsPage, GameExtras, Picture, PlayFrom, Prompt,
};
use home_player_web::model::{Action, ActionType, Item, ItemType, LaunchSession};
use leptos::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn film(progress: Option<f64>) -> Item {
    Item {
        id: "jellyfin:movie:m".into(),
        title: "Eragon".into(),
        subtitle: None,
        item_type: ItemType::Movie,
        image_url: Some("/proxy/jellyfin/backdrop.jpg".into()),
        poster_url: Some("/proxy/jellyfin/poster.jpg".into()),
        logo_url: None,
        progress,
        metadata: serde_json::json!({"year": 2006, "runtime_minutes": 104, "description": "A farm boy finds an egg."}),
        action: Action { action_type: ActionType::Url, value: "/play/m".into() },
    }
}

fn episode() -> Item {
    Item {
        id: "jellyfin:episode:e".into(),
        title: "Severance".into(),
        subtitle: Some("S2 E3 · Who Is Alive?".into()),
        item_type: ItemType::Episode,
        image_url: Some("/proxy/jellyfin/series-backdrop.jpg".into()),
        poster_url: Some("/proxy/jellyfin/still.jpg".into()),
        logo_url: Some("/proxy/jellyfin/logo.png".into()),
        progress: None,
        metadata: serde_json::json!({
            "series_id": "abc", "season_number": 2, "episode_number": 3,
            "episode_title": "Who Is Alive?", "runtime_minutes": 50
        }),
        action: Action { action_type: ActionType::Url, value: "/play/e".into() },
    }
}

fn mount(view_fn: impl FnOnce() -> View + 'static) -> web_sys::HtmlElement {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    leptos::mount_to(container.clone(), view_fn);
    container
}

fn buttons(container: &web_sys::HtmlElement) -> Vec<web_sys::HtmlElement> {
    let list = container.query_selector_all(".details-page button").unwrap();
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
        .collect()
}

#[wasm_bindgen_test]
async fn film_page_shows_resume_and_start() {
    home_player_web::i18n::set_language("en");
    let played = Rc::new(RefCell::new(Vec::<PlayFrom>::new()));
    let sink = played.clone();
    let container = mount(move || view! {
        <DetailsPage item=film(Some(0.42)) base="http://b".to_string() from=None
            on_play=Callback::new(move |from: PlayFrom| sink.borrow_mut().push(from))
            on_close=Callback::new(|_| {}) />
    }.into_view());
    TimeoutFuture::new(50).await;

    let labels: Vec<String> = buttons(&container).iter().map(|b| b.text_content().unwrap_or_default()).collect();
    assert_eq!(labels, vec!["Resume from 43:41".to_string(), "Play from the beginning".to_string()]);

    let resume = container.query_selector("[data-nav=resume]").unwrap().expect("resume button");
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.is_same_node(Some(&resume)), "Resume must have focus");

    resume.dyn_into::<web_sys::HtmlElement>().unwrap().click();
    buttons(&container)[1].click();
    assert_eq!(*played.borrow(), vec![PlayFrom::Resume, PlayFrom::Start]);
    container.remove();
}

#[wasm_bindgen_test]
async fn film_without_progress_shows_play_only() {
    home_player_web::i18n::set_language("en");
    let container = mount(|| view! {
        <DetailsPage item=film(None) base="http://b".to_string() from=None
            on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {}) />
    }.into_view());
    TimeoutFuture::new(50).await;
    let labels: Vec<String> = buttons(&container).iter().map(|b| b.text_content().unwrap_or_default()).collect();
    assert_eq!(labels, vec!["Play".to_string()]);
    container.remove();
}

#[wasm_bindgen_test]
async fn episode_page_shows_still_and_go_to_series() {
    home_player_web::i18n::set_language("en");
    let opened = Rc::new(RefCell::new(None::<(String, Option<i32>)>));
    let sink = opened.clone();
    let container = mount(move || view! {
        <DetailsPage item=episode() base="http://b".to_string() from=None
            on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {})
            on_series=Callback::new(move |at: (String, Option<i32>)| *sink.borrow_mut() = Some(at)) />
    }.into_view());
    TimeoutFuture::new(50).await;

    let slot = container.query_selector(".details-poster img").unwrap().expect("the slot's picture");
    assert_eq!(slot.get_attribute("src").as_deref(), Some("http://b/proxy/jellyfin/still.jpg"));
    let text = container.text_content().unwrap_or_default();
    assert!(text.contains("Season 2 · Episode 3 · Who Is Alive?"), "{text}");

    let series = container.query_selector("[data-nav=series]").unwrap().expect("Go to series");
    assert_eq!(series.text_content().as_deref(), Some("Go to series"));
    series.dyn_into::<web_sys::HtmlElement>().unwrap().click();
    assert_eq!(*opened.borrow(), Some(("abc".to_string(), Some(2))));
    container.remove();
}

#[wasm_bindgen_test]
fn resume_label_formats() {
    home_player_web::i18n::set_language("en");
    assert_eq!(resume_label(Some(0.5), Some(120)).as_deref(), Some("Resume from 1:00:00"));
    assert_eq!(resume_label(Some(0.42), Some(104)).as_deref(), Some("Resume from 43:41"));
    assert_eq!(resume_label(Some(0.0), Some(120)), None);
    assert_eq!(resume_label(None, Some(120)), None);
}

#[wasm_bindgen_test]
async fn a_landscape_card_gives_a_landscape_slot_with_its_picture() {
    // A film from Continue Watching: the card showed the backdrop, so the page does too.
    let container = mount(|| view! {
        <DetailsPage item=film(Some(0.42)) base="http://b".to_string() from=None
            picture=Some(Picture { src: "http://b/proxy/jellyfin/backdrop.jpg".into(), landscape: true })
            on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {}) />
    }.into_view());
    TimeoutFuture::new(50).await;
    let page = container.query_selector(".details-page").unwrap().unwrap();
    assert!(page.class_list().contains("landscape"));
    let slot = container.query_selector(".details-poster img").unwrap().unwrap();
    assert_eq!(slot.get_attribute("src").as_deref(), Some("http://b/proxy/jellyfin/backdrop.jpg"));
    container.remove();
}

#[wasm_bindgen_test]
fn without_a_card_films_show_posters_and_episodes_stills() {
    let poster = default_picture(&film(None), "http://b").unwrap();
    assert_eq!(poster, Picture { src: "http://b/proxy/jellyfin/poster.jpg".into(), landscape: false });
    let still = default_picture(&episode(), "http://b").unwrap();
    assert_eq!(still, Picture { src: "http://b/proxy/jellyfin/still.jpg".into(), landscape: true });
}

fn game(state: &str) -> Item {
    let installed = state == "installed";
    Item {
        id: "gamesync:7".into(),
        title: "Elden Ring".into(),
        subtitle: Some("steam".into()),
        item_type: ItemType::Game,
        image_url: Some("/proxy/gamesync/backdrop.jpg".into()),
        poster_url: Some("/proxy/gamesync/poster.jpg".into()),
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({"state": state, "source": "steam", "gpu_profile": "Q-24C",
            "description": "Rise, Tarnished."}),
        action: if installed {
            Action { action_type: ActionType::Moonlight, value: "gaming\tElden Ring".into() }
        } else {
            Action { action_type: ActionType::Details, value: "gamesync:7".into() }
        },
    }
}

fn game_session(phase: &str, profile: Option<&str>) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: "gamesync:7".into(),
        phase: phase.into(),
        reason: Some("blocked by active session on gaming-2".into()),
        blocked_by: vec!["gaming-2".into()],
        action: None,
        profile: profile.map(str::to_string),
        release_at: None,
    }
}

/// A game's page with its extras; `prompted` records the prompt buttons pressed.
fn mount_game(
    item: Item,
    session: Option<LaunchSession>,
    warm: Option<&str>,
    prompted: Rc<RefCell<Vec<Prompt>>>,
) -> web_sys::HtmlElement {
    mount_game_fresh(item, session, warm, prompted, create_rw_signal(None))
}

fn mount_game_fresh(
    item: Item,
    session: Option<LaunchSession>,
    warm: Option<&str>,
    prompted: Rc<RefCell<Vec<Prompt>>>,
    fresh: RwSignal<Option<Item>>,
) -> web_sys::HtmlElement {
    let warm = warm.map(str::to_string);
    mount(move || {
        let session = create_rw_signal(session);
        let warm = create_rw_signal(warm);
        let extras = GameExtras {
            session: session.into(),
            warm_profile: warm.into(),
            on_install: Callback::new(|_| {}),
            on_cancel_install: Callback::new(|_: String| {}),
            on_source: None,
            on_profile: Callback::new(|_: String| {}),
            on_prompt: Callback::new(move |p: Prompt| prompted.borrow_mut().push(p)),
            fresh: fresh.into(),
        };
        view! {
            <DetailsPage item base="http://127.0.0.1:1".to_string() from=None
                on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {}) game=extras />
        }
        .into_view()
    })
}

#[wasm_bindgen_test]
async fn game_page_shows_mismatch_text() {
    let container = mount_game(
        game("installed"),
        Some(game_session("allocating", Some("Q-24C"))),
        Some("Q-8C"),
        Rc::default(),
    );
    TimeoutFuture::new(50).await;
    let text = container.text_content().unwrap_or_default();
    assert!(
        text.contains("This game needs a bigger share of the graphics card. The PC restarts, about 90 s."),
        "{text}"
    );
    assert!(text.contains("Getting the gaming PC ready"), "{text}");
    container.remove();
}

#[wasm_bindgen_test]
async fn game_page_with_the_same_share_says_nothing_about_restarting() {
    let container = mount_game(
        game("installed"),
        Some(game_session("ready", Some("Q-24C"))),
        Some("Q-24C"),
        Rc::default(),
    );
    TimeoutFuture::new(50).await;
    let text = container.text_content().unwrap_or_default();
    assert!(!text.contains("The PC restarts"), "{text}");
    let status = container.query_selector(".details-status").unwrap().expect("status line");
    assert_eq!(status.text_content().as_deref(), Some("Gaming PC ready"));
    container.remove();
}

#[wasm_bindgen_test]
async fn a_game_page_says_spela_not_spela_upp() {
    home_player_web::i18n::set_language("sv");
    let container = mount_game(game("installed"), None, None, Rc::default());
    TimeoutFuture::new(50).await;
    let play = container.query_selector("[data-nav=play]").unwrap().expect("Play");
    assert_eq!(play.text_content().as_deref(), Some("Spela"));
    container.remove();
    home_player_web::i18n::set_language("en");
}

#[wasm_bindgen_test]
async fn game_page_offers_play_and_the_gpu_choice() {
    let container = mount_game(game("installed"), None, None, Rc::default());
    TimeoutFuture::new(50).await;
    let play = container.query_selector("[data-nav=play]").unwrap().expect("Play");
    let active = web_sys::window().unwrap().document().unwrap().active_element().unwrap();
    assert!(active.is_same_node(Some(&play)), "Play must have focus");
    for p in ["Q-8C", "Q-12C", "Q-24C"] {
        assert!(container.query_selector(&format!("[data-nav=profile-{p}]")).unwrap().is_some(), "{p}");
    }
    let recommended = container.query_selector("[data-nav=profile-Q-24C]").unwrap().unwrap();
    assert!(recommended.class_list().contains("recommended"));
    assert!(container.query_selector("[data-nav=install]").unwrap().is_none());
    container.remove();
}

#[wasm_bindgen_test]
async fn a_game_not_installed_offers_install_and_no_play() {
    home_player_web::i18n::set_language("en");
    let container = mount_game(game("not_installed"), None, None, Rc::default());
    TimeoutFuture::new(50).await;
    assert!(container.query_selector("[data-nav=play]").unwrap().is_none());
    let install = container.query_selector("[data-nav=install]").unwrap().expect("Install");
    assert_eq!(install.text_content().as_deref(), Some("Install"));
    assert!(container.query_selector(".details-status").unwrap().is_none());
    container.remove();
}

#[wasm_bindgen_test]
async fn a_prompt_before_play_shows_on_the_page() {
    home_player_web::i18n::set_language("en");
    let prompted = Rc::new(RefCell::new(Vec::new()));
    let container = mount_game(
        game("installed"),
        Some(game_session("pending_confirmation", None)),
        None,
        prompted.clone(),
    );
    TimeoutFuture::new(50).await;
    let text = container.text_content().unwrap_or_default();
    assert!(text.contains("In use by gaming-2"), "{text}");
    let confirm = container.query_selector("[data-nav=confirm]").unwrap().expect("Suspend it");
    assert_eq!(confirm.text_content().as_deref(), Some("Suspend it"));
    confirm.dyn_into::<web_sys::HtmlElement>().unwrap().click();
    assert_eq!(*prompted.borrow(), vec![Prompt::Confirm]);
    container.remove();
}

#[wasm_bindgen_test]
async fn an_install_finishing_on_the_page_brings_play() {
    let fresh = create_rw_signal(None::<Item>);
    let container = mount_game_fresh(game("not_installed"), None, None, Rc::default(), fresh);
    TimeoutFuture::new(50).await;
    assert!(container.query_selector("[data-nav=play]").unwrap().is_none());
    fresh.set(Some(game("installed")));
    TimeoutFuture::new(20).await;
    assert!(container.query_selector("[data-nav=play]").unwrap().is_some(), "Play once installed");
    assert!(container.query_selector("[data-nav=install]").unwrap().is_none());
    container.remove();
}

#[wasm_bindgen_test]
async fn the_page_speaks_swedish() {
    home_player_web::i18n::set_language("sv");
    let container = mount(|| view! {
        <DetailsPage item=film(Some(0.42)) base="http://b".to_string() from=None
            on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {}) />
    }.into_view());
    TimeoutFuture::new(50).await;
    let labels: Vec<String> = buttons(&container).iter().map(|b| b.text_content().unwrap_or_default()).collect();
    assert_eq!(labels, vec!["Fortsätt från 43:41".to_string(), "Börja om".to_string()]);
    container.remove();
    assert_eq!(resume_label(Some(0.42), None).as_deref(), Some("Fortsätt"));
}

#[wasm_bindgen_test]
async fn the_page_follows_a_live_language_change() {
    home_player_web::i18n::set_language("en");
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    let mut item = episode();
    item.metadata["genres"] = serde_json::json!(["Animation"]);
    let container = mount(move || view! {
        <DetailsPage item=item base="http://b".to_string() from=None
            on_play=Callback::new(|_| {}) on_close=Callback::new(|_| {})
            on_series=Callback::new(|_: (String, Option<i32>)| {}) />
    }.into_view());
    TimeoutFuture::new(50).await;
    let text_of = |selector: &str| {
        container.query_selector(selector).unwrap().expect(selector).text_content().unwrap_or_default()
    };
    // Facts are built from the item's genres, outside any message.
    assert!(text_of(".hero-facts").contains("Animerat"), "{}", text_of(".hero-facts"));
    assert_eq!(text_of(".details-episode"), "Säsong 2 · Avsnitt 3 · Who Is Alive?");
    assert_eq!(text_of("[data-nav=play]"), "Spela upp");
    assert_eq!(text_of("[data-nav=series]"), "Gå till serien");
    home_player_web::i18n::set_language("en");
    assert!(text_of(".hero-facts").contains("Animation"), "{}", text_of(".hero-facts"));
    assert_eq!(text_of(".details-episode"), "Season 2 · Episode 3 · Who Is Alive?");
    assert_eq!(text_of("[data-nav=play]"), "Play");
    assert_eq!(text_of("[data-nav=series]"), "Go to series");
    container.remove();
}

#[wasm_bindgen_test]
async fn a_game_prompt_names_who_is_in_the_way_in_swedish() {
    home_player_web::i18n::set_language("sv");
    let mut session = game_session("pending_confirmation", None);
    session.blocked_by = vec!["a".into(), "b".into(), "c".into()];
    let container = mount_game(game("installed"), Some(session), None, Rc::default());
    TimeoutFuture::new(50).await;
    let text = container.text_content().unwrap_or_default();
    assert!(text.contains("Används av a, b och c"), "{text}");
    assert_eq!(
        container.query_selector("[data-nav=confirm]").unwrap().unwrap().text_content().as_deref(),
        Some("Pausa den")
    );
    container.remove();
}
