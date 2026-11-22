//! The remote's ≡ key, the Home Assistant screen and the overlay window's menus.

use home_player_web::api::HaEntity;
use home_player_web::components::context_menu::{
    has_resume_point, offers_info, offers_prepare, opens_menu, primary_label, watched_label, watched_target,
    ContextMenu,
};
use leptos::*;
use wasm_bindgen::JsCast;
use home_player_web::components::home_assistant::{replace_entity, state_label};
use home_player_web::components::system_overlay::{overlay_input, OverlayInput, OverlayMode};
use home_player_web::dom_nav::grid_index;
use home_player_web::model::{Action, ActionType, Item, ItemType};
use home_player_web::nav::Direction;
use home_player_web::sections::{Section, SECTIONS};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn item(kind: ItemType) -> Item {
    Item {
        id: "i".into(),
        title: "T".into(),
        subtitle: None,
        item_type: kind,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::Value::Null,
        action: Action { action_type: ActionType::Url, value: "u".into() },
    }
}

fn entity(domain: &str, state: &str, on: Option<bool>) -> HaEntity {
    HaEntity {
        entity_id: format!("{domain}.x"),
        name: "X".into(),
        domain: domain.into(),
        state: state.into(),
        on,
        actionable: true,
        brightness: None,
        unit: None,
    }
}

// --- context menu ---------------------------------------------------------------

#[wasm_bindgen_test]
fn context_menu_leads_with_what_select_would_do() {
    home_player_web::i18n::set_language("en");
    assert_eq!(primary_label(&item(ItemType::Movie)), "Play");
    assert_eq!(primary_label(&item(ItemType::Episode)), "Play");
    assert_eq!(primary_label(&item(ItemType::Game)), "Play");
    assert_eq!(primary_label(&item(ItemType::Series)), "Open");
    assert_eq!(primary_label(&item(ItemType::App)), "Open");
    assert_eq!(primary_label(&Item::browse_entry()), "Open");
}

#[wasm_bindgen_test]
fn context_menu_speaks_swedish() {
    home_player_web::i18n::set_language("sv");
    assert_eq!(primary_label(&item(ItemType::Movie)), "Spela upp");
    assert_eq!(primary_label(&item(ItemType::Series)), "Öppna");
    assert_eq!(primary_label(&item(ItemType::Game)), "Spela");
    assert_eq!(watched_label(true), "Markera som sedd");
    let all = menu_labels(true, true, true);
    assert_eq!(all.last().map(String::as_str), Some("Stäng"));
    home_player_web::i18n::set_language("en");
}

#[wasm_bindgen_test]
fn more_info_only_where_it_adds_something() {
    home_player_web::i18n::set_language("en");
    assert!(offers_info(&item(ItemType::Movie)));
    assert!(offers_info(&item(ItemType::Game)));
    // A series opens onto its seasons, which are its details.
    assert!(!offers_info(&item(ItemType::Series)));
    assert!(!offers_info(&Item::browse_entry()));
}

#[wasm_bindgen_test]
fn info_opens_menu() {
    home_player_web::i18n::set_language("en");
    assert!(opens_menu(Direction::Info));
    assert!(opens_menu(Direction::Menu));
    assert!(!opens_menu(Direction::Select));
}

fn jelly(kind: ItemType, played: bool, progress: Option<f64>) -> Item {
    Item {
        id: "jellyfin:movie:abc".into(),
        progress,
        metadata: serde_json::json!({ "played": played }),
        ..item(kind)
    }
}

#[wasm_bindgen_test]
fn watched_entry_flips_and_is_jellyfin_only() {
    home_player_web::i18n::set_language("en");
    assert_eq!(watched_target(&jelly(ItemType::Movie, false, None)), Some(true));
    assert_eq!(watched_target(&jelly(ItemType::Episode, true, None)), Some(false));
    assert_eq!(watched_target(&jelly(ItemType::Series, false, None)), Some(true));
    assert_eq!(watched_target(&item(ItemType::Movie)), None);
    assert_eq!(watched_target(&jelly(ItemType::Game, false, None)), None);
    assert_eq!(watched_label(true), "Mark as watched");
    assert_eq!(watched_label(false), "Mark as unwatched");
}

