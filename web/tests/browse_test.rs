use home_player_web::components::browse::{
    browse_nav, enters_rail, flat_index, focus_at, grid_for, load_target, rail_position,
    should_fetch_more, visible_range, COLUMNS, PAGE, SOURCES,
};
use gloo_timers::future::TimeoutFuture;
use home_player_web::components::browse::{self, BarPress, BrowseScreen};
use home_player_web::components::filter_menu::{
    self, chip_label, choose, is_chosen, FilterGroup, FilterKind, FilterMenu, FilterOption, FilterState,
};
use home_player_web::model::{Action, ActionType, CardStyle, Item, ItemType, Row};
use home_player_web::nav::{move_focus, Direction, Focus};
use home_player_web::{focus_grid, focused_item, with_browse_entry};
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn game(title: &str) -> Item {
    Item {
        id: format!("gamesync:steam-{title}"),
        title: title.into(),
        subtitle: None,
        item_type: ItemType::Game,
        image_url: None,
        poster_url: None,
        logo_url: None,
        progress: None,
        metadata: serde_json::json!({"state": "not_installed", "source": "steam"}),
        action: Action { action_type: ActionType::Details, value: "x".into() },
    }
}

fn row(id: &str, n: usize) -> Row {
    Row {
        id: id.into(),
        title: id.into(),
        title_key: None,
        card_style: CardStyle::LandscapeInset,
        priority: 1,
        items: (0..n).map(|i| game(&format!("g{i}"))).collect(),
    }
}

fn focus(row: usize, col: usize) -> Focus {
    Focus { row, col, on_hero: false }
}

// --- grid shape -------------------------------------------------------------

#[wasm_bindgen_test]
fn empty_catalogue_has_an_empty_grid() {
    assert_eq!(grid_for(0).rows(), Vec::<usize>::new());
}

#[wasm_bindgen_test]
fn exact_multiple_fills_whole_rows() {
    assert_eq!(grid_for(COLUMNS * 2).rows(), vec![COLUMNS, COLUMNS]);
}

#[wasm_bindgen_test]
fn remainder_becomes_a_short_final_row() {
    assert_eq!(grid_for(COLUMNS + 2).rows(), vec![COLUMNS, 2]);
}

#[wasm_bindgen_test]
fn fewer_items_than_one_row() {
    assert_eq!(grid_for(3).rows(), vec![3]);
}

#[wasm_bindgen_test]
fn flat_index_maps_row_and_column() {
    assert_eq!(flat_index(focus(0, 0)), 0);
    assert_eq!(flat_index(focus(1, 0)), COLUMNS);
    assert_eq!(flat_index(focus(2, 3)), COLUMNS * 2 + 3);
}

// --- paging -----------------------------------------------------------------

#[wasm_bindgen_test]
fn does_not_fetch_when_everything_is_loaded() {
    assert!(!should_fetch_more(focus(0, 0), 10, 10));
}

#[wasm_bindgen_test]
fn fetches_when_focus_nears_the_last_loaded_row() {
    // 3 rows loaded, more to come: arriving at row 1 is within two rows.
    assert!(should_fetch_more(focus(1, 0), COLUMNS * 3, 500));
}

#[wasm_bindgen_test]
fn does_not_fetch_while_focus_is_far_from_the_end() {
    assert!(!should_fetch_more(focus(0, 0), COLUMNS * 10, 500));
}

#[wasm_bindgen_test]
fn a_partial_final_row_still_counts_as_a_row() {
    // 13 items with COLUMNS=6 is three rows, the last one short.
    assert!(should_fetch_more(focus(1, 0), 13, 500));
}

#[wasm_bindgen_test]
fn page_size_is_sane() {
    assert!(PAGE >= COLUMNS * 2, "a page should cover several grid rows");
    assert!(PAGE <= 200, "backend rejects limits above 200");
}

// --- navigation -------------------------------------------------------------

#[wasm_bindgen_test]
fn navigation_moves_within_the_grid() {
    let (next, _) = browse_nav(focus(0, 0), Direction::Right, COLUMNS * 3, 500);
    assert_eq!(next.col, 1);
    assert_eq!(next.row, 0);
}

