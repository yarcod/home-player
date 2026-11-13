//! The owned-catalogue browse screen.
//!
//! Kept off the homescreen deliberately: this can run to hundreds of titles,
//! and scrolling past them to reach the handful you can actually play would
//! bury the fast path.

use crate::api;
use crate::components::alpha_rail::{self, AlphaRail, Letters};
use crate::components::cards::PosterCard;
use crate::components::filter_menu::{FilterGroup, FilterKind, FilterMenu, FilterOption, FilterState};
use crate::config::Capability;
use crate::dom_nav;
use crate::i18n::t;
use crate::model::Item;
use crate::nav::{move_focus, Direction, Focus, Grid};
use crate::scroll;
use leptos::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// Cards per grid row. Fixed rather than measured: the TV is the target and a
/// reflowing grid would move focus under the user mid-navigation.
pub const COLUMNS: usize = 6;

/// One request's worth of catalogue. Large enough that a page lasts several
/// grid rows, small enough that the first paint is not waiting on hundreds.
pub const PAGE: usize = 60;

/// Sources offered as filter chips: the value, and its English name, which
/// keys the chip for remote navigation. `source_label` is what's shown.
pub const SOURCES: [(&str, &str); 5] = [
    ("", "All"),
    ("steam", "Steam"),
    ("epic", "Epic"),
    ("local", "PC classics"),
    ("retro", "Retro"),
];

/// What a source chip says.
pub fn source_label(value: &str) -> String {
    match value {
        "steam" => t::browse_source_steam(),
        "epic" => t::browse_source_epic(),
        "local" => t::browse_source_local(),
        "retro" => t::browse_source_retro(),
        _ => t::browse_source_all(),
    }
}

/// What a game card says under its name: the source, in words, for the sources
/// the browse chips know (the backend's own names for them as well).
pub fn card_source_label(source: &str) -> Option<String> {
    match source {
        "steam" | "epic" | "local" | "retro" => Some(source_label(source)),
        "retroarch" | "port" => Some(source_label("retro")),
        _ => None,
    }
}

/// The games list's menu filters. The store is chosen on the row of chips, like
/// every other list; the menu holds what goes beyond that (and later, sorting).
pub fn game_filters() -> Vec<FilterGroup> {
    vec![FilterGroup {
        key: "installed".into(),
        kind: FilterKind::Toggle,
        options: vec![FilterOption { value: "true".into(), label: t::browse_filter_installed() }],
    }]
}

/// Build the spatial-nav grid for `count` items laid out `COLUMNS` wide.
///
/// `nav::Grid` is a list of row lengths, so a uniform grid drops straight into
/// the existing `move_focus` with no new navigation code — wrap rules included.
pub fn grid_for(count: usize) -> Grid {
    if count == 0 {
        return Grid::new(vec![]);
    }
    let full = count / COLUMNS;
    let remainder = count % COLUMNS;
    let mut rows = vec![COLUMNS; full];
    if remainder > 0 {
        rows.push(remainder);
    }
    Grid::new(rows)
}

/// The flat catalogue index a (row, col) focus refers to.
pub fn flat_index(focus: Focus) -> usize {
    focus.row * COLUMNS + focus.col
}

/// Whether focus has reached deep enough to warrant fetching the next page.
///
/// Two rows of lead time: enough that the fetch usually lands before the user
/// arrives, without prefetching the whole catalogue on first paint.
pub fn should_fetch_more(focus: Focus, loaded: usize, total: usize) -> bool {
    if loaded >= total {
        return false;
    }
    let rows_loaded = loaded.div_ceil(COLUMNS);
    focus.row + 2 >= rows_loaded
}

/// The grid position of flat catalogue index `index`.
pub fn focus_at(index: usize) -> Focus {
    Focus { row: index / COLUMNS, col: index % COLUMNS, on_hero: false }
}

/// How much of a list of `total` has to be loaded to jump to `index`: that far,
/// plus a page so the view fills and paging has somewhere to pick up from.
pub fn load_target(index: usize, total: usize) -> usize {
    (index + PAGE).min(total)
}

/// Whether Right leaves the grid: from the last card in a row, which on the
/// short final row comes before the last column.
pub fn enters_rail(focus: Focus, loaded: usize) -> bool {
    let in_row = loaded.saturating_sub(focus.row * COLUMNS).min(COLUMNS);
    focus.col + 1 >= in_row
}

