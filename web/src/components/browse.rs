//! The owned-catalogue browse screen.
//!
//! Kept off the homescreen deliberately: this can run to hundreds of titles,
//! and scrolling past them to reach the handful you can actually play would
//! bury the fast path.

use crate::api;
use crate::components::cards::PosterCard;
use crate::config::Capability;
use crate::model::Item;
use crate::nav::{move_focus, Direction, Focus, Grid};
use leptos::*;
use wasm_bindgen_futures::spawn_local;

/// Cards per grid row. Fixed rather than measured: the TV is the target and a
/// reflowing grid would move focus under the user mid-navigation.
pub const COLUMNS: usize = 6;

/// One request's worth of catalogue. Large enough that a page lasts several
/// grid rows, small enough that the first paint is not waiting on hundreds.
pub const PAGE: usize = 60;

/// Sources offered as filter chips. `None` is "All".
pub const SOURCES: [(&str, &str); 3] = [("", "All"), ("steam", "Steam"), ("epic", "Epic")];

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

/// First index whose title starts with `letter`, for the A–Z rail.
pub fn first_index_for_letter(items: &[Item], letter: char) -> Option<usize> {
    items.iter().position(|i| {
        i.title
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase() == letter)
            .unwrap_or(false)
    })
}

/// The letters the loaded catalogue actually has titles for. Letters without
/// titles are still rendered, but disabled — a rail that reflowed as filters
/// changed would move under the user's thumb.
pub fn available_letters(items: &[Item]) -> Vec<char> {
    let mut letters: Vec<char> = ('A'..='Z')
        .filter(|l| first_index_for_letter(items, *l).is_some())
        .collect();
    letters.dedup();
    letters
}

/// The filters and buttons above the grid, and the A–Z rail, for remote navigation.
pub const HEADER_SCOPE: &str = ".browse-nav";
pub const RAIL_SCOPE: &str = ".browse-rail";

/// A store's page is named for the store, as that's how you got there.
pub fn heading(is_requests: bool, source: &str) -> &'static str {
    match (is_requests, source) {
        (true, _) => "Requests",
        (_, "steam") => "Steam library",
        (_, "epic") => "Epic library",
        _ => "Your library",
    }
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
    on_close: Callback<()>,
    on_activate: Callback<Item>,
    /// `None` browses the owned catalogue; `Some(media)` shows the requests
    /// held back from that row. Same grid, chips and rail either way — a
    /// second screen would mean a second set of navigation to keep in step.
    ///
    /// Not a leptos `optional` prop: that generates a setter taking the inner
    /// type, so an Option cannot be threaded through it.
    requests_media: Option<String>,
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
    let base_for_grid = base.clone();
    let source = create_rw_signal(initial_source);
    let error = create_rw_signal(None::<String>);
    let loading = create_rw_signal(false);

    // Fetch one page, appending unless `reset` (a filter change starts over).
    let load = {
        let base = base.clone();
        let caps = caps.clone();
        move |reset: bool| {
            if loading.get_untracked() {
                return;
            }
            loading.set(true);
            let base = base.clone();
            let caps = caps.clone();
            let src = source.get_untracked();
            let offset = if reset { 0 } else { items.get_untracked().len() };
            let media = requests_media.clone();
            spawn_local(async move {
                let filter = if src.is_empty() { None } else { Some(src.as_str()) };
                let fetched = match &media {
                    Some(m) => api::fetch_requests(&base, &caps, m, PAGE, offset).await,
                    None => api::fetch_catalogue(&base, &caps, filter, None, PAGE, offset).await,
                };
                match fetched {
                    Ok(page) => {
                        total.set(page.total);
                        if reset {
                            items.set(page.items);
                            focus.set(Focus { row: 0, col: 0, on_hero: false });
                        } else {
                            items.update(|v| v.extend(page.items));
                        }
                        error.set(None);
                    }
                    Err(e) => error.set(Some(e)),
                }
                loading.set(false);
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
            if should_fetch_more(f, items.get_untracked().len(), total.get_untracked()) {
                load(false);
            }
        });
    }

    let select_source = {
        let load = load.clone();
        move |value: String| {
            source.set(value);
            load(true);
        }
    };

    let jump_to_letter = move |letter: char| {
        if let Some(idx) = first_index_for_letter(&items.get_untracked(), letter) {
            focus.set(Focus { row: idx / COLUMNS, col: idx % COLUMNS, on_hero: false });
        }
    };

    view! {
        <div class="browse-screen" data-testid="browse-screen">
            <div class="browse-header browse-nav">
                <h1 class="browse-title">{move || heading(is_requests, &source.get())}</h1>
                <span class="browse-count">
                    {move || format!("{} of {}", items.get().len(), total.get())}
                </span>
                {move || {
                    let selected = source.get();
                    let store = stores.iter().find(|(s, _)| *s == selected).cloned();
                    store.zip(on_open_store).map(|((source, title), open)| view! {
                        <button class="hero-btn primary browse-open-store" data-testid="browse-open-store"
                                data-nav="open-store"
                                on:click=move |_| open.call(source.clone())>
                            {format!("Open {}", store_client_name(&title))}
                        </button>
                    })
                }}
                <button class="browse-close" data-testid="browse-close" data-nav="close"
                        on:click=move |_| on_close.call(())>"Close"</button>
            </div>

            <div class="browse-chips browse-nav" data-testid="browse-chips"
                 style=move || if is_requests { "display:none" } else { "" }>
                {SOURCES.iter().map(|(value, label)| {
                    let value = value.to_string();
                    let for_class = value.clone();
                    let select = select_source.clone();
                    view! {
                        <button class="browse-chip" data-nav=format!("chip-{}", *label)
                                class:active=move || source.get() == for_class
                                on:click=move |_| select(value.clone())>
                            {*label}
                        </button>
                    }
                }).collect_view()}
            </div>

            {move || error.get().map(|e| view! {
                <p class="browse-error" data-testid="browse-error">{e}</p>
            })}

            <div class="browse-body">
                <div class="browse-grid" data-testid="browse-grid">
                    {move || {
                        // Reads `items`, never `focus`: a focus change must
                        // update classes in place rather than rebuild the grid,
                        // or the scroll position jumps back to the top.
                        items.get().into_iter().enumerate().map(|(idx, item)| {
                            let focused = Signal::derive(move || flat_index(focus.get()) == idx);
                            let at = Focus {
                                row: idx / COLUMNS,
                                col: idx % COLUMNS,
                                on_hero: false,
                            };
                            view! {
                                <div class="browse-cell">
                                <PosterCard item base=base_for_grid.clone() focused
                                            on_hover=Callback::new(move |_| focus.set(at))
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
                        }).collect_view()
                    }}
                </div>

                <div class="browse-rail" data-testid="browse-rail">
                    {move || {
                        let loaded = items.get();
                        ('A'..='Z').map(|letter| {
                            let enabled = first_index_for_letter(&loaded, letter).is_some();
                            view! {
                                <button class="browse-rail-letter" disabled=!enabled data-nav=letter.to_string()
                                        on:click=move |_| jump_to_letter(letter)>
                                    {letter.to_string()}
                                </button>
                            }
                        }).collect_view()
                    }}
                </div>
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