#[wasm_bindgen_test]
fn navigating_down_requests_the_next_page_near_the_end() {
    let (_, fetch) = browse_nav(focus(0, 0), Direction::Down, COLUMNS * 2, 500);
    assert!(fetch);
}

#[wasm_bindgen_test]
fn navigating_in_a_fully_loaded_catalogue_never_fetches() {
    let (_, fetch) = browse_nav(focus(0, 0), Direction::Down, 12, 12);
    assert!(!fetch);
}

// --- the A to Z rail --------------------------------------------------------

#[wasm_bindgen_test]
fn focus_at_is_the_inverse_of_flat_index() {
    let at = focus_at(COLUMNS * 3 + 2);
    assert_eq!((at.row, at.col, at.on_hero), (3, 2, false));
    assert_eq!(flat_index(at), COLUMNS * 3 + 2);
}

#[wasm_bindgen_test]
fn a_jump_loads_past_its_target_so_the_view_fills() {
    assert_eq!(load_target(100, 500), 100 + PAGE);
}

#[wasm_bindgen_test]
fn a_jump_never_asks_for_more_than_exists() {
    assert_eq!(load_target(490, 500), 500);
}

#[wasm_bindgen_test]
fn right_enters_the_rail_from_the_last_column() {
    assert!(enters_rail(focus(0, COLUMNS - 1), COLUMNS * 3));
    assert!(!enters_rail(focus(0, COLUMNS - 2), COLUMNS * 3));
}

#[wasm_bindgen_test]
fn right_enters_the_rail_from_the_end_of_a_short_final_row() {
    // The last row is often short, and there is nothing else for Right to do.
    assert!(enters_rail(focus(1, 1), COLUMNS + 2));
    assert!(!enters_rail(focus(1, 0), COLUMNS + 2));
}

#[wasm_bindgen_test]
fn the_focused_card_decides_the_letter_while_it_is_in_view() {
    assert_eq!(rail_position(50, Some((48, 71))), 50);
}

#[wasm_bindgen_test]
fn scrolling_the_focused_card_away_hands_the_letter_to_what_is_on_screen() {
    assert_eq!(rail_position(5, Some((120, 143))), 120);
    assert_eq!(rail_position(300, Some((120, 143))), 120);
}

#[wasm_bindgen_test]
fn without_a_scroll_to_go_on_the_focused_card_decides() {
    assert_eq!(rail_position(50, None), 50);
}

#[wasm_bindgen_test]
fn visible_range_counts_rows_mostly_on_screen() {
    // Rows 300px apart starting at 24px, 900px of view.
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 300), Some((0, COLUMNS * 3 - 1)));
    // Row 0's middle (174) has gone by 200, and row 3's (1074) has arrived by 1100.
    assert_eq!(visible_range(200.0, 900.0, 24.0, 300.0, 300), Some((COLUMNS, COLUMNS * 4 - 1)));
}

#[wasm_bindgen_test]
fn visible_range_stops_at_what_is_loaded() {
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 8), Some((0, 7)));
}

#[wasm_bindgen_test]
fn visible_range_of_nothing_is_nothing() {
    assert_eq!(visible_range(0.0, 900.0, 24.0, 300.0, 0), None);
    assert_eq!(visible_range(0.0, 900.0, 24.0, 0.0, 8), None);
}

// --- filters ----------------------------------------------------------------

#[wasm_bindgen_test]
fn source_chips_lead_with_all() {
    assert_eq!(SOURCES[0].0, "", "the first chip must be the unfiltered one");
    assert_eq!(SOURCES[0].1, "All");
}

#[wasm_bindgen_test]
fn source_chips_cover_the_installable_stores() {
    let values: Vec<&str> = SOURCES.iter().map(|(v, _)| *v).collect();
    assert!(values.contains(&"steam"));
    assert!(values.contains(&"epic"));
}

#[wasm_bindgen_test]
fn source_chips_cover_the_games_with_no_store() {
    let values: Vec<&str> = SOURCES.iter().map(|(v, _)| *v).collect();
    assert!(values.contains(&"local"));
    assert!(values.contains(&"retro"));
}