/// The flat indices of the rows on screen, counting a row once its middle is.
///
/// `first_top` is where row 0 starts and `pitch` the distance between rows, both
/// in the grid's scroll coordinates. `None` if there is nothing to measure.
pub fn visible_range(
    scroll_top: f64,
    view_height: f64,
    first_top: f64,
    pitch: f64,
    loaded: usize,
) -> Option<(usize, usize)> {
    if loaded == 0 || pitch <= 0.0 {
        return None;
    }
    let last_row_loaded = (loaded - 1) / COLUMNS;
    let row_at = |y: f64| (y - first_top) / pitch - 0.5;
    let first_row = (row_at(scroll_top).ceil().max(0.0) as usize).min(last_row_loaded);
    let last_row = (row_at(scroll_top + view_height).floor().max(0.0) as usize)
        .clamp(first_row, last_row_loaded);
    Some((first_row * COLUMNS, (last_row * COLUMNS + COLUMNS - 1).min(loaded - 1)))
}

/// The list position the rail should show: the focused card's while it's on
/// screen, else the top of what is. `visible` is `None` until a scroll has
/// happened that focus didn't cause.
pub fn rail_position(focused: usize, visible: Option<(usize, usize)>) -> usize {
    match visible {
        Some((first, last)) if focused < first || focused > last => first,
        _ => focused,
    }
}

/// The filters and buttons above the grid, and the A–Z rail, for remote navigation.
pub const HEADER_SCOPE: &str = ".browse-nav";
pub const RAIL_SCOPE: &str = alpha_rail::SCOPE;
/// The filter chips: a row of their own, walked with Left and Right.
pub const CHIPS_SCOPE: &str = ".browse-chips";
/// The heading's line, which holds the store's Open button when there is one,
/// and on the games list the filter chip after it, reached along it with Left
/// and Right.
pub const STORE_SCOPE: &str = ".browse-header";

/// Where a press left focus while it was in the bar above the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarPress {
    Stayed,
    BackToList,
}

/// Up from the top of the list: onto the filter in use, so the one you came
/// back up to is the one you chose. A list without filters (requests) goes to
/// the store's button if there is one. False if nothing above took focus.
pub fn enter_bar() -> bool {
    dom_nav::enter_at(CHIPS_SCOPE, ".active");
    if dom_nav::has_focus(CHIPS_SCOPE) {
        return true;
    }
    dom_nav::enter_at(STORE_SCOPE, "[data-nav]");
    dom_nav::has_focus(STORE_SCOPE)
}

/// A press while focus is in the bar. The filters are one row, so Left and Right
/// move along it and Up and Down leave it, rather than stepping along it as a
/// flat list of controls would.
pub fn bar_press(dir: Direction) -> BarPress {
    let in_store = dom_nav::has_focus(STORE_SCOPE);
    match dir {
        Direction::Select => {
            dom_nav::activate(HEADER_SCOPE);
        }
        Direction::Down if in_store => {
            dom_nav::enter_at(CHIPS_SCOPE, ".active");
            if !dom_nav::has_focus(CHIPS_SCOPE) {
                dom_nav::release(STORE_SCOPE);
                return BarPress::BackToList;
            }
        }
        Direction::Down => {
            dom_nav::release(CHIPS_SCOPE);
            return BarPress::BackToList;
        }
        Direction::Up if !in_store => {
            // Stays on the filters when there is no store button above them.
            let store = dom_nav::has_controls(STORE_SCOPE);
            if store {
                dom_nav::enter_at(STORE_SCOPE, "[data-nav]");
            }
        }
        Direction::Left | Direction::Right if !in_store => dom_nav::step(CHIPS_SCOPE, dir),
        Direction::Left | Direction::Right => dom_nav::step(STORE_SCOPE, dir),
        _ => {}
    }
    BarPress::Stayed
}

/// The backend refuses to serve more than this in one request.
const MAX_REQUEST: usize = 200;

/// How long after focus moves its smooth scroll is assumed to be still running.
/// Those scroll events are focus's own doing, and tell the rail nothing.
const FOCUS_SCROLL_MS: f64 = 600.0;

/// What part of the list is on screen in `grid`, if it can be measured.
fn measure_visible(grid: &web_sys::Element, loaded: usize) -> Option<(usize, usize)> {
    let cells = grid.children();
    let first = cells.item(0)?.get_bounding_client_rect();
    let grid_rect = grid.get_bounding_client_rect();
    let scroll_top = grid.scroll_top() as f64;
    // With a single row there is no second one to measure from, and nothing to
    // scroll either.
    let pitch = cells.item(COLUMNS as u32)?.get_bounding_client_rect().top() - first.top();
    visible_range(
        scroll_top,
        grid.client_height() as f64,
        first.top() - grid_rect.top() + scroll_top,
        pitch,
        loaded,
    )
}