#[wasm_bindgen_test]
fn resume_entry_needs_a_resume_point() {
    home_player_web::i18n::set_language("en");
    assert!(has_resume_point(&jelly(ItemType::Movie, false, None), true));
    assert!(has_resume_point(&jelly(ItemType::Movie, false, Some(0.3)), false));
    assert!(!has_resume_point(&jelly(ItemType::Movie, false, None), false));
    assert!(!has_resume_point(&Item { progress: Some(0.3), ..item(ItemType::Movie) }, true));
}

fn menu_labels(on_watched: bool, on_resume: bool, on_cancel: bool) -> Vec<String> {
    menu_labels_with(on_watched, on_resume, false, on_cancel)
}

fn menu_labels_with(on_watched: bool, on_resume: bool, on_prepare: bool, on_cancel: bool) -> Vec<String> {
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    mount_to(container.clone(), move || {
        view! {
            <ContextMenu item=jelly(ItemType::Movie, false, Some(0.3))
                on_primary=Callback::new(|_| {}) on_info=Callback::new(|_| {}) on_close=Callback::new(|_| {})
                on_watched=on_watched.then(|| Callback::new(|_: bool| {}))
                on_remove_resume=on_resume.then(|| Callback::new(|_| {}))
                on_prepare=on_prepare.then(|| Callback::new(|_| {}))
                on_cancel_waking=on_cancel.then(|| Callback::new(|_| {})) />
        }
        .into_view()
    });
    let list = container.query_selector_all(".context-option").unwrap();
    let labels = (0..list.length())
        .filter_map(|i| list.item(i))
        .map(|n| n.text_content().unwrap_or_default())
        .collect();
    container.remove();
    labels
}

#[wasm_bindgen_test]
fn menu_shows_watched_entries() {
    home_player_web::i18n::set_language("en");
    let all = menu_labels(true, true, true);
    assert_eq!(
        all,
        vec![
            "Play",
            "More info",
            "Mark as watched",
            "Remove from Continue Watching",
            "Cancel waking the gaming PC",
            "Close"
        ]
    );
    assert_eq!(menu_labels(false, false, false), vec!["Play", "More info", "Close"]);
}

#[wasm_bindgen_test]
fn menu_offers_to_prepare_the_gaming_pc() {
    home_player_web::i18n::set_language("en");
    assert_eq!(
        menu_labels_with(false, false, true, false),
        vec!["Play", "More info", "Prepare the gaming PC", "Close"]
    );
}

/// Only a game that streams has a PC to prepare, and only while nothing is
/// keeping it already (then the menu offers to cancel that instead).
#[wasm_bindgen_test]
fn prepare_is_for_streamed_games_with_no_pc_kept() {
    home_player_web::i18n::set_language("en");
    let game = Item {
        action: Action { action_type: ActionType::Moonlight, value: "gaming\tElden Ring".into() },
        ..item(ItemType::Game)
    };
    assert!(offers_prepare(&game, false));
    assert!(!offers_prepare(&game, true));
    assert!(!offers_prepare(&item(ItemType::Game), false));
    let app = Item { action: game.action.clone(), ..item(ItemType::App) };
    assert!(!offers_prepare(&app, false));
}

// --- Home Assistant ---------------------------------------------------------------

#[wasm_bindgen_test]
fn home_assistant_sits_with_the_sections_before_settings() {
    home_player_web::i18n::set_language("en");
    let ha = SECTIONS.iter().position(|s| *s == Section::HomeAssistant).unwrap();
    let settings = SECTIONS.iter().position(|s| *s == Section::Settings).unwrap();
    assert_eq!(ha + 1, settings);
    assert_eq!(Section::HomeAssistant.label(), "Home Assistant");
    assert_eq!(Section::HomeAssistant.list_kind(), None);
}