// --- the catalogue entry is a real, navigable item --------------------------

#[wasm_bindgen_test]
fn browse_entry_is_appended_to_the_games_row() {
    let rows = vec![row("games", 2), row("continue-watching", 3)];
    let out = with_browse_entry(rows);
    let games = out.iter().find(|r| r.id == "games").unwrap();
    assert_eq!(games.items.len(), 3, "entry appended");
    assert!(games.items.last().unwrap().is_browse_entry());
    // Other rows are untouched.
    assert_eq!(out.iter().find(|r| r.id == "continue-watching").unwrap().items.len(), 3);
}

#[wasm_bindgen_test]
fn browse_entry_is_last_so_it_sits_after_your_games() {
    let out = with_browse_entry(vec![row("games", 3)]);
    let items = &out[0].items;
    assert!(items.last().unwrap().is_browse_entry());
    assert!(!items[0].is_browse_entry());
}

#[wasm_bindgen_test]
fn no_games_row_means_no_entry() {
    let out = with_browse_entry(vec![row("continue-watching", 2)]);
    assert!(out.iter().all(|r| r.items.iter().all(|i| !i.is_browse_entry())));
}

#[wasm_bindgen_test]
fn the_entry_is_reachable_by_the_focus_grid() {
    // The bug this guards: the grid is built from row.items, so an entry
    // rendered outside that list has no coordinate and arrows can never
    // land on it.
    let rows = with_browse_entry(vec![row("games", 2)]);
    let grid = focus_grid(&rows);
    assert_eq!(grid.rows(), vec![3]);

    let last = Focus { row: 0, col: 2, on_hero: false };
    assert!(focused_item(&rows, last, None).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn arrowing_right_off_the_last_game_reaches_the_entry() {
    let rows = with_browse_entry(vec![row("games", 2)]);
    let grid = focus_grid(&rows);
    let at_last_game = Focus { row: 0, col: 1, on_hero: false };
    let next = move_focus(&grid, at_last_game, Direction::Right);
    assert!(focused_item(&rows, next, None).unwrap().is_browse_entry());
}

#[wasm_bindgen_test]
fn an_empty_games_row_is_just_the_entry() {
    let rows = with_browse_entry(vec![row("games", 0)]);
    assert_eq!(focus_grid(&rows).rows(), vec![1]);
    let only = Focus { row: 0, col: 0, on_hero: false };
    assert!(focused_item(&rows, only, None).unwrap().is_browse_entry());
}

// --- the requests overflow sentinel -----------------------------------------

fn overflow_item(row_id: &str) -> Item {
    let raw = format!(
        r#"{{"id":"requests:overflow:{row_id}","title":"Requests","type":"upcoming",
            "metadata":{{"count":3,"row_id":"{row_id}"}},
            "action":{{"type":"details","value":"x"}}}}"#
    );
    serde_json::from_str(&raw).expect("item parses")
}

#[wasm_bindgen_test]
fn the_overflow_sentinel_is_recognised() {
    assert!(overflow_item("upcoming-movies").is_requests_overflow());
    assert!(!game("Portal").is_requests_overflow());
}

#[wasm_bindgen_test]
fn the_browse_entry_is_not_the_requests_overflow() {
    // Two sentinels, two destinations; confusing them would open the wrong one.
    assert!(!Item::browse_entry().is_requests_overflow());
    assert!(!overflow_item("upcoming-movies").is_browse_entry());
}

#[wasm_bindgen_test]
fn the_sentinel_knows_which_media_it_covers() {
    assert_eq!(overflow_item("upcoming-movies").overflow_media(), "movie");
    assert_eq!(overflow_item("upcoming-episodes").overflow_media(), "series");
}

#[wasm_bindgen_test]
fn an_overflow_without_a_row_id_defaults_to_movies() {
    let raw = r#"{"id":"requests:overflow","title":"Requests","type":"upcoming",
                  "metadata":{},"action":{"type":"details","value":"x"}}"#;
    let item: Item = serde_json::from_str(raw).unwrap();
    assert_eq!(item.overflow_media(), "movie");
}