/// A store's page is named for the store, as that's how you got there.
pub fn heading(is_requests: bool, source: &str) -> String {
    match (is_requests, source) {
        (true, _) => t::browse_heading_requests(),
        (_, "steam") => t::browse_heading_steam(),
        (_, "epic") => t::browse_heading_epic(),
        (_, "local") => t::browse_heading_local(),
        (_, "retro") => t::browse_heading_retro(),
        _ => t::browse_heading_library(),
    }
}

/// A media list is named for what it lists.
pub fn library_heading(kind: &str) -> String {
    if kind == "series" { t::browse_heading_all_series() } else { t::browse_heading_all_movies() }
}

/// "Steam Big Picture" is what Sunshine calls it; the button only needs "Steam".
fn store_client_name(title: &str) -> &str {
    title.strip_suffix(" Big Picture").unwrap_or(title)
}

/// `items`, `total` and `focus` are owned by `App` rather than by this
/// component: the app's single input handler drives focus here exactly as it
/// does on the homescreen, instead of the library growing a second set of key
/// handling that would drift from it.
#[component]
pub fn BrowseScreen(
    base: String,
    caps: Vec<Capability>,
    items: RwSignal<Vec<Item>>,
    total: RwSignal<usize>,
    focus: RwSignal<Focus>,
    on_activate: Callback<Item>,
    /// `None` browses the owned catalogue; `Some(media)` shows the requests
    /// held back from that row. Same grid, chips and rail either way — a
    /// second screen would mean a second set of navigation to keep in step.
    ///
    /// Not a leptos `optional` prop: that generates a setter taking the inner
    /// type, so an Option cannot be threaded through it.
    requests_media: Option<String>,
    /// `Some(kind)` lists all movies or series, with genres for its filters.
    #[prop(default = None)]
    library_kind: Option<String>,
    /// The store to open filtered to, when arriving from a game's store flare.
    #[prop(optional)]
    initial_source: String,
    /// Store clients that can be opened, as `(source, title)`.
    #[prop(optional)]
    stores: Vec<(String, String)>,
    #[prop(optional)]
    on_open_store: Option<Callback<String>>,
) -> impl IntoView {
    let is_requests = requests_media.is_some();
    let library_kind_for_title = library_kind.clone();
    let is_library = library_kind.is_some();
    let is_games = !is_requests && !is_library;
    // From the backend: unlike stores, a library's genres aren't known in advance.
    let genres = create_rw_signal(Vec::<String>::new());
    let base_for_grid = base.clone();
    // The menu's filters. The store is `source`, chosen on the chips.
    let filters = create_rw_signal(FilterState::new());
    let source = create_rw_signal(initial_source);
    let error = create_rw_signal(None::<String>);
    let loading = create_rw_signal(false);
    let resetting = create_rw_signal(false);
    let letters = create_rw_signal(Letters::new());
    // Bumped by each reset. Cards are keyed by it so a page arriving only adds
    // cards, which keeps the scroll position and doesn't refetch every image,
    // while a reset still redraws them with whatever has changed.
    let listing = create_rw_signal(0u32);
    // What's on screen, once a scroll has happened that focus didn't cause.
    let visible = create_rw_signal(None::<(usize, usize)>);
    let focus_moved_at = store_value(f64::NEG_INFINITY);
    // A request is only wanted while this is unchanged. A newer one supersedes
    // it, and closing the screen supersedes everything: `items` outlives this
    // component and must not gain a page from a list no longer on screen.
    let generation = Rc::new(Cell::new(0u32));
    {
        let generation = generation.clone();
        on_cleanup(move || generation.set(generation.get().wrapping_add(1)));
    }

    let fetch_page = {
        let base = base.clone();
        let caps = caps.clone();
        move |limit: usize, offset: usize| {
            let base = base.clone();
            let caps = caps.clone();
            let media = requests_media.clone();
            let kind = library_kind.clone();
            let src = source.get_untracked();
            let installed = filters.with_untracked(|f| f.contains_key("installed"));
            async move {
                let filter = if src.is_empty() { None } else { Some(src.as_str()) };
                match (&media, &kind) {
                    (Some(m), _) => api::fetch_requests(&base, &caps, m, limit, offset).await,
                    (_, Some(k)) => api::fetch_library(&base, &caps, k, filter, limit, offset).await,
                    _ => api::fetch_catalogue(&base, &caps, filter, None, installed, limit, offset).await,
                }
            }
        }
    };

    // Fetch one page, appending unless `reset` (a filter change starts over).
    let load = {
        let fetch_page = fetch_page.clone();
        let generation = generation.clone();
        move |reset: bool| {
            if !reset && loading.get_untracked() {
                return;
            }
            let this = generation.get().wrapping_add(1);
            generation.set(this);
            loading.set(true);
            resetting.set(reset);
            let offset = if reset { 0 } else { items.get_untracked().len() };
            let page = fetch_page(PAGE, offset);
            let generation = generation.clone();
            spawn_local(async move {
                let fetched = page.await;
                if generation.get() != this {
                    return;
                }
                match fetched {
                    Ok(page) => batch(|| {
                        total.set(page.total);
                        letters.set(page.letters);
                        // Only when they differ: setting them redraws the chips,
                        // which takes focus off the one just chosen.
                        if is_library && genres.with_untracked(|g| *g != page.genres) {
                            genres.set(page.genres);
                        }
                        if reset {
                            listing.update(|n| *n = n.wrapping_add(1));
                            items.set(page.items);
                            scroll::note_jump_focus();
                            focus.set(Focus { row: 0, col: 0, on_hero: false });
                        } else {
                            items.update(|v| v.extend(page.items));
                        }
                        error.set(None);
                    }),
                    Err(e) => error.set(Some(e)),
                }
                loading.set(false);
                resetting.set(false);
            });
        }
    };

    load(true);

    // Focus is moved by the app's input handler, so paging has to react to it
    // rather than being triggered from a key handler this component owns.
    {
        let load = load.clone();
        create_effect(move |_| {
            let f = focus.get();
            focus_moved_at.set_value(js_sys::Date::now());
            visible.set(None);
            if should_fetch_more(f, items.get_untracked().len(), total.get_untracked()) {
                load(false);
            }
        });
    }

    // The menu says what was chosen by changing `filters`. The first run only
    // notes where they start, which the load above already covers.
    {
        let load = load.clone();
        create_effect(move |before: Option<FilterState>| {
            let now = filters.get();
            if before.is_some_and(|b| b != now) {
                load(true);
            }
            now
        });
    }

    let select_source = {
        let load = load.clone();
        move |value: String| {
            source.set(value);
            load(true);
        }
    };

    // Take the view to a list position, loading as far as that needs. Everything
    // before it is loaded too, so the grid never has a gap to explain.
    let jump_to = {
        let generation = generation.clone();
        Callback::new(move |index: usize| {
            // Its letters belong to the list being replaced.
            if resetting.get_untracked() {
                return;
            }
            let arrive = move || {
                let last = items.get_untracked().len().saturating_sub(1);
                scroll::note_jump_focus();
                focus.set(focus_at(index.min(last)));
            };
            let need = load_target(index, total.get_untracked());
            if items.get_untracked().len() >= need {
                arrive();
                return;
            }
            // A page already on its way would land at an offset this is about
            // to fill, so it's dropped and this carries on from what's loaded.
            let this = generation.get().wrapping_add(1);
            generation.set(this);
            loading.set(true);
            let generation = generation.clone();
            let fetch_page = fetch_page.clone();
            spawn_local(async move {
                loop {
                    let have = items.get_untracked().len();
                    if have >= need {
                        break;
                    }
                    let fetched = fetch_page((need - have).min(MAX_REQUEST), have).await;
                    if generation.get() != this {
                        return;
                    }
                    match fetched {
                        // The list came up shorter than promised.
                        Ok(page) if page.items.is_empty() => break,
                        Ok(page) => batch(|| {
                            total.set(page.total);
                            letters.set(page.letters);
                            items.update(|v| v.extend(page.items));
                            error.set(None);
                        }),
                        Err(e) => {
                            error.set(Some(e));
                            loading.set(false);
                            return;
                        }
                    }
                }
                arrive();
                loading.set(false);
            });
        })
    };

    let position = Signal::derive(move || rail_position(flat_index(focus.get()), visible.get()));

    let on_grid_scroll = {
        let load = load.clone();
        move |ev: web_sys::Event| {
            let Some(grid) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            else {
                return;
            };
            let loaded = items.get_untracked().len();
            let Some(range) = measure_visible(&grid, loaded) else {
                return;
            };
            // A pointer that isn't over a card can scroll the list with no
            // focus change to trigger paging.
            if should_fetch_more(focus_at(range.1), loaded, total.get_untracked()) {
                load(false);
            }
            if js_sys::Date::now() - focus_moved_at.get_value() > FOCUS_SCROLL_MS {
                visible.set(Some(range));
            }
        }
    };

    view! {
        <div class="browse-screen" data-testid="browse-screen">
            <div class="browse-header browse-nav">
                <h1 class="browse-title">{move || {
                    library_kind_for_title.as_deref().map(library_heading)
                        .unwrap_or_else(|| heading(is_requests, &source.get()))
                }}</h1>
                <span class="browse-count">
                    {move || t::browse_count(items.get().len() as i64, total.get() as i64)}
                </span>
                {move || {
                    let selected = source.get();
                    let store = stores.iter().find(|(s, _)| *s == selected).cloned();
                    store.zip(on_open_store).map(|((source, title), open)| {
                        let client = store_client_name(&title).to_string();
                        view! {
                        <button class="hero-btn browse-open-store" data-testid="browse-open-store"
                                data-nav="open-store"
                                on:click=move |_| open.call(source.clone())>
                            {move || t::browse_open_store(client.clone())}
                        </button>
                    }})
                }}
                {is_games.then(|| view! { <FilterMenu groups=Signal::derive(game_filters) state=filters /> })}
            </div>

            <div class="browse-chips browse-nav" data-testid="browse-chips"
                 style=move || if is_requests { "display:none" } else { "" }>
                {move || {
                    // Each chip is its filter value and its English name, which keys
                    // it for navigation whatever language it's shown in.
                    let chips: Vec<(String, String)> = if is_library {
                        std::iter::once((String::new(), "All".to_string()))
                            .chain(genres.get().into_iter().map(|g| (g.clone(), g)))
                            .collect()
                    } else {
                        SOURCES.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect()
                    };
                    let select_source = select_source.clone();
                    chips.into_iter().map(|(value, label)| {
                        let shown = {
                            let (value, label) = (value.clone(), label.clone());
                            move || match (is_library, value.is_empty()) {
                                (true, true) => t::browse_source_all(),
                                (true, false) => crate::i18n::genre(&label),
                                (false, _) => source_label(&value),
                            }
                        };
                        let for_class = value.clone();
                        let select = select_source.clone();
                        view! {
                            <button class="browse-chip" data-nav=format!("chip-{label}")
                                    class:active=move || source.get() == for_class
                                    on:click=move |_| select(value.clone())>
                                {shown}
                            </button>
                        }
                    }).collect_view()
                }}
            </div>

            {move || error.get().map(|e| view! {
                <p class="browse-error" data-testid="browse-error">{e}</p>
            })}

            <div class="browse-body">
                <div class="browse-grid" data-testid="browse-grid" on:scroll=on_grid_scroll>
                    <For
                        // Reads `items`, never `focus`: a focus change must
                        // update classes in place rather than rebuild the grid,
                        // or the scroll position jumps back to the top.
                        each=move || {
                            let listed = listing.get();
                            items.get().into_iter().enumerate()
                                .map(|(idx, item)| (listed, idx, item))
                                .collect::<Vec<_>>()
                        }
                        key=|(listed, idx, item)| (*listed, *idx, item.id.clone())
                        children=move |(_, idx, item)| {
                            let focused = Signal::derive(move || flat_index(focus.get()) == idx);
                            let at = focus_at(idx);
                            view! {
                                <div class="browse-cell">
                                <PosterCard item base=base_for_grid.clone() focused
                                            on_hover=Callback::new(move |_| {
                                                if !scroll::hover_is_genuine() {
                                                    return;
                                                }
                                                // Otherwise the remote's next press
                                                // goes to the rail, not this card.
                                                dom_nav::release(RAIL_SCOPE);
                                                focus.set(at);
                                            })
                                            on_click=Callback::new(move |_| {
                                                focus.set(at);
                                                if let Some(it) =
                                                    items.get_untracked().get(idx).cloned()
                                                {
                                                    on_activate.call(it);
                                                }
                                            }) />
                                </div>
                            }
                        }
                    />
                </div>

                <AlphaRail letters=letters position=position on_jump=jump_to />
            </div>
        </div>
    }
}

/// Move focus within the browse grid, fetching more when focus nears the end.
/// Returns the new focus and whether another page should be requested.
pub fn browse_nav(focus: Focus, dir: Direction, loaded: usize, total: usize) -> (Focus, bool) {
    let grid = grid_for(loaded);
    let next = move_focus(&grid, focus, dir);
    (next, should_fetch_more(next, loaded, total))
}
