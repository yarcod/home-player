use leptos::*;

pub mod api;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod dom_nav;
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
pub mod stream_events;

use crate::components::browse;
use crate::components::browse::BrowseScreen;
use crate::components::hero::HeroBanner;
use crate::components::launch_overlay::LaunchOverlay;
use crate::components::overlay::{DetailOverlay, OVERLAY_SCOPE};
use crate::components::player_view::PlayerView;
use crate::components::row::ContentRow;
use crate::config::{backend_base_url, resolve_image_url};
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::select_hero;
use crate::launch_flow::{
    classify_launch_msg, is_connecting, launch_input_action, launch_target, set_launch_target, LaunchInputAction,
    LaunchMsgAction, LaunchTarget,
};
use crate::model::{Action, ActionType, InstallJob, InstallJobMsg, Item, ItemType, LaunchSession, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use crate::stream_events::StreamEvent;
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

/// A stream that hasn't started by now isn't going to. Generous, as Moonlight has
/// to reach a VM that may have only just woken.
const STREAM_START_TIMEOUT_MS: u32 = 120_000;

/// The launch screen's root, for remote navigation.
const LAUNCH_SCOPE: &str = ".launch-overlay";

thread_local! {
    /// What's holding the stream, from the backend's last refusal.
    static RUNNING_APP: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn set_running_app(item_id: Option<String>) {
    RUNNING_APP.with(|r| *r.borrow_mut() = item_id);
}

fn take_running_app() -> Option<String> {
    RUNNING_APP.with(|r| r.borrow_mut().take())
}

/// What the loading screen shows for `item`.
fn target_for(base: &str, item: &Item) -> LaunchTarget {
    LaunchTarget {
        item_id: item.id.clone(),
        title: item.title.clone(),
        backdrop: item.image_url.as_ref().map(|u| resolve_image_url(base, u)),
        logo: item.logo_url.as_ref().map(|u| resolve_image_url(base, u)),
        store: None,
    }
}

fn launch_message(item_id: &str, phase: &str, reason: Option<String>) -> LaunchSession {
    LaunchSession {
        msg_type: "launch_session".into(),
        item_id: item_id.to_string(),
        phase: phase.into(),
        reason,
        blocked_by: Vec::new(),
        action: None,
    }
}

/// Start a launch: show the loading screen at once, ahead of the real progress
/// pushed over `/ws`, then ask the backend. Marks it as the active launch so
/// `classify_launch_msg` accepts messages for it and drops anything addressed to a
/// previous, no-longer-relevant one.
fn start_launch(
    base: &str,
    target: LaunchTarget,
    replace: bool,
    launch: RwSignal<Option<LaunchSession>>,
    active_launch: ActiveLaunch,
) {
    let base = base.to_string();
    let item_id = target.item_id.clone();
    let store = target.store.clone();
    set_launch_target(target);
    *active_launch.borrow_mut() = Some(item_id.clone());
    launch.set(Some(launch_message(&item_id, "allocating", None)));
    spawn_local(async move {
        let result = match &store {
            Some(source) => api::launch_store(&base, source, replace).await,
            None => api::launch_game(&base, &item_id, None, replace).await,
        };
        let Err(error) = result else { return };
        leptos::logging::error!("launch failed: {error:?}");
        // Terminal either way: clear the active session so any later stray
        // message for this item is ignored.
        *active_launch.borrow_mut() = None;
        let session = match error {
            api::LaunchError::AppRunning { item_id: running, title } => {
                set_running_app(running);
                launch_message(&item_id, "app_running", title)
            }
            api::LaunchError::Other(reason) => launch_message(&item_id, "failed", Some(reason)),
        };
        launch.set(Some(session));
    });
}

/// If `item` is a game whose resolved action is Moonlight, claim the GPU and launch
/// it (spec: GPU orchestration) instead of dispatching the action directly. Returns
/// `false` for any other item, so the caller falls back to its normal handling.
fn try_start_game_launch(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    active_launch: ActiveLaunch,
) -> bool {
    if item.item_type != ItemType::Game || item.action.action_type != ActionType::Moonlight {
        return false;
    }
    start_launch(base, target_for(base, item), false, launch, active_launch);
    true
}

/// A store's own client, launched like a game.
fn start_store_launch(
    base: &str,
    source: &str,
    title: &str,
    launch: RwSignal<Option<LaunchSession>>,
    active_launch: ActiveLaunch,
) {
    let target = LaunchTarget {
        item_id: format!("store:{source}"),
        title: title.to_string(),
        store: Some(source.to_string()),
        ..Default::default()
    };
    start_launch(base, target, false, launch, active_launch);
}

/// A Moonlight launch the backend has cleared: start it, and hold the loading
/// screen until the stream is really up, or the home screen would flash in between.
fn start_stream(action: Action, launch: RwSignal<Option<LaunchSession>>) {
    let Some(item_id) = launch.get_untracked().map(|s| s.item_id) else { return };
    launch.set(Some(launch_message(&item_id, "connecting", None)));
    let fail = move |reason: String| {
        launch.set(Some(launch_message(&item_id, "failed", Some(reason))));
    };
    let fail_for_timeout = fail.clone();
    spawn_local(async move {
        if let Err(e) = bridge::launch(&action).await {
            fail(format!("Moonlight didn't start: {e}"));
            return;
        }
        gloo_timers::future::TimeoutFuture::new(STREAM_START_TIMEOUT_MS).await;
        if is_connecting(launch.get_untracked().as_ref()) {
            fail_for_timeout("The stream didn't start. Check that the gaming PC is on.".to_string());
        }
    });
}

/// Activate an item: the one path both the `Select` key and a card click take, so
/// a mouse/touch tap behaves exactly like the remote. Games open their details;
/// everything else dispatches its action, with a `details` outcome opening the
/// overlay for the item that was activated.
fn activate_item(
    item: Item,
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
    // A game opens its details, with Play focused, so each game has a visible Play
    // button and a way to see where it comes from. Hero Play skips this.
    if item.item_type == ItemType::Game {
        overlay.set(Some(item));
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
    provide_context(installs);
    // Store clients that can be opened, and the store a flare asked to show.
    let stores = create_rw_signal(Vec::<(String, String)>::new());
    let browse_source = create_rw_signal(String::new());
    {
        let base = base.clone();
        spawn_local(async move {
            if let Ok(found) = api::fetch_stores(&base).await {
                stores.set(found);
            }
        });
    }
    // Hold the loading screen until the stream is up, and say so if it never was.
    stream_events::register_stream_events(move |event| {
        let waiting = launch.get_untracked();
        match event {
            StreamEvent::Started => {
                if is_connecting(waiting.as_ref()) {
                    launch.set(None);
                }
            }
            StreamEvent::Ended { clean, started } => {
                if let Some(session) = waiting.filter(|s| s.phase == "connecting") {
                    if started && clean {
                        launch.set(None);
                    } else {
                        launch.set(Some(launch_message(
                            &session.item_id,
                            "failed",
                            Some("The stream stopped before the game started.".to_string()),
                        )));
                    }
                }
            }
        }
    });
    // A prompt or failure takes the remote's focus, so Select acts on its buttons.
    create_effect(move |_| {
        if launch.with(|s| s.as_ref().map(|s| s.phase == "app_running" || s.phase == "failed" || s.phase == "pending_confirmation")) == Some(true) {
            let key = launch.with_untracked(|s| s.as_ref().map(|s| format!("{}{}", s.item_id, s.phase))).unwrap_or_default();
            dom_nav::after_render(move || dom_nav::enter(LAUNCH_SCOPE, &key));
        }
    });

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
                    // up. Clear active first so a duplicate `ready` classifies
                    // as Ignore rather than dispatching twice.
                    *active_launch.borrow_mut() = None;
                    if let Some(action) = session.action.clone() {
                        start_stream(action, launch);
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
                if matches!(dir, Direction::Left | Direction::Right | Direction::Up | Direction::Down) {
                    dom_nav::step(LAUNCH_SCOPE, dir);
                    return;
                }
                if matches!(dir, Direction::Select) && dom_nav::activate(LAUNCH_SCOPE) {
                    return;
                }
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

            // The overlay owns input while it's up. Without this a press went to
            // the homescreen hidden behind it, where Select could launch a game.
            if overlay.get_untracked().is_some() {
                match dir {
                    Direction::Select => {
                        dom_nav::activate(OVERLAY_SCOPE);
                    }
                    Direction::Info => overlay.set(None),
                    d => dom_nav::step(OVERLAY_SCOPE, d),
                }
                return;
            }

            // The library owns navigation while it is open and nothing is
            // layered above it. Without this, arrow keys moved focus on the
            // homescreen hidden behind it.
            if browsing.get_untracked() && overlay.get_untracked().is_none() {
                // The filters and A–Z rail have their own focus until left again.
                let in_header = dom_nav::has_focus(browse::HEADER_SCOPE);
                let in_rail = dom_nav::has_focus(browse::RAIL_SCOPE);
                if in_header || in_rail {
                    let scope = if in_header { browse::HEADER_SCOPE } else { browse::RAIL_SCOPE };
                    let leaves = (in_header && matches!(dir, Direction::Down))
                        || (in_rail && matches!(dir, Direction::Left));
                    match dir {
                        Direction::Select => {
                            dom_nav::activate(scope);
                        }
                        _ if leaves => {
                            dom_nav::release(scope);
                            // The list may have been scrolled away from its
                            // focused card in the meantime; bring it back.
                            browse_focus.update(|_| {});
                        }
                        // The rail is one column, so Right has nowhere to go
                        // and must not step along it as if it were Down.
                        Direction::Right if in_rail => {}
                        d => dom_nav::step(scope, d),
                    }
                    return;
                }
                let f = browse_focus.get_untracked();
                if matches!(dir, Direction::Up) && f.row == 0 {
                    dom_nav::step(browse::HEADER_SCOPE, dir);
                    return;
                }
                let items = browse_items.get_untracked();
                if matches!(dir, Direction::Right) && browse::enters_rail(f, items.len()) {
                    // At the letter you're looking at, not back at the top.
                    dom_nav::enter_at(browse::RAIL_SCOPE, "[aria-current]");
                    return;
                }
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
                        // The hero's Play button plays; only cards open details.
                        if f.on_hero
                            && try_start_game_launch(
                                &base_for_input,
                                &item,
                                launch,
                                active_launch_for_input.clone(),
                            )
                        {
                            return;
                        }
                        activate_item(
                            item,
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
    let active_launch_for_browse = active_launch.clone();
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
                        let on_select = Callback::new(move |col: usize| {
                            // A click both moves focus and activates, so the card
                            // the pointer hit is the one that ends up highlighted.
                            focus.set(Focus { row: idx, col, on_hero: false });
                            let current = rows.get_untracked();
                            if let Some(item) = current.get(idx).and_then(|r| r.items.get(col)).cloned() {
                                activate_item(
                                    item,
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
                let base_for_store = base_for_browse.clone();
                let active_launch_for_store = active_launch_for_browse.clone();
                // One visit's worth: the library's own entry opens it unfiltered.
                let initial_source = browse_source.get_untracked();
                browse_source.set(String::new());
                let base = base_for_browse.clone();
                let caps = caps_for_browse.clone();
                view! {
                    <BrowseScreen base caps
                        requests_media=requests_media.get()
                        initial_source=initial_source
                        stores=stores.get()
                        on_open_store=Callback::new({
                            let base = base_for_store.clone();
                            let active_launch = active_launch_for_store.clone();
                            move |source: String| {
                                let title = stores.with_untracked(|all| {
                                    all.iter().find(|(s, _)| *s == source).map(|(_, t)| t.clone())
                                }).unwrap_or_default();
                                start_store_launch(&base, &source, &title, launch, active_launch.clone());
                            }
                        })
                        items=browse_items total=browse_total focus=browse_focus
                        on_close=Callback::new(move |_| browsing.set(false))
                        on_activate=Callback::new(move |item: Item| overlay.set(Some(item))) />
                }
            })}
            {move || overlay.get().map(|item| {
                // A job that has finished exists only in the WS-fed map, so
                // graft it on before rendering — otherwise a failed install
                // just silently restores the Install button.
                // Prefer the row's copy: once installed, the game can be played
                // from here without closing and reopening this.
                let item = rows.with(|rows| {
                    rows.iter().flat_map(|r| r.items.iter()).find(|i| i.id == item.id).cloned()
                }).unwrap_or(item);
                let item = match installs.get().get(&item.id) {
                    Some(job) if job.state != "done" => item.with_install_job(job),
                    _ => item,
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
                                    let job = InstallJob {
                                        job_id: String::new(),
                                        game_id: id.clone(),
                                        state: "failed".to_string(),
                                        percent: None,
                                        bytes_done: None,
                                        bytes_total: None,
                                        eta: None,
                                        reason: Some(e),
                                        cancellable: false,
                                    };
                                    installs.update(|m| {
                                        m.insert(id, job);
                                    });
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
                        on_source=Callback::new(move |source: String| {
                            overlay.set(None);
                            requests_media.set(None);
                            // Remounts with the filter if the library was open.
                            browsing.set(false);
                            browse_source.set(source);
                            browsing.set(true);
                        })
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
                let base_for_replace = base_for_launch.clone();
                let active_launch_for_replace = active_launch.clone();
                let base_for_cancel = base_for_launch;
                let active_launch_for_cancel = active_launch.clone();
                view! {
                    <LaunchOverlay
                        session=launch
                        on_confirm=Callback::new(move |_| confirm_launch(&base_for_confirm, launch))
                        on_replace=Callback::new({
                            let base = base_for_replace.clone();
                            let active_launch = active_launch_for_replace.clone();
                            move |_| {
                                if let Some(target) = launch_target() {
                                    start_launch(&base, target, true, launch, active_launch.clone());
                                }
                            }
                        })
                        on_resume=Callback::new({
                            let base = base_for_replace.clone();
                            let active_launch = active_launch_for_replace.clone();
                            move |_| {
                                // Only a game this backend started can be named.
                                let running = take_running_app().and_then(|id| {
                                    rows.with_untracked(|rows| {
                                        rows.iter().flat_map(|r| r.items.iter()).find(|i| i.id == id).cloned()
                                    })
                                });
                                match running {
                                    Some(item) => {
                                        try_start_game_launch(&base, &item, launch, active_launch.clone());
                                    }
                                    None => launch.set(None),
                                }
                            }
                        })
                        on_cancel=Callback::new(move |_| {
                            cancel_launch(&base_for_cancel, launch, active_launch_for_cancel.clone())
                        }) />
                }
            }
        </main>
    }
}