#[wasm_bindgen_test]
fn the_sentinel_is_navigable_like_any_other_card() {
    // The bug that made "Browse library" unreachable: a sentinel rendered as
    // decoration has no grid coordinate to land on.
    let mut rows = vec![row("upcoming-movies", 2)];
    rows[0].items.push(overflow_item("upcoming-movies"));
    let grid = focus_grid(&rows);
    assert_eq!(grid.rows(), vec![3]);

    let last = Focus { row: 0, col: 2, on_hero: false };
    assert!(focused_item(&rows, last, None).unwrap().is_requests_overflow());
}

#[wasm_bindgen_test]
fn requests_url_carries_media_and_paging() {
    let url = home_player_web::api::requests_url("http://x:9600/", "series", 20, 40);
    assert!(url.starts_with("http://x:9600/requests?"));
    assert!(url.contains("media=series"));
    assert!(url.contains("limit=20"));
    assert!(url.contains("offset=40"));
}

#[wasm_bindgen_test]
fn scrollers_of_glowing_controls_leave_room_for_the_glow() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(SCSS.contains("@mixin glow-room"));
    for selector in [".browse-chips {", ".series-seasons {", ".subtitle-options, .audio-options {"] {
        let rule = SCSS.split(selector).nth(1).expect(selector).split('}').next().unwrap();
        assert!(rule.contains("@include glow-room"), "{selector}");
    }
}

#[wasm_bindgen_test]
fn glow_room_survives_the_box_sizing_and_panel_clip() {
    const SCSS: &str = include_str!("../styles/app.scss");
    let rule = |sel: &str| SCSS.split(sel).nth(1).expect(sel).split('}').next().unwrap().to_string();
    // border-box: the 14rem of padding must not eat the 50vh cap.
    assert!(rule(".subtitle-options, .audio-options {").contains("calc(50vh + 14rem)"));
    // chips and episodes get inline room too.
    assert!(rule(".browse-chips {").contains("glow-room(true)"));
    assert!(rule(".series-episodes {").contains("padding: 4rem 5rem 8rem 4rem"));
    // inside the 5rem-padded panel the glow is tightened to fit.
    assert!(SCSS.contains(".overlay-panel .hero-btn.focused"));
}

// --- the filter menu's rules ------------------------------------------------

fn option(value: &str, label: &str) -> FilterOption {
    FilterOption { value: value.into(), label: label.into() }
}

fn filter_groups() -> Vec<FilterGroup> {
    vec![
        FilterGroup { key: "installed".into(), kind: FilterKind::Toggle, options: vec![option("true", "Installed")] },
        FilterGroup {
            key: "source".into(),
            kind: FilterKind::OneOf,
            options: vec![option("", "All"), option("steam", "Steam"), option("epic", "Epic")],
        },
    ]
}

#[wasm_bindgen_test]
fn a_toggle_is_set_by_choosing_it_and_cleared_by_choosing_it_again() {
    let groups = filter_groups();
    let on = choose(&FilterState::new(), &groups[0], "true");
    assert_eq!(on.get("installed").map(String::as_str), Some("true"));
    assert!(choose(&on, &groups[0], "true").is_empty());
}

#[wasm_bindgen_test]
fn one_of_replaces_the_choice_and_all_removes_it() {
    let groups = filter_groups();
    let steam = choose(&FilterState::new(), &groups[1], "steam");
    let epic = choose(&steam, &groups[1], "epic");
    assert_eq!(epic.get("source").map(String::as_str), Some("epic"));
    // Choosing what's already chosen keeps it: only a toggle undoes itself.
    assert_eq!(choose(&epic, &groups[1], "epic"), epic);
    assert!(choose(&epic, &groups[1], "").is_empty());
}

#[wasm_bindgen_test]
fn choosing_in_one_group_leaves_the_others_alone() {
    let groups = filter_groups();
    let both = choose(&choose(&FilterState::new(), &groups[0], "true"), &groups[1], "steam");
    assert_eq!(both.len(), 2);
    assert_eq!(choose(&both, &groups[1], "").len(), 1);
}

