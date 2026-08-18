use leptos::*;

pub mod api;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod freshness;
pub mod hero;
pub mod history;
pub mod input;
pub mod launch_flow;
pub mod live;
pub mod model;
pub mod nav;
pub mod player;
pub mod reporter;
pub mod scroll;

use crate::components::browse;
use crate::components::browse::BrowseScreen;
use crate::components::hero::HeroBanner;
use crate::components::launch_overlay::LaunchOverlay;
use crate::components::overlay::DetailOverlay;
use crate::components::player_view::PlayerView;
use crate::components::row::ContentRow;
use crate::config::backend_base_url;
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::select_hero;
use crate::launch_flow::{classify_launch_msg, launch_input_action, LaunchInputAction, LaunchMsgAction};
use crate::model::{Action, ActionType, InstallJob, InstallJobMsg, Item, ItemType, LaunchSession, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen_futures::spawn_local;

/// The item id of the launch currently shown/tracked, shared by
/// `try_start_game_launch`, the `on_launch` WS handler, and the cancel
/// handler. This is the single source of truth for "which session is the
/// user's" — messages for any other item are dropped (see `classify_launch_msg`).
type ActiveLaunch = Rc<RefCell<Option<String>>>;

/// Append the catalogue entry to the games row.
///
/// Done here, once, on every set of rows the app holds — so the focus grid,
/// `focused_item`, click handling and Select all see the same list. Adding it
/// only at render time is what left it unreachable by keyboard.
pub fn with_browse_entry(mut rows: Vec<Row>) -> Vec<Row> {
    if let Some(row) = rows.iter_mut().find(|r| r.id == "games") {
        row.items.push(Item::browse_entry());
    }
    rows
}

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
/// this signal as `launch_session` messages arrive. Marks this item as the
/// active launch (`active_launch`) so `classify_launch_msg` accepts messages
/// for it and drops anything addressed to a previous, no-longer-relevant
/// launch. Returns `false` for any other item, so the caller falls back to
/// its normal dispatch handling.
fn try_start_game_launch(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    active_launch: ActiveLaunch,
) -> bool {
    if item.item_type != ItemType::Game || item.action.action_type != ActionType::Moonlight {
        return false;
    }
    let base = base.to_string();
    let item_id = item.id.clone();
    *active_launch.borrow_mut() = Some(item_id.clone());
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
            // Terminal: show the failure once, then clear the active session
            // so any later stray message for this item is ignored.
            *active_launch.borrow_mut() = None;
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

/// Activate an item: the one path both the `Select` key and a card click take,
/// so a mouse/touch tap behaves exactly like the remote. Games claim the GPU
/// first (`try_start_game_launch`); everything else dispatches its action, with
/// a `details` outcome opening the overlay for the item that was activated.
///
/// A free function rather than a closure because the callers need it in two
/// places at once — capturing `base` and `active_launch` would make a closure
/// non-`Copy` and unusable inside the per-row `map`.
fn activate_item(
    item: Item,
    base: &str,
    launch: RwSignal<Option<LaunchSession>>,
    active_launch: ActiveLaunch,
    playing: RwSignal<Option<String>>,
    overlay: RwSignal<Option<Item>>,
    browsing: RwSignal<bool>,
    requests_media: RwSignal<Option<String>>,
) {
    // Handled here rather than in the Select branch so a mouse click on the
    // card does the same thing as the remote.
    if item.is_browse_entry() {
        requests_media.set(None);
        browsing.set(true);
        return;
    }
    if item.is_requests_overflow() {
        requests_media.set(Some(item.overflow_media().to_string()));
        browsing.set(true);
        return;
    }
    if try_start_game_launch(base, &item, launch, active_launch) {
        return;
    }
    let action = item.action.clone();
    spawn_local(async move {
        match dispatch(&action).await {
            Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
            // Spec R5: `details` opens the detail overlay for the item.
            Ok(DispatchOutcome::Details(_id)) => overlay.set(Some(item)),
            Ok(DispatchOutcome::Launched) => {}
            Err(e) => leptos::logging::error!("dispatch failed: {e}"),
        }
    });
}

/// Confirm a `pending_confirmation` launch (preempt the blocking session).
/// Shared by the launch overlay's "Suspend it" button and the remote-input
/// `Select` handler (see `launch_input_action`) so there's exactly one
/// implementation of what "confirm" does.
fn confirm_launch(base: &str, launch: RwSignal<Option<LaunchSession>>) {
    if let Some(s) = launch.get_untracked() {
        let base = base.to_string();
        let item_id = s.item_id.clone();
        spawn_local(async move {
            if let Err(e) = api::launch_confirm(&base, &item_id).await {
                leptos::logging::error!("launch_confirm failed: {e}");
            }
        });
    }
}

/// Cancel the current launch session (any phase). Shared by the launch
/// overlay's Cancel/Close button and the remote-input `Back` handler — the
/// latter is also the only escape hatch if the WS drops mid-launch and no
/// terminal message ever arrives.
fn cancel_launch(base: &str, launch: RwSignal<Option<LaunchSession>>, active_launch: ActiveLaunch) {
    if let Some(s) = launch.get_untracked() {
        let base = base.to_string();
        let item_id = s.item_id.clone();
        spawn_local(async move {
            if let Err(e) = api::launch_cancel(&base, &item_id).await {
                leptos::logging::error!("launch_cancel failed: {e}");
            }
        });
    }
    // Clear active first so any launch_session message racing this cancel
    // (e.g. a `failed`) classifies as Ignore instead of resurrecting the
    // overlay we're about to dismiss.
    *active_launch.borrow_mut() = None;
    launch.set(None);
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
    // The owned-catalogue screen. Kept out of the row so the homescreen
    // never carries hundreds of titles.
    let browsing = create_rw_signal(false);
    // Install jobs seen over the WS, keyed by item id. This is the only place
    // terminal states live: GET /games carries running jobs only, so without
    // this a failed install would silently restore the Install button with no
    // explanation of why the game never arrived.
    let installs = create_rw_signal(std::collections::HashMap::<String, InstallJob>::new());
    // The library's state lives here, not inside BrowseScreen, so the one
    // input handler can drive it the same way it drives the homescreen —
    // rather than the library growing a second, divergent set of key handling.
    let browse_items = create_rw_signal(Vec::<Item>::new());
    let browse_total = create_rw_signal(0usize);
    let browse_focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: false });
    // Which media the requests overflow is showing, when it is open.
    let requests_media = create_rw_signal(None::<String>);
    // Why the backend gave us nothing. Without this an unreachable backend
    // renders as an entirely black screen — indistinguishable from a crash,
    // and the first thing anyone does is go looking for a bug in the UI.
    let load_error = create_rw_signal(None::<String>);
    // Incremented on every play/pause key; PlayerView watches it.
    let play_pause = create_rw_signal(0u32);
    // The item id of the launch the user currently has open, shared by every
    // launch entry point, the WS handler, and cancel. Only messages for this
    // item are ever applied (see `classify_launch_msg`) — this is what stops
    // a stale/redelivered message from a previous launch, or one racing a
    // cancel, from acting on the wrong session.
    let active_launch: ActiveLaunch = Rc::new(RefCell::new(None));

    // Initial fetch.
    {
        let base = base.clone();
        let caps = caps.clone();
        spawn_local(async move {
            match api::fetch_rows(&base, &caps).await {
                Ok(r) => {
                    rows.set(with_browse_entry(r));
                    load_error.set(None);
                }
                Err(e) => load_error.set(Some(e)),
            }
        });
    }

    // Live updates.
    {
        let base = base.clone();
        let caps = caps.clone();
        let active_launch = active_launch.clone();
        live::spawn_live_updates(base, caps, move |r| {
            rows.set(with_browse_entry(r));
            load_error.set(None);
        }, move |session: LaunchSession| {
            // Only ever apply a message addressed to the launch the user
            // currently has open — see `classify_launch_msg` for why (fixes:
            // a redelivered `ready` starting the wrong game; a `failed`
            // racing a cancel resurrecting a dismissed overlay).
            let current = active_launch.borrow().clone();
            match classify_launch_msg(current.as_deref(), &session) {
                LaunchMsgAction::Ignore => {}
                LaunchMsgAction::Show => {
                    launch.set(Some(session));
                }
                LaunchMsgAction::ShowTerminal => {
                    // Terminal for the active item: show it once, then clear
                    // active so any later stray message for it is ignored.
                    *active_launch.borrow_mut() = None;
                    launch.set(Some(session));
                }
                LaunchMsgAction::Dispatch => {
                    // Spec: a `ready` session with an action means the VM is
                    // up — auto-start Moonlight via the bridge (same path as
                    // a Native action dispatch) and clear the overlay instead
                    // of showing it as just another progress step. Clear
                    // active first so a duplicate `ready` classifies as
                    // Ignore rather than dispatching twice.
                    *active_launch.borrow_mut() = None;
                    launch.set(None);
                    if let Some(action) = session.action.clone() {
                        spawn_local(async move {
                            if let Err(e) = bridge::launch(&action).await {
                                leptos::logging::error!("bridge launch failed: {e}");
                            }
                        });
                    }
                }
            }
        }, move |msg: InstallJobMsg| {
            installs.update(|m| {
                m.insert(msg.item_id.clone(), msg.job.clone());
            });
        });
    }

    // Browser and WebView Back.
    //
    // The Tauri shell already delivers a `back` event (gamepad B / CEC Exit),
    // but a browser's Back button and an Android WebView's BACK key go through
    // session history instead of firing a keydown. Keeping one spare history
    // entry parked means a pop always has something to consume: we close the
    // topmost layer and re-park, so Back unwinds the UI rather than leaving
    // the page.
    {
        let closed_a_layer = move || {
            if playing.get_untracked().is_some() {
                playing.set(None);
                true
            } else if overlay.get_untracked().is_some() {
                overlay.set(None);
                true
            } else if browsing.get_untracked() {
                browsing.set(false);
                true
            } else {
                false
            }
        };
        history::install_back_handler(closed_a_layer);
    }

    // Follow focus with the viewport.
    //
    // Navigation moves an index, not the viewport, so without this focus
    // walks off the bottom of the page — or past the end of a row — and keeps
    // moving where you cannot see it. Both focus signals feed the same
    // effect because both drive the same `.card.focused` class.
    create_effect(move |_| {
        let on_hero = focus.get().on_hero;
        browse_focus.get();
        let in_library = browsing.get();
        if on_hero && !in_library {
            // The hero is not a card, so scrolling "the focused card" into
            // view found nothing and left the page mid-scroll.
            scroll::scroll_to_top();
        } else {
            scroll::scroll_focused_into_view_next_frame();
        }
    });

    // Freshness: bring the rows up to date when attention returns.
    freshness::install_freshness(base.clone());
    // Pointer scrolling: continuous and position-driven, so it never
    // depends on a card arriving under the cursor to keep moving.
    scroll::install_edge_scroll();
    let idle = freshness::IdleTracker::new();

    // Input handling.
    {
        let base_for_input = base.clone();
        let idle_for_input = idle.clone();
        let active_launch_for_input = active_launch.clone();
        input::register_input(move |dir| {
            // A key press should always bring the focused card to you; only a
            // hover is position-sensitive (see scroll::should_scroll_for_focus).
            scroll::note_key_focus();
            // Interacting after a long quiet spell means attention has come
            // back to the device; an active session never triggers this.
            if idle_for_input.note_input() {
                freshness::refresh_after_idle(&base_for_input);
            }
            // The launch overlay owns input exclusively while visible: its
            // buttons are otherwise unreachable on a remote/gamepad-only TV,
            // and focus must not move under the opaque overlay. Checked first,
            // before any playing/overlay/focus handling below.
            if let Some(session) = launch.get_untracked() {
                match launch_input_action(&session.phase, dir) {
                    LaunchInputAction::Confirm => confirm_launch(&base_for_input, launch),
                    LaunchInputAction::Cancel => {
                        cancel_launch(&base_for_input, launch, active_launch_for_input.clone())
                    }
                    LaunchInputAction::Swallow => {}
                }
                return;
            }
            // Back unwinds the deepest layer first, so one key does the
            // obvious thing wherever you are — including closing the library,
            // which previously had no way out at all.
            // Transport keys belong to the player and to nothing else, so
            // they are handled before any navigation and ignored otherwise —
            // Space must not scroll the homescreen.
            if matches!(dir, Direction::PlayPause) {
                if playing.get_untracked().is_some() {
                    play_pause.update(|n| *n = n.wrapping_add(1));
                }
                return;
            }

            if matches!(dir, Direction::Back) {
                if playing.get_untracked().is_some() {
                    playing.set(None);
                } else if overlay.get_untracked().is_some() {
                    overlay.set(None);
                } else if browsing.get_untracked() {
                    browsing.set(false);
                }
                return;
            }

            // The library owns navigation while it is open and nothing is
            // layered above it. Without this, arrow keys moved focus on the
            // homescreen hidden behind it.
            if browsing.get_untracked() && overlay.get_untracked().is_none() {
                let items = browse_items.get_untracked();
                match dir {
                    Direction::Select | Direction::Info => {
                        let idx = browse::flat_index(browse_focus.get_untracked());
                        if let Some(item) = items.get(idx).cloned() {
                            overlay.set(Some(item));
                        }
                    }
                    d => {
                        let grid = browse::grid_for(items.len());
                        browse_focus.set(move_focus(&grid, browse_focus.get_untracked(), d));
                    }
                }
                return;
            }

            match dir {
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
                    // On the hero, Select acts on whichever button is focused;
                    // otherwise Details would be unreachable by remote.
                    if f.on_hero && f.col >= 1 {
                        if let Some(item) = focused_item(&current, f) {
                            overlay.set(Some(item));
                        }
                        return;
                    }
                    if let Some(item) = focused_item(&current, f) {
                        activate_item(
                            item,
                            &base_for_input,
                            launch,
                            active_launch_for_input.clone(),
                            playing,
                            overlay,
                            browsing,
                            requests_media,
                        );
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
    let active_launch_for_rows = active_launch.clone();
    let base_for_browse = base.clone();
    let caps_for_browse = caps.clone();
    let active_launch_for_overlay = active_launch.clone();
    view! {
        <main id="home-player-root" data-testid="root">
            // Nothing to show yet: say why, rather than presenting a black
            // screen that looks identical to a crash.
            {move || rows.get().is_empty().then(|| match load_error.get() {
                Some(err) => view! {
                    <div class="boot boot-error" data-testid="boot-error">
                        <h1>"Can’t reach the backend"</h1>
                        <p class="boot-detail">{err}</p>
                        <p class="boot-hint">
                            "Start it with " <code>"just run"</code>
                            ", then this page recovers on its own."
                        </p>
                    </div>
                }.into_view(),
                None => view! {
                    <div class="boot" data-testid="boot-loading">"Loading…"</div>
                }.into_view(),
            })}
            {move || {
                // Deliberately does NOT read `focus`: doing so re-rendered
                // every card on every keypress, which reset each row's
                // scrollLeft and made the smooth scroll animate from the far
                // left of the row. Focus reaches the cards as a signal.
                let rs = rows.get();
                let base = base_for_view.clone();
                let active_launch = active_launch_for_rows.clone();
                let hero_item = select_hero(&rs);
                view! {
                    {hero_item.map(|hi| {
                        // Spec R7: hero "Details" button opens the detail overlay.
                        let hi_for_details = hi.clone();
                        let hi_for_play = hi.clone();
                        let base_for_play = base.clone();
                        let active_launch_for_play = active_launch.clone();
                        view! {
                            <HeroBanner item=hi base=base.clone()
                                focused=Signal::derive(move || focus.get().on_hero)
                                focused_button=Signal::derive(move || focus.get().col)
                                on_hover=Callback::new(move |btn: usize| {
                                    focus.set(Focus { row: 0, col: btn, on_hero: true })
                                })
                                on_play=Callback::new(move |_| {
                                    // Spec: GPU orchestration — Play on a game shows launch
                                    // progress instead of dispatching Moonlight blind.
                                    let started_game_launch = try_start_game_launch(
                                        &base_for_play,
                                        &hi_for_play,
                                        launch,
                                        active_launch_for_play.clone(),
                                    );
                                    if !started_game_launch {
                                        let action = hi_for_play.action.clone();
                                        spawn_local(async move {
                                            match dispatch(&action).await {
                                                Ok(DispatchOutcome::Play(url)) => playing.set(Some(url)),
                                                // Unreachable from the hero: HeroBanner hides its
                                                // Play button whenever action_type is Details, so
                                                // on_play never fires with a Details outcome here.
                                                Ok(DispatchOutcome::Details(_)) => {}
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
                        let base_for_select = base.clone();
                        let active_launch_for_select = active_launch.clone();
                        let on_select = Callback::new(move |col: usize| {
                            // A click both moves focus and activates, so the card
                            // the pointer hit is the one that ends up highlighted.
                            focus.set(Focus { row: idx, col, on_hero: false });
                            let current = rows.get_untracked();
                            if let Some(item) = current.get(idx).and_then(|r| r.items.get(col)).cloned() {
                                activate_item(
                                    item,
                                    &base_for_select,
                                    launch,
                                    active_launch_for_select.clone(),
                                    playing,
                                    overlay,
                                    browsing,
                                    requests_media,
                                );
                            }
                        });
                        let on_hover = Callback::new(move |col: usize| {
                            focus.set(Focus { row: idx, col, on_hero: false });
                        });
                        view! { <ContentRow row base=base.clone() row_index=idx focus
                                            on_select on_hover /> }
                    }).collect_view()}
                }
            }}
            {move || browsing.get().then(|| {
                let base = base_for_browse.clone();
                let caps = caps_for_browse.clone();
                view! {
                    <BrowseScreen base caps
                        requests_media=requests_media.get()
                        items=browse_items total=browse_total focus=browse_focus
                        on_close=Callback::new(move |_| browsing.set(false))
                        on_activate=Callback::new(move |item: Item| overlay.set(Some(item))) />
                }
            })}
            {move || overlay.get().map(|item| {
                // A job that has finished exists only in the WS-fed map, so
                // graft it on before rendering — otherwise a failed install
                // just silently restores the Install button.
                let item = match installs.get().get(&item.id) {
                    Some(job) => item.with_install_job(job),
                    None => item,
                };
                let base = base.clone();
                let base_for_play = base.clone();
                let base_for_install = base.clone();
                let base_for_cancel = base.clone();
                let item_for_install = item.id.clone();
                let item_for_cancel = item.id.clone();
                let active_launch_for_play = active_launch_for_overlay.clone();
                view! {
                    <DetailOverlay
                        item
                        base
                        on_install=Callback::new(move |_| {
                            let base = base_for_install.clone();
                            let id = item_for_install.clone();
                            spawn_local(async move {
                                if let Err(e) = api::start_install(&base, &id).await {
                                    // The backend forwards game-sync's own
                                    // explanation; it is the actionable one.
                                    leptos::logging::error!("install failed: {e}");
                                }
                            });
                        })
                        on_cancel_install=Callback::new(move |job_id: String| {
                            let base = base_for_cancel.clone();
                            let id = item_for_cancel.clone();
                            spawn_local(async move {
                                if let Err(e) = api::cancel_install(&base, &id, &job_id).await {
                                    leptos::logging::error!("cancel install failed: {e}");
                                }
                            });
                        })
                        on_close=Callback::new(move |_| overlay.set(None))
                        on_play=Callback::new(move |_| {
                            if let Some(it) = overlay.get_untracked() {
                                // Spec: GPU orchestration — Play on a game shows launch
                                // progress instead of dispatching Moonlight blind.
                                let started_game_launch = try_start_game_launch(
                                    &base_for_play,
                                    &it,
                                    launch,
                                    active_launch_for_play.clone(),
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
                <PlayerView url base=backend_base_url() play_pause
                                            on_close=Callback::new(move |_| playing.set(None)) />
            })}
            {
                let base_for_confirm = base_for_launch.clone();
                let base_for_cancel = base_for_launch;
                let active_launch_for_cancel = active_launch.clone();
                view! {
                    <LaunchOverlay
                        session=launch
                        on_confirm=Callback::new(move |_| confirm_launch(&base_for_confirm, launch))
                        on_cancel=Callback::new(move |_| {
                            cancel_launch(&base_for_cancel, launch, active_launch_for_cancel.clone())
                        }) />
                }
            }
        </main>
    }
}
