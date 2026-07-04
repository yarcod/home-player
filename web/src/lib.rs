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
use crate::components::launch_overlay::LaunchOverlay;
use crate::components::overlay::DetailOverlay;
use crate::components::player_view::PlayerView;
use crate::components::row::ContentRow;
use crate::config::backend_base_url;
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::select_hero;
use crate::model::{Action, ActionType, Item, ItemType, LaunchSession, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use std::cell::Cell;
use std::rc::Rc;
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

/// If `item` is a game whose resolved action is Moonlight, kick off a
/// claim-backed GPU launch (spec: GPU orchestration) instead of dispatching
/// the action directly: `POST /games/{id}/launch`, then show a synthetic
/// `allocating` step immediately so the user gets instant feedback ahead of
/// the real progress pushed over `/ws`. Real progress (and failure) replace
/// this signal as `launch_session` messages arrive. Resets `last_ready_dispatch`
/// so a later `ready` for this same item (a fresh launch, not a resend of a
/// stale one) is still dispatched. Returns `false` for any other item, so the
/// caller falls back to its normal dispatch handling.
fn try_start_game_launch(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    last_ready_dispatch: Rc<Cell<Option<String>>>,
) -> bool {
    if item.item_type != ItemType::Game || item.action.action_type != ActionType::Moonlight {
        return false;
    }
    let base = base.to_string();
    let item_id = item.id.clone();
    last_ready_dispatch.set(None);
    launch.set(Some(LaunchSession {
        msg_type: "launch_session".into(),
        item_id: item_id.clone(),
        phase: "allocating".into(),
        reason: None,
        blocked_by: Vec::new(),
        action: None,
    }));
    spawn_local(async move {
        if let Err(e) = api::launch_game(&base, &item_id, None).await {
            leptos::logging::error!("launch_game failed: {e}");
            launch.set(Some(LaunchSession {
                msg_type: "launch_session".into(),
                item_id,
                phase: "failed".into(),
                reason: Some(e),
                blocked_by: Vec::new(),
                action: None,
            }));
        }
    });
    true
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
    let launch = create_rw_signal(None::<LaunchSession>);
    // Dedupes the ready+action bridge dispatch: guards against the same
    // `ready` `launch_session` message arriving twice (e.g. a WS redelivery)
    // triggering Moonlight twice for one launch. Reset per-launch in
    // `try_start_game_launch` so a later relaunch of the same item still fires.
    let last_ready_dispatch: Rc<Cell<Option<String>>> = Rc::new(Cell::new(None));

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
        let last_ready_dispatch = last_ready_dispatch.clone();
        live::spawn_live_updates(base, caps, move |r| rows.set(r), move |session: LaunchSession| {
            // Spec: a `ready` session with an action means the VM is up — auto-start
            // Moonlight via the bridge (same path as a Native action dispatch) and
            // clear the overlay instead of showing it as just another progress step.
            if session.phase == "ready" {
                if let Some(action) = session.action.clone() {
                    let item_id = session.item_id.clone();
                    let previous = last_ready_dispatch.replace(Some(item_id.clone()));
                    if previous.as_deref() != Some(item_id.as_str()) {
                        spawn_local(async move {
                            if let Err(e) = bridge::launch(&action).await {
                                leptos::logging::error!("bridge launch failed: {e}");
                            }
                        });
                    }
                    launch.set(None);
                    return;
                }
            }
            launch.set(Some(session));
        });
    }

    // Input handling.
    {
        let base_for_input = base.clone();
        let last_ready_dispatch_for_input = last_ready_dispatch.clone();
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
                    let started_game_launch = item.as_ref().is_some_and(|it| {
                        try_start_game_launch(
                            &base_for_input,
                            it,
                            launch,
                            last_ready_dispatch_for_input.clone(),
                        )
                    });
                    if !started_game_launch {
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
                }
                d => {
                    let grid = focus_grid(&rows.get_untracked());
                    focus.set(move_focus(&grid, focus.get_untracked(), d));
                }
            }
        });
    }

    let base_for_view = base.clone();
    let base_for_launch = base.clone();
    let last_ready_dispatch_for_rows = last_ready_dispatch.clone();
    let last_ready_dispatch_for_overlay = last_ready_dispatch.clone();
    view! {
        <main id="home-player-root" data-testid="root">
            {move || {
                let rs = rows.get();
                let f = focus.get();
                let base = base_for_view.clone();
                let last_ready_dispatch = last_ready_dispatch_for_rows.clone();
                let hero_item = select_hero(&rs);
                view! {
                    {hero_item.map(|hi| {
                        // Spec R7: hero "Details" button opens the detail overlay.
                        let hi_for_details = hi.clone();
                        let hi_for_play = hi.clone();
                        let base_for_play = base.clone();
                        let last_ready_dispatch_for_play = last_ready_dispatch.clone();
                        view! {
                            <HeroBanner item=hi base=base.clone() focused=f.on_hero
                                on_play=Callback::new(move |_| {
                                    // Spec: GPU orchestration — Play on a game shows launch
                                    // progress instead of dispatching Moonlight blind.
                                    let started_game_launch = try_start_game_launch(
                                        &base_for_play,
                                        &hi_for_play,
                                        launch,
                                        last_ready_dispatch_for_play.clone(),
                                    );
                                    if !started_game_launch {
                                        let action = hi_for_play.action.clone();
                                        spawn_local(async move {
                                            match dispatch(&action).await {
                                                Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
                                                Ok(DispatchOutcome::Details(_)) => { /* already in overlay */ }
                                                Ok(DispatchOutcome::Launched) => {}
                                                Err(e) => leptos::logging::error!("dispatch error: {e}"),
                                            }
                                        });
                                    }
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
                let base_for_play = base.clone();
                let last_ready_dispatch_for_play = last_ready_dispatch_for_overlay.clone();
                view! {
                    <DetailOverlay
                        item
                        base
                        on_close=Callback::new(move |_| overlay.set(None))
                        on_play=Callback::new(move |_| {
                            if let Some(it) = overlay.get_untracked() {
                                // Spec: GPU orchestration — Play on a game shows launch
                                // progress instead of dispatching Moonlight blind.
                                let started_game_launch = try_start_game_launch(
                                    &base_for_play,
                                    &it,
                                    launch,
                                    last_ready_dispatch_for_play.clone(),
                                );
                                if started_game_launch {
                                    overlay.set(None);
                                    return;
                                }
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
            {
                let base_for_confirm = base_for_launch.clone();
                let base_for_cancel = base_for_launch;
                view! {
                    <LaunchOverlay
                        session=launch
                        on_confirm=Callback::new(move |_| {
                            if let Some(s) = launch.get_untracked() {
                                let base = base_for_confirm.clone();
                                let item_id = s.item_id.clone();
                                spawn_local(async move {
                                    if let Err(e) = api::launch_confirm(&base, &item_id).await {
                                        leptos::logging::error!("launch_confirm failed: {e}");
                                    }
                                });
                            }
                        })
                        on_cancel=Callback::new(move |_| {
                            if let Some(s) = launch.get_untracked() {
                                let base = base_for_cancel.clone();
                                let item_id = s.item_id.clone();
                                spawn_local(async move {
                                    if let Err(e) = api::launch_cancel(&base, &item_id).await {
                                        leptos::logging::error!("launch_cancel failed: {e}");
                                    }
                                });
                            }
                            launch.set(None);
                        }) />
                }
            }
        </main>
    }
}