#[wasm_bindgen_test]
fn all_counts_as_chosen_while_its_group_is_unset() {
    let groups = filter_groups();
    let none = FilterState::new();
    assert!(is_chosen(&none, &groups[1], ""));
    assert!(!is_chosen(&none, &groups[1], "steam"));
    assert!(!is_chosen(&none, &groups[0], "true"));
    let steam = choose(&none, &groups[1], "steam");
    assert!(is_chosen(&steam, &groups[1], "steam"));
    assert!(!is_chosen(&steam, &groups[1], ""));
}

#[wasm_bindgen_test]
fn the_chip_says_what_is_active_in_the_menus_order() {
    home_player_web::i18n::set_language("en");
    let groups = filter_groups();
    assert_eq!(chip_label(&groups, &FilterState::new()), "Filters");
    let installed_steam = choose(&choose(&FilterState::new(), &groups[1], "steam"), &groups[0], "true");
    assert_eq!(chip_label(&groups, &installed_steam), "Installed · Steam");
}

#[wasm_bindgen_test]
fn a_filter_the_menu_does_not_list_is_still_shown_on_the_chip() {
    // A store flare can open the list on a store the menu has no entry for, and
    // a filtered list must never read as the whole library.
    let groups = filter_groups();
    let mut state = FilterState::new();
    state.insert("source".into(), "gog".into());
    assert_eq!(chip_label(&groups, &state), "gog");
}

// --- the filter menu on the games list --------------------------------------

/// Answer every fetch with `count` games and remember what was asked for.
fn stub_catalogue(count: usize) {
    js_sys::eval(&format!(
        r#"
        window.__realFetch = window.__realFetch || window.fetch;
        window.__fetched = [];
        window.fetch = function (input) {{
            const url = typeof input === "string" ? input : input.url;
            window.__fetched.push(url);
            const items = Array.from({{ length: {count} }}, (_, i) => ({{
                id: "gamesync:g" + i, title: "G" + i, type: "game", metadata: {{}},
                action: {{ type: "details", value: "x" }},
            }}));
            return Promise.resolve(new Response(JSON.stringify({{ total: items.length, items }}), {{
                status: 200, headers: {{ "content-type": "application/json" }},
            }}));
        }};
        "#
    ))
    .unwrap();
}

fn fetched() -> Vec<String> {
    let list = js_sys::eval("window.__fetched").unwrap();
    js_sys::Array::from(&list).iter().filter_map(|v| v.as_string()).collect()
}

fn unstub_fetch() {
    js_sys::eval("window.fetch = window.__realFetch;").unwrap();
}

async fn settle() {
    TimeoutFuture::new(40).await;
}

/// English unless a test says otherwise: the language is global to the binary.
fn new_container() -> web_sys::HtmlElement {
    home_player_web::i18n::set_language("en");
    let doc = web_sys::window().unwrap().document().unwrap();
    let container = doc.create_element("div").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap();
    doc.body().unwrap().append_child(&container).unwrap();
    container
}

fn mount_games(initial_source: &str) -> web_sys::HtmlElement {
    let container = new_container();
    let initial_source = initial_source.to_string();
    leptos::mount_to(container.clone(), move || {
        let items = create_rw_signal(Vec::<Item>::new());
        let total = create_rw_signal(0usize);
        let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: false });
        view! {
            <BrowseScreen base="http://b".to_string() caps=vec![]
                items total focus requests_media=None initial_source
                stores=vec![("steam".to_string(), "Steam Big Picture".to_string())]
                on_open_store=Callback::new(|_: String| {})
                on_activate=Callback::new(|_| {}) />
        }
    });
    container
}

fn mount_library() -> web_sys::HtmlElement {
    let container = new_container();
    leptos::mount_to(container.clone(), || {
        let items = create_rw_signal(Vec::<Item>::new());
        let total = create_rw_signal(0usize);
        let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: false });
        view! {
            <BrowseScreen base="http://b".to_string() caps=vec![]
                items total focus requests_media=None library_kind=Some("movie".to_string())
                on_activate=Callback::new(|_| {}) />
        }
    });
    container
}