#[wasm_bindgen_test]
fn tile_states_read_plainly() {
    home_player_web::i18n::set_language("en");
    assert_eq!(state_label(&entity("switch", "on", Some(true))), "On");
    assert_eq!(state_label(&entity("switch", "off", Some(false))), "Off");
    let dimmed = HaEntity { brightness: Some(40), ..entity("light", "on", Some(true)) };
    assert_eq!(state_label(&dimmed), "On · 40%");
    assert_eq!(state_label(&entity("scene", "scening", None)), "Run");
    assert_eq!(state_label(&entity("lock", "locked", Some(false))), "Locked");
    assert_eq!(state_label(&entity("cover", "open", Some(true))), "Open");
    assert_eq!(state_label(&entity("media_player", "playing", Some(true))), "Playing");
    let temp = HaEntity { unit: Some("°C".into()), actionable: false, ..entity("sensor", "21.5", None) };
    assert_eq!(state_label(&temp), "21.5 °C");
    assert_eq!(state_label(&entity("sensor", "not_home", None)), "Not home");
}

#[wasm_bindgen_test]
fn a_fresh_state_replaces_only_its_own_tile() {
    home_player_web::i18n::set_language("en");
    let mut list = vec![entity("light", "off", Some(false)), entity("switch", "off", Some(false))];
    replace_entity(&mut list, entity("light", "on", Some(true)));
    assert_eq!(list[0].on, Some(true));
    assert_eq!(list[1].on, Some(false));
}

#[wasm_bindgen_test]
fn grid_moves_by_row_and_stops_at_edges() {
    home_player_web::i18n::set_language("en");
    // 10 tiles, 4 across: rows 0-3, 4-7, 8-9.
    assert_eq!(grid_index(5, 10, 4, Direction::Up), Some(1));
    assert_eq!(grid_index(1, 10, 4, Direction::Up), None);
    assert_eq!(grid_index(1, 10, 4, Direction::Down), Some(5));
    // Down from above the short last row lands on its last tile.
    assert_eq!(grid_index(7, 10, 4, Direction::Down), Some(9));
    assert_eq!(grid_index(9, 10, 4, Direction::Down), None);
    assert_eq!(grid_index(4, 10, 4, Direction::Left), None);
    assert_eq!(grid_index(5, 10, 4, Direction::Left), Some(4));
    assert_eq!(grid_index(3, 10, 4, Direction::Right), None);
    assert_eq!(grid_index(9, 10, 4, Direction::Right), None);
}

// --- overlay window ---------------------------------------------------------------

#[wasm_bindgen_test]
fn overlay_modes_parse() {
    home_player_web::i18n::set_language("en");
    assert_eq!(OverlayMode::from_str("power"), Some(OverlayMode::Power));
    assert_eq!(OverlayMode::from_str("game"), Some(OverlayMode::Game));
    assert_eq!(OverlayMode::from_str("limit"), Some(OverlayMode::Limit));
    assert_eq!(OverlayMode::from_str("other"), None);
}

#[wasm_bindgen_test]
fn overlay_closes_on_back_and_menu_and_goes_home_on_home() {
    home_player_web::i18n::set_language("en");
    assert_eq!(overlay_input(Direction::Back), Some(OverlayInput::Close));
    assert_eq!(overlay_input(Direction::Menu), Some(OverlayInput::Close));
    assert_eq!(overlay_input(Direction::Home), Some(OverlayInput::Home));
    assert_eq!(overlay_input(Direction::Select), Some(OverlayInput::Activate));
    assert_eq!(overlay_input(Direction::Left), Some(OverlayInput::Step));
    assert_eq!(overlay_input(Direction::PlayPause), None);
}

