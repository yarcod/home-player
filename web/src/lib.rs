use leptos::*;

pub mod api;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod hero;
pub mod input;
pub mod live;
pub mod model;
pub mod nav;
pub mod player;
pub mod reporter;

use crate::components::hero::HeroBanner;
use crate::components::overlay::DetailOverlay;
use crate::components::player_view::PlayerView;
use crate::components::row::ContentRow;
use crate::config::backend_base_url;
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::select_hero;
use crate::model::{Action, Item, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use wasm_bindgen_futures::spawn_local;

/// Build the spatial-nav grid from visible rows (one entry per row, its item count).
pub fn focus_grid(rows: &[Row]) -> Grid {
    Grid::new(rows.iter().map(|r| r.items.len()).collect())
}

/// The currently focused item (hero item when on_hero). Used by Info (spec R7).
pub fn focused_item(rows: &[Row], focus: Focus) -> Option<Item> {
    if focus.on_hero {
        return select_hero(rows);
    }
    rows.get(focus.row)?.items.get(focus.col).cloned()
}

/// Resolve the action of the currently focused item (hero item when on_hero).
pub fn selected_action(rows: &[Row], focus: Focus) -> Option<Action> {
    focused_item(rows, focus).map(|i| i.action)
}

#[component]
pub fn App() -> impl IntoView {
    bridge::install_browser_stub_if_absent();
    let base = backend_base_url();
    let caps = bridge::host_capabilities();

    let rows = create_rw_signal(Vec::<Row>::new());
    let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: true });
    let playing = create_rw_signal(None::<String>);
    let overlay = create_rw_signal(None::<crate::model::Item>);

    // Initial fetch.
    {
        let base = base.clone();
        let caps = caps.clone();
        spawn_local(async move {
            if let Ok(r) = api::fetch_rows(&base, &caps).await {
                rows.set(r);
            }
        });
    }

    // Live updates.
    {
        let base = base.clone();
        let caps = caps.clone();
        live::spawn_live_updates(base, caps, move |r| rows.set(r));
    }

    // Input handling.
    {
        input::register_input(move |dir| {
            match dir {
                Direction::Back => {
                    if playing.get_untracked().is_some() {
                        playing.set(None);
                    } else if overlay.get_untracked().is_some() {
                        overlay.set(None);
                    }
                }
                Direction::Info => {
                    // Spec R7: open the detail overlay for the focused item.
                    let current = rows.get_untracked();
                    if let Some(item) = focused_item(&current, focus.get_untracked()) {
                        overlay.set(Some(item));
                    }
                }
                Direction::Select => {
                    let current = rows.get_untracked();
                    let f = focus.get_untracked();
                    // Hold onto the focused item so a `details` outcome opens its overlay.
                    let item = focused_item(&current, f);
                    if let Some(action) = item.as_ref().map(|i| i.action.clone()) {
                        spawn_local(async move {
                            match dispatch(&action).await {
                                Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
                                // Spec R5: `details` opens the detail overlay (resolved to the focused item).
                                Ok(DispatchOutcome::Details(_id)) => {
                                    if let Some(it) = item {
                                        overlay.set(Some(it));
                                    }
                                }
                                Ok(DispatchOutcome::Launched) => {}
                                Err(e) => leptos::logging::error!("dispatch failed: {e}"),
                            }
                        });
                    }
                }
                d => {
                    let grid = focus_grid(&rows.get_untracked());
                    focus.set(move_focus(&grid, focus.get_untracked(), d));
                }
            }
        });
    }

    let base_for_view = base.clone();
    view! {
        <main id="home-player-root" data-testid="root">
            {move || {
                let rs = rows.get();
                let f = focus.get();
                let base = base_for_view.clone();
                let hero_item = select_hero(&rs);
                view! {
                    {hero_item.map(|hi| {
                        // Spec R7: hero "Details" button opens the detail overlay.
                        let hi_for_details = hi.clone();
                        let hi_for_play = hi.clone();
                        view! {
                            <HeroBanner item=hi base=base.clone() focused=f.on_hero
                                on_play=Callback::new(move |_| {
                                    let action = hi_for_play.action.clone();
                                    spawn_local(async move {
                                        match dispatch(&action).await {
                                            Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
                                            // Unreachable from the hero: HeroBanner hides its Play
                                            // button whenever action_type is Details, so on_play
                                            // never fires with a Details outcome here.
                                            Ok(DispatchOutcome::Details(_)) => {}
                                            Ok(DispatchOutcome::Launched) => {}
                                            Err(e) => leptos::logging::error!("dispatch error: {e}"),
                                        }
                                    });
                                })
                                on_details=Callback::new(move |_| overlay.set(Some(hi_for_details.clone()))) />
                        }
                    })}
                    {rs.into_iter().enumerate().map(|(idx, row)| {
                        let active = !f.on_hero && f.row == idx;
                        let col = if active { f.col } else { 0 };
                        view! { <ContentRow row base=base.clone() active focused_col=col /> }
                    }).collect_view()}
                }
            }}
            {move || overlay.get().map(|item| {
                let base = base.clone();
                view! {
                    <DetailOverlay
                        item
                        base
                        on_close=Callback::new(move |_| overlay.set(None))
                        on_play=Callback::new(move |_| {
                            if let Some(it) = overlay.get_untracked() {
                                let action = it.action.clone();
                                spawn_local(async move {
                                    match dispatch(&action).await {
                                        Ok(DispatchOutcome::Play(url)) => {
                                            playing.set(Some(url));
                                            overlay.set(None);
                                        }
                                        Ok(DispatchOutcome::Details(_)) => { /* already in overlay */ }
                                        Ok(DispatchOutcome::Launched) => {}
                                        Err(e) => leptos::logging::error!("dispatch error: {e}"),
                                    }
                                });
                            }
                        })
                    />
                }
            })}
            {move || playing.get().map(|url| view! {
                <PlayerView url base=backend_base_url() on_close=Callback::new(move |_| playing.set(None)) />
            })}
        </main>
    }
}