fn find(container: &web_sys::HtmlElement, selector: &str) -> Option<web_sys::Element> {
    container.query_selector(selector).unwrap()
}

fn chip_text(container: &web_sys::HtmlElement) -> String {
    find(container, ".filter-chip").unwrap().text_content().unwrap_or_default().trim().to_string()
}

fn focused() -> web_sys::Element {
    web_sys::window().unwrap().document().unwrap().active_element().unwrap()
}

fn focused_text() -> String {
    focused().text_content().unwrap_or_default().trim().to_string()
}

fn focused_is(selector: &str) -> bool {
    focused().matches(selector).unwrap()
}

/// From a mounted list up over the store row onto the filter chip and into its
/// menu, as the remote goes. Only for a list with no Open button in the way.
async fn open_menu() {
    assert!(browse::enter_bar(), "the bar must take focus");
    assert!(focused_is(".browse-chip"), "the store row comes first");
    browse::bar_press(Direction::Up);
    assert!(focused_is(".filter-chip"));
    assert_eq!(browse::bar_press(Direction::Select), BarPress::Stayed);
    settle().await;
    assert!(filter_menu::is_open(), "Select on the chip opens the menu");
}

fn press_chip(container: &web_sys::HtmlElement, label: &str) {
    find(container, &format!("[data-nav=chip-{label}]"))
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .click();
}