/// A shell bridge, and a backend, that only record what they are asked.
/// `/gaming/stream` answers with what is streamed (`stream`, JSON) and is not
/// recorded: it is what the menu reads, not something it does.
fn record_overlay_calls(close_status: u16) {
    record_overlay_calls_streaming(close_status, r#"{"item_id":"gamesync:7","title":"Elden Ring","store":{"source":"steam","title":"Steam"}}"#);
}

fn record_overlay_calls_streaming(close_status: u16, stream: &str) {
    js_sys::eval(&format!(
        r#"
        window.__calls = [];
        const said = (name) => (arg) => {{ window.__calls.push(arg === undefined ? name : name + " " + arg); return Promise.resolve(); }};
        window.__HOMEPLAYER_BRIDGE__ = {{
            capabilities: () => ["moonlight"],
            launch: said("launch"),
            hideOverlay: said("hideOverlay"),
            goHome: said("goHome"),
            bringFront: said("bringFront"),
            stopStream: said("stopStream"),
            endStream: said("endStream"),
            openStore: said("openStore"),
        }};
        window.__realFetch = window.__realFetch || window.fetch;
        window.fetch = function (input, init) {{
            const url = typeof input === "string" ? input : input.url;
            const method = (init && init.method) || (typeof input === "string" ? "GET" : input.method);
            const path = new URL(url).pathname;
            if (path === "/gaming/stream") {{
                return Promise.resolve(new Response({stream:?}, {{ status: 200, headers: {{ "Content-Type": "application/json" }} }}));
            }}
            window.__calls.push(method + " " + path);
            return Promise.resolve(new Response(null, {{ status: {close_status} }}));
        }};
        "#
    ))
    .unwrap();
}

fn overlay_calls() -> Vec<String> {
    js_sys::Array::from(&js_sys::eval("window.__calls").unwrap()).iter().filter_map(|v| v.as_string()).collect()
}

fn forget_overlay_calls() {
    js_sys::eval("window.fetch = window.__realFetch; delete window.__HOMEPLAYER_BRIDGE__;").unwrap();
}

/// The overlay's page, opened on the in-game menu as the shell opens it.
async fn game_menu() -> web_sys::HtmlElement {
    use home_player_web::components::system_overlay::SystemOverlay;
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    mount_to(container.clone(), || view! { <SystemOverlay /> });
    js_sys::eval(r#"window.__HOMEPLAYER_OVERLAY__("game")"#).unwrap();
    gloo_timers::future::TimeoutFuture::new(50).await;
    container
}

fn click(container: &web_sys::HtmlElement, testid: &str) {
    container
        .query_selector(&format!("[data-testid={testid}]"))
        .unwrap()
        .unwrap_or_else(|| panic!("no {testid}"))
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
}

#[wasm_bindgen_test]
async fn the_game_menu_offers_quitting_and_steers_by_remote() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    let buttons = menu.query_selector_all(".game-menu button").unwrap();
    let navs: Vec<String> = (0..buttons.length())
        .filter_map(|i| buttons.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|e| e.get_attribute("data-nav").unwrap_or_default())
        .collect();
    assert_eq!(navs, vec!["resume", "home", "quit", "vol-down", "vol-up", "power"]);
    let quit = menu.query_selector("[data-testid=game-quit]").unwrap().unwrap();
    assert_eq!(quit.text_content().as_deref(), Some("Quit game"));
    // Back to the game stays the one the remote lands on.
    let primary = menu.query_selector(".game-menu [data-primary]").unwrap().unwrap();
    assert_eq!(primary.get_attribute("data-testid").as_deref(), Some("game-resume"));
    menu.remove();
    forget_overlay_calls();
}

#[wasm_bindgen_test]
async fn home_player_ends_the_stream_and_comes_back_as_it_was() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    click(&menu, "game-home");
    gloo_timers::future::TimeoutFuture::new(50).await;
    // The game keeps running on the PC; only the stream ends.
    assert_eq!(overlay_calls(), vec!["endStream", "bringFront"]);
    menu.remove();
    forget_overlay_calls();
}

/// Quit game asks where to go first, with the remote on going home.
#[wasm_bindgen_test]
async fn quit_game_asks_where_to_go() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert!(overlay_calls().is_empty(), "nothing is quit before it is confirmed");
    let dialog = menu.query_selector("[data-testid=quit-confirm]").unwrap().expect("the confirm");
    assert!(dialog.text_content().unwrap().contains("Quit Elden Ring?"));
    let buttons = dialog.query_selector_all("button").unwrap();
    let choices: Vec<(String, String)> = (0..buttons.length())
        .filter_map(|i| buttons.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|e| (e.get_attribute("data-nav").unwrap_or_default(), e.text_content().unwrap_or_default()))
        .collect();
    assert_eq!(
        choices,
        vec![
            ("library".to_string(), "Quit to Steam".to_string()),
            ("home".to_string(), "Quit to Home Player".to_string()),
            ("cancel".to_string(), "Cancel".to_string()),
        ]
    );
    let primary = dialog.query_selector("[data-primary]").unwrap().unwrap();
    assert_eq!(primary.get_attribute("data-testid").as_deref(), Some("quit-home"));
    assert!(menu.query_selector(".game-menu").unwrap().is_none(), "the dialog takes the menu's place");
    menu.remove();
    forget_overlay_calls();
}