#[wasm_bindgen_test]
async fn games_keep_their_store_row_and_add_a_right_hand_filter_chip() {
    stub_catalogue(0);
    let container = mount_games("");
    settle().await;
    let chips = find(&container, "[data-testid=browse-chips]").expect("the store row stays");
    let labels: Vec<String> = (0..chips.children().length())
        .map(|i| chips.children().item(i).unwrap().text_content().unwrap().trim().to_string())
        .collect();
    assert_eq!(labels, SOURCES.iter().map(|(_, l)| l.to_string()).collect::<Vec<_>>());
    assert!(find(&container, ".browse-header .filter-chip").is_some());
    assert_eq!(chip_text(&container), "Filters");
    let chip = find(&container, ".filter-chip").unwrap();
    assert_eq!(chip.last_element_child().unwrap().tag_name().to_lowercase(), "svg", "the arrow ends the chip");
    assert!(find(&container, ".filter-menu").is_none(), "shut until asked for");
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn the_media_lists_keep_their_row_of_chips() {
    stub_catalogue(0);
    let container = mount_library();
    settle().await;
    assert!(find(&container, "[data-testid=browse-chips]").is_some());
    assert!(find(&container, ".filter-chip").is_none());
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn choosing_installed_filters_the_list_and_leaves_the_menu_open() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    assert_eq!(fetched().len(), 1);
    assert!(!fetched()[0].contains("installed"));

    open_menu().await;
    assert_eq!(focused_text(), "Installed");
    filter_menu::press(Direction::Select);
    settle().await;

    assert_eq!(chip_text(&container), "Installed");
    let asked = fetched();
    assert_eq!(asked.len(), 2, "one reload for one choice: {asked:?}");
    assert!(asked[1].contains("installed=true"), "{}", asked[1]);
    assert!(filter_menu::is_open(), "the menu stays up for the next filter");
    // The list arriving must not take focus off what was just chosen.
    assert_eq!(focused_text(), "Installed");
    assert!(focused_is(".active"));

    filter_menu::close();
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn the_store_and_installed_filters_combine() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    press_chip(&container, "Steam");
    settle().await;
    find(&container, ".filter-chip").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap().click();
    settle().await;
    assert_eq!(focused_text(), "Installed");
    filter_menu::press(Direction::Select);
    settle().await;

    assert_eq!(chip_text(&container), "Installed");
    let last = fetched().pop().unwrap();
    assert!(last.contains("source=steam") && last.contains("installed=true"), "{last}");
    assert_eq!(find(&container, ".browse-title").unwrap().text_content().unwrap(), "Steam library");

    // And the other way round: a store chosen after Installed keeps it.
    filter_menu::close();
    press_chip(&container, "Epic");
    settle().await;
    let last = fetched().pop().unwrap();
    assert!(last.contains("source=epic") && last.contains("installed=true"), "{last}");

    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn arriving_from_a_store_flare_starts_filtered_with_a_single_load() {
    stub_catalogue(3);
    let container = mount_games("steam");
    settle().await;
    assert!(find(&container, "[data-nav=chip-Steam]").unwrap().matches(".active").unwrap());
    assert_eq!(chip_text(&container), "Filters");
    let asked = fetched();
    assert_eq!(asked.len(), 1, "the seeded filter is not a change: {asked:?}");
    assert!(asked[0].contains("source=steam"));
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn a_store_shows_its_open_button() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    assert!(find(&container, "[data-testid=browse-open-store]").is_none());
    press_chip(&container, "Steam");
    settle().await;
    let open = find(&container, "[data-testid=browse-open-store]").expect("Open Steam is back");
    assert_eq!(open.text_content().unwrap().trim(), "Open Steam");
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn up_from_the_store_row_reaches_the_header_and_down_returns() {
    stub_catalogue(3);
    let container = mount_games("steam");
    settle().await;
    assert!(browse::enter_bar());
    assert!(focused_is("[data-nav=chip-Steam]"), "Up from the list lands on the store in use");
    browse::bar_press(Direction::Up);
    assert!(focused_is("[data-testid=browse-open-store]"));
    browse::bar_press(Direction::Right);
    assert!(focused_is(".filter-chip"));
    browse::bar_press(Direction::Down);
    assert!(focused_is("[data-nav=chip-Steam]"));
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn right_from_the_store_button_lands_on_the_chip() {
    stub_catalogue(3);
    let container = mount_games("steam");
    settle().await;
    find(&container, "[data-testid=browse-open-store]")
        .unwrap()
        .dyn_into::<web_sys::HtmlElement>()
        .unwrap()
        .focus()
        .unwrap();
    assert_eq!(browse::bar_press(Direction::Right), BarPress::Stayed);
    assert!(focused_is(".filter-chip"));
    browse::bar_press(Direction::Left);
    assert!(focused_is("[data-testid=browse-open-store]"));
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn a_filter_matching_nothing_can_still_be_undone() {
    stub_catalogue(0);
    let container = mount_games("steam");
    settle().await;
    assert!(browse::enter_bar(), "an empty list must not strand the remote");
    assert!(focused_is("[data-nav=chip-Steam]"));
    browse::bar_press(Direction::Left);
    browse::bar_press(Direction::Select);
    settle().await;
    assert!(!fetched().pop().unwrap().contains("source="));

    // Installed, too, can be taken back off an empty list.
    browse::bar_press(Direction::Up);
    browse::bar_press(Direction::Select);
    settle().await;
    filter_menu::press(Direction::Select);
    settle().await;
    assert!(fetched().pop().unwrap().contains("installed=true"));
    filter_menu::press(Direction::Select);
    settle().await;
    assert_eq!(chip_text(&container), "Filters");
    assert!(!fetched().pop().unwrap().contains("installed"));
    filter_menu::close();
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn back_shuts_the_menu_and_only_the_menu() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    open_menu().await;
    filter_menu::press(Direction::Back);
    assert!(!filter_menu::is_open());
    assert!(find(&container, ".filter-menu").is_none());
    assert!(focused_is(".filter-chip"), "focus goes back where it came from");
    assert!(find(&container, "[data-testid=browse-screen]").is_some());
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn left_shuts_the_menu_and_stays_on_the_chip_with_nothing_beside_it() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    open_menu().await;
    filter_menu::press(Direction::Left);
    assert!(!filter_menu::is_open());
    assert!(find(&container, ".filter-menu").is_none());
    assert!(focused_is(".filter-chip"), "nothing to its left, so focus stays on the chip");
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn left_shuts_the_menu_onto_the_store_button_beside_it() {
    stub_catalogue(3);
    let container = mount_games("steam");
    settle().await;
    assert!(browse::enter_bar());
    browse::bar_press(Direction::Up);
    browse::bar_press(Direction::Right);
    assert!(focused_is(".filter-chip"));
    browse::bar_press(Direction::Select);
    settle().await;
    assert!(filter_menu::is_open());
    filter_menu::press(Direction::Left);
    assert!(!filter_menu::is_open());
    assert!(focused_is("[data-testid=browse-open-store]"), "Left goes on to what is left of the chip");
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn the_menu_works_by_pointer_too() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    let click = |selector: &str| {
        find(&container, selector).unwrap().dyn_into::<web_sys::HtmlElement>().unwrap().click();
    };
    click(".filter-chip");
    settle().await;
    assert!(filter_menu::is_open());
    click(".filter-option[data-nav=filter-installed-true]");
    settle().await;
    assert_eq!(chip_text(&container), "Installed");
    assert!(filter_menu::is_open());
    click(".filter-scrim");
    assert!(!filter_menu::is_open(), "clicking off it closes it");
    assert!(focused_is(".filter-chip"));
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn opening_and_moving_through_the_menu_leaves_the_grid_alone() {
    stub_catalogue(3);
    let container = mount_games("");
    settle().await;
    let cell = find(&container, ".browse-cell").expect("the list has rendered");
    open_menu().await;
    filter_menu::press(Direction::Down);
    filter_menu::press(Direction::Back);
    settle().await;
    assert!(cell.is_connected(), "the same cards are still there");
    assert_eq!(fetched().len(), 1);
    container.remove();
    unstub_fetch();
}

#[wasm_bindgen_test]
async fn a_screen_going_away_takes_its_open_menu_with_it() {
    // Otherwise every later press would be handed to a menu that isn't there.
    let container = new_container();
    let shown = create_rw_signal(true);
    let state = create_rw_signal(FilterState::new());
    let groups = Signal::derive(filter_groups);
    leptos::mount_to(container.clone(), move || {
        view! { <div>{move || shown.get().then(|| view! { <FilterMenu groups state /> })}</div> }
    });
    find(&container, ".filter-chip").unwrap().dyn_into::<web_sys::HtmlElement>().unwrap().click();
    assert!(filter_menu::is_open());
    shown.set(false);
    assert!(!filter_menu::is_open());
    container.remove();
}

#[wasm_bindgen_test]
fn the_menu_keeps_room_for_a_focused_options_glow() {
    const SCSS: &str = include_str!("../styles/app.scss");
    assert!(SCSS.contains(".filter-menu .filter-option:focus"), "the glow is tightened to fit the panel");
    assert!(SCSS.contains(".filter-chip:focus"), "the chip glows like a chip");
}

fn text_of(container: &web_sys::HtmlElement, selector: &str) -> String {
    find(container, selector).unwrap().text_content().unwrap_or_default().trim().to_string()
}

#[wasm_bindgen_test]
async fn the_browse_screen_follows_the_language() {
    use home_player_web::i18n;
    i18n::init("http://127.0.0.1:1");
    stub_catalogue(0);
    let container = mount_games("steam");
    i18n::set_language("sv");
    settle().await;
    assert_eq!(text_of(&container, ".browse-title"), "Steam-bibliotek");
    assert_eq!(text_of(&container, ".browse-count"), "0 av 0");
    assert_eq!(text_of(&container, ".browse-open-store"), "Öppna Steam");
    assert_eq!(text_of(&container, ".filter-chip"), "Filter");
    assert_eq!(text_of(&container, "[data-nav=chip-All]"), "Alla");
    i18n::set_language("en");
    settle().await;
    assert_eq!(text_of(&container, ".browse-title"), "Steam library");
    assert_eq!(text_of(&container, ".browse-count"), "0 of 0");
    assert_eq!(text_of(&container, ".browse-open-store"), "Open Steam");
    assert_eq!(text_of(&container, ".filter-chip"), "Filters");
    assert_eq!(text_of(&container, "[data-nav=chip-All]"), "All");
    container.remove();
    unstub_fetch();
}