#[wasm_bindgen_test]
async fn quit_to_home_player_closes_it_on_the_pc_then_ends_the_stream() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    click(&menu, "quit-home");
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert_eq!(overlay_calls(), vec!["POST /gaming/close", "endStream", "bringFront"]);
    menu.remove();
    forget_overlay_calls();
}

#[wasm_bindgen_test]
async fn quit_game_that_would_not_close_still_comes_back() {
    home_player_web::i18n::set_language("en");
    // Out is what was asked for; the game left running is what the next
    // launch's "Quit it and play" is for.
    record_overlay_calls(502);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    click(&menu, "quit-home");
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert_eq!(overlay_calls(), vec!["POST /gaming/close", "endStream", "bringFront"]);
    menu.remove();
    forget_overlay_calls();
}

/// The shell ends the stream and has the homescreen open the library.
#[wasm_bindgen_test]
async fn quit_to_the_library_closes_the_game_then_opens_its_store() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    click(&menu, "quit-library");
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert_eq!(overlay_calls(), vec!["POST /gaming/close", "openStore steam"]);
    menu.remove();
    forget_overlay_calls();
}

/// A game still running would be in the library's way: home, as for a quit.
#[wasm_bindgen_test]
async fn quit_to_the_library_goes_home_if_the_game_would_not_close() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(502);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    click(&menu, "quit-library");
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert_eq!(overlay_calls(), vec!["POST /gaming/close", "endStream", "bringFront"]);
    menu.remove();
    forget_overlay_calls();
}

#[wasm_bindgen_test]
async fn cancel_and_back_return_to_the_menu() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls(204);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    click(&menu, "quit-cancel");
    assert!(menu.query_selector("[data-testid=quit-confirm]").unwrap().is_none());
    assert!(menu.query_selector(".game-menu").unwrap().is_some());
    click(&menu, "game-quit");
    js_sys::eval(r#"window.__HOMEPLAYER_INPUT__({dir: "back", source: "key"})"#).unwrap();
    gloo_timers::future::TimeoutFuture::new(50).await;
    assert!(menu.query_selector(".game-menu").unwrap().is_some(), "Back leaves the dialog, not the overlay");
    assert!(overlay_calls().is_empty(), "{:?}", overlay_calls());
    menu.remove();
    forget_overlay_calls();
}

/// A PC classic has no library to go back to; a game not known is still named.
#[wasm_bindgen_test]
async fn no_library_where_the_game_has_none() {
    home_player_web::i18n::set_language("en");
    record_overlay_calls_streaming(204, r#"{"item_id":null,"title":null,"store":null}"#);
    let menu = game_menu().await;
    click(&menu, "game-quit");
    let dialog = menu.query_selector("[data-testid=quit-confirm]").unwrap().unwrap();
    assert!(dialog.text_content().unwrap().contains("Quit the game?"));
    assert!(dialog.query_selector("[data-testid=quit-library]").unwrap().is_none());
    assert!(dialog.query_selector("[data-testid=quit-home]").unwrap().is_some());
    menu.remove();
    forget_overlay_calls();
}

#[wasm_bindgen_test]
fn sections_and_tile_states_speak_swedish() {
    home_player_web::i18n::set_language("sv");
    assert_eq!(Section::Home.label(), "Hem");
    assert_eq!(state_label(&entity("switch", "on", Some(true))), "På");
    assert_eq!(state_label(&entity("lock", "locked", Some(false))), "Låst");
}

#[wasm_bindgen_test]
async fn the_game_menu_speaks_swedish_and_follows_the_language() {
    home_player_web::i18n::init("http://127.0.0.1:1");
    home_player_web::i18n::set_language("sv");
    record_overlay_calls(204);
    let menu = game_menu().await;
    let quit = menu.query_selector("[data-testid=game-quit]").unwrap().unwrap();
    assert_eq!(quit.text_content().as_deref(), Some("Avsluta spelet"));
    let resume = menu.query_selector("[data-testid=game-resume]").unwrap().unwrap();
    assert_eq!(resume.text_content().as_deref(), Some("Tillbaka till spelet"));
    home_player_web::i18n::set_language("en");
    assert_eq!(quit.text_content().as_deref(), Some("Quit game"));
    menu.remove();
}
