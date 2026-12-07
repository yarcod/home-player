use leptos::*;

pub mod api;
pub mod app_events;
pub mod art;
pub mod attention;
pub mod bridge;
pub mod components;
pub mod config;
pub mod dispatch;
pub mod dom_nav;
pub mod freshness;
pub mod game_state;
pub mod hero;
pub mod i18n;
pub mod history;
pub mod input;
pub mod launch_flow;
pub mod launcher;
pub mod live;
pub mod motion;
pub mod model;
pub mod nav;
pub mod pads;
pub mod player;
pub mod player_fmt;
pub mod player_keys;
pub mod reporter;
pub mod scroll;
pub mod search_state;
pub mod sections;
pub mod stream_events;
pub mod transition;

use crate::components::browse;
use crate::components::browse::BrowseScreen;
use crate::components::filter_menu;
use crate::components::context_menu::{
    has_resume_point, offers_prepare, opens_menu, watched_target, ContextMenu, CONTEXT_SCOPE,
};
use crate::components::details_page::{self, DetailsPage, GameExtras, Opening, Picture, PlayFrom, Prompt, DETAILS_SCOPE};
use crate::components::home_assistant::{self as home_screen, HomeAssistantScreen, HA_SCOPE};
use crate::components::settings::SettingsScreen;
use crate::components::update_notice::UpdateNotice;
use crate::components::search::{self, SearchScreen, VoiceStatus};
use crate::i18n::t;
use crate::components::hero::{EdgeTurn, HeroBanner, Wall};
use crate::components::launch_overlay::LaunchOverlay;
use crate::components::overlay::{DetailOverlay, OVERLAY_SCOPE};
use crate::components::pc_pill::{now_s, pill_shown, PcPill};
use crate::components::player_view::PlayerView;
use crate::components::rail::Rail;
use crate::components::row::ContentRow;
use crate::components::series::{SeriesScreen, EPISODES_SCOPE, SEASONS_SCOPE};
use crate::config::{backend_base_url, resolve_image_url};
use crate::dispatch::{dispatch, DispatchOutcome};
use crate::hero::{carousel_settled, pointer_edge, select_slides, step_slide, HOLD_AFTER_INPUT_MS};
use crate::launcher::{LaunchStage, Launcher, Source};
use crate::motion::{Level, Rect};
use crate::transition::{Event, Phase};
use crate::launch_flow::{
    classify_launch_msg, clear_waking, is_connecting, launch_input_action, launch_target, note_waking, page_back,
    set_launch_target, LaunchInputAction, LaunchMsgAction, LaunchTarget, PageBack, PagePlay,
};
use crate::model::{Action, ActionType, InstallJob, InstallJobMsg, Item, ItemType, LaunchSession, Row};
use crate::nav::{move_focus, Direction, Focus, Grid};
use crate::sections::{section_rows, Section, SECTIONS};
use crate::stream_events::StreamEvent;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// The item id of the launch currently shown/tracked, shared by
/// `try_start_game_launch`, the `on_launch` WS handler, and the cancel
/// handler. This is the single source of truth for "which session is the
/// user's" — messages for any other item are dropped (see `classify_launch_msg`).
type ActiveLaunch = Rc<RefCell<Option<String>>>;

/// How the launch in `launch` is shown, beside the session itself.
#[derive(Clone, Copy)]
struct LaunchUi {
    /// It belongs to a game's page, which shows it (or, after Back, the pill on
    /// home does): no launch screen.
    quiet: RwSignal<bool>,
    /// Play was pressed, so a `ready` launch may start the stream.
    play_pressed: RwSignal<bool>,
}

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

/// The currently focused item (`slide` when on_hero). Used by Info (spec R7).
pub fn focused_item(rows: &[Row], focus: Focus, slide: Option<&Item>) -> Option<Item> {
    if focus.on_hero {
        return slide.cloned();
    }
    rows.get(focus.row)?.items.get(focus.col).cloned()
}

/// Resolve the action of the currently focused item (`slide` when on_hero).
pub fn selected_action(rows: &[Row], focus: Focus, slide: Option<&Item>) -> Option<Action> {
    focused_item(rows, focus, slide).map(|i| i.action)
}

/// Where focus starts in a section: on the hero if it has one.
pub fn section_start(has_slides: bool) -> Focus {
    Focus { row: 0, col: 0, on_hero: has_slides }
}

/// Where Select on an item leads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SelectRoute {
    /// The game catalogue.
    Browse,
    /// The requests overflow.
    Requests,
    /// A series' seasons.
    Series,
    /// A film's, episode's or game's own page.
    DetailsPage,
    /// Whatever its action does.
    Dispatch,
}

/// A film or episode that can be streamed, so it has a page and goes in through
/// its poster.
pub fn is_film(item: &Item) -> bool {
    matches!(item.item_type, ItemType::Movie | ItemType::Episode) && item.action.action_type == ActionType::Url
}

/// An Android app, which opens from its icon (see `Launcher::play_app`).
pub fn is_android_app(item: &Item) -> bool {
    item.item_type == ItemType::App
        && item.action.action_type == ActionType::Exec
        && item.action.value.starts_with("android-launch ")
}

pub fn select_route(item: &Item) -> SelectRoute {
    if item.is_browse_entry() {
        SelectRoute::Browse
    } else if item.is_requests_overflow() {
        SelectRoute::Requests
    } else if item.item_type == ItemType::Series {
        SelectRoute::Series
    } else if is_film(item) || item.item_type == ItemType::Game {
        SelectRoute::DetailsPage
    } else {
        SelectRoute::Dispatch
    }
}

/// Rows must not be rebuilt now: a launch is mid-motion, a film's page is open
/// and its card, which its picture flies back to, must stay put, or a film or app
/// is up, where nobody sees the rows and a rebuild would only steal from the picture.
pub fn rows_held(phase: &Phase, page_open: bool) -> bool {
    page_open || !matches!(phase, Phase::Idle)
}

/// Which build of a row this is: its place, its id, and a count that moves on
/// each time its content changes.
pub type RowKey = (usize, String, u64);

/// `next`, each row keyed so that a row unchanged since `prev` keeps its key, and
/// with it its cards and pictures. A changed or moved row gets a key never used.
pub fn keyed_rows(prev: &[(RowKey, Row)], next: Vec<Row>) -> Vec<(RowKey, Row)> {
    let mut fresh = prev.iter().map(|((_, _, n), _)| *n).max().map_or(0, |n| n + 1);
    next.into_iter()
        .enumerate()
        .map(|(idx, row)| {
            let kept = prev
                .get(idx)
                .filter(|((_, id, _), old)| *id == row.id && *old == row)
                .map(|(key, _)| key.clone());
            let key = kept.unwrap_or_else(|| {
                fresh += 1;
                (idx, row.id.clone(), fresh - 1)
            });
            (key, row)
        })
        .collect()
}

/// New rows arrived. Unless `held` they're returned to apply; otherwise they
/// wait in `pending`, newest only, so nothing heavy runs under the motion.
pub fn offer_rows(pending: &mut Option<Vec<Row>>, held: bool, rows: Vec<Row>) -> Option<Vec<Row>> {
    if held {
        *pending = Some(rows);
        None
    } else {
        *pending = None;
        Some(rows)
    }
}

/// The rows held back, once nothing holds them.
pub fn release_rows(pending: &mut Option<Vec<Row>>, held: bool) -> Option<Vec<Row>> {
    if held {
        None
    } else {
        pending.take()
    }
}

/// What shows `item_id` on screen, a card on home or an episode's still on its
/// seasons screen, with its rect and the picture it shows. None if it isn't in
/// the DOM or is off screen, as nothing should fly from there.
fn card_on_screen(item_id: &str) -> Option<(web_sys::Element, Rect, Option<String>)> {
    let id = item_id.replace('"', "\\\"");
    let document = gloo_utils::document();
    let card = document
        .query_selector(&format!(".search-screen [data-item=\"{id}\"]"))
        .ok()
        .flatten()
        .or_else(|| document.query_selector(&format!(".rows [data-item=\"{id}\"]")).ok().flatten())
        .or_else(|| {
            document
                .query_selector(&format!(".series-episodes [data-nav=\"{id}\"] .episode-still"))
                .ok()
                .flatten()
        })?;
    let rect = motion::rect_of(&card);
    let (width, height) = motion::viewport();
    let visible = rect.width > 0.0 && rect.left < width && rect.left + rect.width > 0.0
        && rect.top < height && rect.top + rect.height > 0.0;
    let picture = card.query_selector("img").ok().flatten().and_then(|img| img.get_attribute("src"));
    visible.then_some((card, rect, picture))
}

/// The page's picture when opened from a card: the card's own, in its shape.
pub fn card_picture(src: Option<String>, rect: Rect, box_art: bool) -> Option<Picture> {
    // A cover on a wide card is still a portrait picture, and is cropped to a strip
    // in a landscape slot.
    src.map(|src| Picture { src, landscape: rect.width > rect.height && !box_art })
}

/// The card a page's poster flew from stays empty until the poster is back. It is
/// only made transparent, so its layer stays painted and ready for the landing.
/// Nothing flies with fades only, so then the card just stays where it is.
pub fn hide_card_under_poster(details: RwSignal<Option<Opening>>) {
    let hidden = store_value(None::<web_sys::HtmlElement>);
    create_effect(move |_| {
        let id = details.with(|d| {
            d.as_ref().filter(|o| o.from.is_some() && motion::level() == Level::Full).map(|o| o.item.id.clone())
        });
        if let Some(card) = hidden.get_value() {
            let _ = card.style().remove_property("opacity");
        }
        let card = id
            .and_then(|id| card_on_screen(&id))
            .and_then(|(card, _, _)| card.dyn_into::<web_sys::HtmlElement>().ok());
        if let Some(card) = &card {
            let _ = card.style().set_property("opacity", "0");
        }
        hidden.set_value(card);
    });
}

/// Where a film's picture is on screen to launch it without its page: its card,
/// or nowhere (then it appears in the middle).
fn card_source(item: &Item, base: &str) -> Source {
    match card_on_screen(&item.id) {
        Some((card, rect, picture)) => Source {
            picture,
            rect: Some(rect),
            hide: card.dyn_into::<web_sys::HtmlElement>().ok(),
            ..Default::default()
        },
        None => {
            let picture = details_page::default_picture(item, base);
            Source {
                landscape: picture.as_ref().map(|p| p.landscape).unwrap_or(false),
                picture: picture.map(|p| p.src),
                ..Default::default()
            }
        }
    }
}

/// Where the open page's picture is, exactly as drawn, for Play to take it from.
fn page_source(picture: Option<&Picture>) -> Source {
    let (slot, pose) = details_page::picture_pose().unwrap_or_else(|| {
        let landscape = picture.map(|p| p.landscape).unwrap_or(false);
        (details_page::slot_rect(landscape, motion::viewport().0), None)
    });
    Source { picture: picture.map(|p| p.src.clone()), rect: Some(slot), pose, ..Default::default() }
}

/// The hero's picture as it's drawn now (drift included) and its source, for Play
/// to go straight into it.
fn hero_art_on_screen() -> Option<(Rect, Option<String>, web_sys::HtmlElement)> {
    let list = gloo_utils::document().query_selector_all(".wall img.in").ok()?;
    let img = list.item(list.length().checked_sub(1)?)?.dyn_into::<web_sys::HtmlElement>().ok()?;
    Some((motion::rect_of(&img), img.get_attribute("src"), img))
}

/// A stream that hasn't started by now isn't going to. Generous, as Moonlight has
/// to reach a VM that may have only just woken.
const STREAM_START_TIMEOUT_MS: u32 = 120_000;
/// The stream is up and held, waiting for the game itself to show.
const STARTING_GAME: &str = "starting_game";
/// How often the home screen re-reads the update status.
const UPDATE_NOTICE_REFRESH_MS: u64 = 60 * 60 * 1000;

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
        profile: None,
        release_at: None,
    }
}

/// Start a launch: show its progress at once, ahead of the real progress pushed
/// over `/ws`, then ask the backend. Marks it as the active launch so
/// `classify_launch_msg` accepts messages for it and drops anything addressed to a
/// previous, no-longer-relevant one.
///
/// `show_overlay` puts up the loading screen and counts as Play pressed. Without
/// it the launch is a game page's: the page shows it and Play comes later.
/// `profile` overrides the game's GPU share for this claim.
#[allow(clippy::too_many_arguments)]
fn start_launch(
    base: &str,
    target: LaunchTarget,
    profile: Option<String>,
    replace: bool,
    show_overlay: bool,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    active_launch: ActiveLaunch,
) {
    let base = base.to_string();
    let item_id = target.item_id.clone();
    let store = target.store.clone();
    set_launch_target(target);
    *active_launch.borrow_mut() = Some(item_id.clone());
    batch(|| {
        ui.quiet.set(!show_overlay);
        if show_overlay {
            ui.play_pressed.set(true);
        }
        launch.set(Some(launch_message(&item_id, "allocating", None)));
    });
    let claimed = item_id.clone();
    launch_flow::track_claim(&claimed, async move {
        let result = match &store {
            Some(source) => api::launch_store(&base, source, replace).await,
            None => api::launch_game(&base, &item_id, profile.as_deref(), replace).await,
        };
        let Err(error) = result else { return };
        leptos::logging::error!("launch failed: {error:?}");
        // Another launch has taken over since: this one's failure isn't news.
        if active_launch.borrow().as_deref() != Some(item_id.as_str()) {
            return;
        }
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
    ui: LaunchUi,
    active_launch: ActiveLaunch,
) -> bool {
    if !is_launchable_game(item) {
        return false;
    }
    start_launch(base, target_for(base, item), None, false, true, launch, ui, active_launch);
    true
}

/// An installed game that streams, so it has a GPU to claim.
fn is_launchable_game(item: &Item) -> bool {
    item.item_type == ItemType::Game && item.action.action_type == ActionType::Moonlight
}

/// A game's page has opened: start claiming the GPU and waking the PC, quietly,
/// and note the share a claim kept from the last game has, if any is still kept.
fn claim_for_page(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    warm_profile: RwSignal<Option<String>>,
    active_launch: ActiveLaunch,
) {
    let kept = launch
        .get_untracked()
        .filter(|s| ui.quiet.get_untracked() && s.release_at.map(|at| at > now_s()).unwrap_or(false))
        .and_then(|s| s.profile);
    warm_profile.set(kept);
    if !is_launchable_game(item) {
        return;
    }
    ui.play_pressed.set(false);
    start_launch(base, target_for(base, item), None, false, false, launch, ui, active_launch);
}

/// The launch is cleared to stream: the loading screen takes over from the game's
/// page, which goes underneath it, and Moonlight starts. A game going in from its
/// page is already in the spotlight: Moonlight opens held behind the kiosk, and
/// the launcher goes in when the stream starts.
fn begin_stream(
    action: Action,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    details: RwSignal<Option<Opening>>,
    active_launch: &ActiveLaunch,
    launcher: Launcher,
) {
    // Cleared first so a duplicate `ready` classifies as Ignore rather than
    // dispatching twice.
    *active_launch.borrow_mut() = None;
    if launcher.game_holding() {
        let token = launcher.dispatch_token();
        start_stream(action, launch, Some((launcher, token)));
        return;
    }
    let item_id = launch.get_untracked().map(|s| s.item_id);
    batch(|| {
        ui.quiet.set(false);
        if item_id.is_some() && details.with_untracked(|d| d.as_ref().map(|o| o.item.id.clone())) == item_id {
            details.set(None);
        }
    });
    start_stream(action, launch, None);
}

/// Tell the backend this box's Moonlight is streaming (`live`) or no longer
/// is, for what counts as the TV being in use.
fn report_stream(base: &str, live: bool) {
    let base = base.to_string();
    spawn_local(async move {
        let from_tv = crate::bridge::is_tv();
        let result = if live {
            api::report_stream_started(&base, from_tv).await
        } else {
            api::report_stream_ended(&base, from_tv).await
        };
        if let Err(e) = result {
            web_sys::console::warn_1(&format!("home-player: could not report the stream's state: {e}").into());
        }
    });
}

/// Play on a game's page. If the PC is ready, in; otherwise the launch goes in
/// when it is (see `classify_launch_msg`), or starts again if it had stopped.
fn play_game_page(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    details: RwSignal<Option<Opening>>,
    active_launch: ActiveLaunch,
    launcher: Launcher,
) {
    let mine = launch.get_untracked().filter(|s| s.item_id == item.id);
    let active = active_launch.borrow().as_deref() == Some(item.id.as_str());
    match launch_flow::page_play(mine.as_ref(), active) {
        PagePlay::Dispatch => {
            ui.play_pressed.set(true);
            if let Some(action) = mine.and_then(|s| s.action) {
                begin_stream(action, launch, ui, details, &active_launch, launcher);
            }
        }
        PagePlay::Wait => ui.play_pressed.set(true),
        PagePlay::Start => {
            start_launch(base, target_for(base, item), None, false, false, launch, ui, active_launch);
            ui.play_pressed.set(true);
        }
    }
}

/// What lets a game's spotlight launch go (see `Launcher::play_game`): as Back on
/// its page, keeping a granted claim or cancelling a prompt. Once its stream was
/// dispatched (the launcher has stopped any it spawned) the claim is kept as a
/// ready one, and the launch becomes the active one again, so the messages that
/// follow the leave reach it and the pill shows.
fn game_abandon(base: &str, item: &Item, launch: RwSignal<Option<LaunchSession>>, ui: LaunchUi, active_launch: ActiveLaunch) -> Rc<dyn Fn(bool)> {
    let (base, item) = (base.to_string(), item.clone());
    Rc::new(move |spawned| {
        let connecting = launch.with_untracked(|s| s.as_ref().is_some_and(|s| s.item_id == item.id && s.phase == "connecting"));
        let dispatched = spawned || connecting;
        if dispatched {
            launch.set(Some(launch_flow::kept_session(&item.id)));
        }
        leave_game_page(&base, &item, launch, ui, active_launch.clone());
        if dispatched {
            *active_launch.borrow_mut() = Some(item.id.clone());
        }
    })
}

/// Play on a game, from its page, the hero or a card's menu: the lights go
/// down, its picture (from `source`) waits in the spotlight, and it goes in when
/// its stream starts. Getting the PC ready starts now if it hadn't. False for
/// anything but a game that streams.
#[allow(clippy::too_many_arguments)]
fn play_game_spotlight(
    base: &str,
    item: &Item,
    source: Source,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    details: RwSignal<Option<Opening>>,
    active_launch: ActiveLaunch,
    launcher: Launcher,
) -> bool {
    if !is_launchable_game(item) {
        return false;
    }
    if launcher.phase.get_untracked() != Phase::Idle {
        return true;
    }
    launcher.play_game(source, game_abandon(base, item, launch, ui, active_launch.clone()));
    launcher.follow_game(&item.id);
    play_game_page(base, item, launch, ui, details, active_launch, launcher);
    true
}

/// Leaving a game's page, however: a granted claim is kept, with the waking PC,
/// for the next game; a prompt is cancelled as the launch screen does.
fn leave_game_page(
    base: &str,
    item: &Item,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    active_launch: ActiveLaunch,
) {
    if item.item_type != ItemType::Game {
        return;
    }
    let mine = launch.get_untracked().filter(|s| s.item_id == item.id && ui.quiet.get_untracked());
    match page_back(mine.as_ref()) {
        PageBack::Close => {}
        PageBack::Cancel => cancel_launch(base, launch, active_launch),
        PageBack::Leave => {
            // Not going in after all: a `ready` arriving now must not start the game.
            ui.play_pressed.set(false);
            let base = base.to_string();
            let item_id = item.id.clone();
            spawn_local(async move {
                // After the claim itself, or the leave could arrive first and the
                // claim then be kept by nobody.
                launch_flow::claim_settled(&item_id).await;
                if let Err(e) = api::launch_leave(&base, &item_id).await {
                    leptos::logging::error!("launch_leave failed: {e}");
                }
            });
        }
    }
}

/// "Prepare the gaming PC" on a game's card: claim the GPU with that game's
/// share and wake the PC, without playing anything. It is followed as a claim
/// kept after Back: quietly, with nothing taking focus, the pill saying how the
/// PC is getting on until the backend lets the claim go, and Play on any game
/// then claiming again on the warm PC.
fn prepare_pc(base: &str, item: &Item, launch: RwSignal<Option<LaunchSession>>, ui: LaunchUi, active_launch: ActiveLaunch) {
    let base = base.to_string();
    let item_id = item.id.clone();
    set_launch_target(target_for(&base, item));
    *active_launch.borrow_mut() = Some(item_id.clone());
    batch(|| {
        ui.quiet.set(true);
        ui.play_pressed.set(false);
        launch.set(Some(launch_message(&item_id, "allocating", None)));
    });
    let claimed = item_id.clone();
    launch_flow::track_claim(&claimed, async move {
        let Err(error) = api::prepare_game(&base, &item_id).await else { return };
        leptos::logging::error!("prepare failed: {error:?}");
        // Nothing to show it on: the pill only follows a claim being kept.
        if active_launch.borrow().as_deref() == Some(item_id.as_str()) {
            *active_launch.borrow_mut() = None;
            launch.set(None);
        }
    });
}

/// A store's own client, launched like a game.
fn start_store_launch(
    base: &str,
    source: &str,
    title: &str,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    active_launch: ActiveLaunch,
) {
    let target = LaunchTarget {
        item_id: format!("store:{source}"),
        title: title.to_string(),
        store: Some(source.to_string()),
        ..Default::default()
    };
    start_launch(base, target, None, false, true, launch, ui, active_launch);
}

/// A Moonlight launch the backend has cleared: start it, and hold the loading
/// screen until the stream is really up, or the home screen would flash in between.
/// `held_for` is a game in the spotlight and its launch's token: Moonlight's
/// window is kept out of sight behind the kiosk until revealed, and isn't
/// started at all if that launch was let go while the hold was being set up.
fn start_stream(action: Action, launch: RwSignal<Option<LaunchSession>>, held_for: Option<(Launcher, u32)>) {
    let Some(item_id) = launch.get_untracked().map(|s| s.item_id) else { return };
    launch.set(Some(launch_message(&item_id, "connecting", None)));
    let launching = item_id.clone();
    let fail = move |reason: String| {
        launch.set(Some(launch_message(&item_id, "failed", Some(reason))));
    };
    let fail_for_timeout = fail.clone();
    spawn_local(async move {
        if let Some((launcher, token)) = held_for {
            bridge::hold_front(true).await;
            let same = launch.with_untracked(|s| s.as_ref().map(|s| s.item_id == launching)) == Some(true);
            if !(same && launcher.still_launching(token)) {
                bridge::hold_front(false).await;
                return;
            }
            launcher.stream_spawned(token);
        }
        let started = if held_for.is_some() { bridge::launch(&action).await } else { bridge::launch_unheld(&action).await };
        if let Err(e) = started {
            fail(t::games_error_moonlight(e.to_string()));
            return;
        }
        gloo_timers::future::TimeoutFuture::new(STREAM_START_TIMEOUT_MS).await;
        if is_connecting(launch.get_untracked().as_ref()) {
            fail_for_timeout(t::games_error_stream_timeout());
        }
    });
}

/// Open a film's or episode's page, its poster setting off from its card if
/// that's on screen.
fn open_details_page(item: Item, details: RwSignal<Option<Opening>>) {
    let (from, picture) = match card_on_screen(&item.id) {
        Some((_, rect, src)) => (Some(rect), card_picture(src, rect, crate::hero::is_box_art_only(&item))),
        None => (None, None),
    };
    details.set(Some(Opening { item, from, picture }));
}

/// Activate an item: the one path both the `Select` key and a card click take, so
/// a mouse/touch tap behaves exactly like the remote (see `select_route`). Films
/// and episodes open their page, games their details; everything else dispatches
/// its action, with a `details` outcome opening the overlay for the item.
#[allow(clippy::too_many_arguments)]
fn activate_item(
    item: Item,
    playing: RwSignal<Option<String>>,
    overlay: RwSignal<Option<Item>>,
    browsing: RwSignal<bool>,
    requests_media: RwSignal<Option<String>>,
    library_kind: RwSignal<Option<String>>,
    series: RwSignal<Option<String>>,
    details: RwSignal<Option<Opening>>,
    launcher: Launcher,
) {
    // Handled here rather than in the Select branch so a mouse click on the
    // card does the same thing as the remote.
    match select_route(&item) {
        SelectRoute::Browse => {
            requests_media.set(None);
            library_kind.set(None);
            browsing.set(true);
            return;
        }
        SelectRoute::Requests => {
            requests_media.set(Some(item.overflow_media().to_string()));
            library_kind.set(None);
            browsing.set(true);
            return;
        }
        // A series has no one thing to play, so it opens its seasons.
        SelectRoute::Series => {
            series.set(item.series_id().map(str::to_string));
            return;
        }
        // Play on the page goes in through the poster. A game's page also starts
        // getting the gaming PC ready as it opens. Hero Play skips the page.
        SelectRoute::DetailsPage => {
            open_details_page(item, details);
            return;
        }
        SelectRoute::Dispatch => {}
    }
    if is_android_app(&item) {
        let from = card_on_screen(&item.id).map(|(_, rect, _)| rect);
        let icon = item.poster_url.as_deref().map(|raw| resolve_image_url(&backend_base_url(), raw));
        launcher.play_app(&item, from, icon);
        return;
    }
    let action = item.action.clone();
    spawn_local(async move {
        match dispatch(&action).await {
            Ok(DispatchOutcome::Play(url)) => {
                launcher.set_now_playing(&item);
                playing.set(Some(url));
            }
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
            launch_flow::claim_settled(&item_id).await;
            if let Err(e) = api::launch_cancel(&base, &item_id).await {
                leptos::logging::error!("launch_cancel failed: {e}");
            }
        });
    }
    clear_waking();
    // Clear active first so any launch_session message racing this cancel
    // (e.g. a `failed`) classifies as Ignore instead of resurrecting the
    // overlay we're about to dismiss.
    *active_launch.borrow_mut() = None;
    launch.set(None);
}

type Installs = RwSignal<std::collections::HashMap<String, InstallJob>>;

/// Install a game. A refusal is kept as a failed job, so the reason is shown
/// where the Install button was: the backend forwards game-sync's own
/// explanation, and it is the actionable one.
fn install_game(base: &str, item_id: &str, installs: Installs) {
    let base = base.to_string();
    let id = item_id.to_string();
    spawn_local(async move {
        if let Err(e) = api::start_install(&base, &id).await {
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
}

fn cancel_game_install(base: &str, item_id: &str, job_id: String) {
    let base = base.to_string();
    let id = item_id.to_string();
    spawn_local(async move {
        if let Err(e) = api::cancel_install(&base, &id, &job_id).await {
            leptos::logging::error!("cancel install failed: {e}");
        }
    });
}

/// The game as the backend has it now that its install is done, launchable. A
/// few tries, as game-sync may take a moment to report it installed.
async fn installed_copy(base: &str, caps: &[config::Capability], item: &Item) -> Option<Item> {
    for attempt in 0..3 {
        if attempt > 0 {
            gloo_timers::future::TimeoutFuture::new(3_000).await;
        }
        if let Ok(found) = api::fetch_catalogue(base, caps, item.source(), Some(&item.title), false, 50, 0).await {
            if let Some(now) = found.items.into_iter().find(|i| i.id == item.id && is_launchable_game(i)) {
                return Some(now);
            }
        }
    }
    None
}

/// What a game's page needs from the app.
struct GamePage {
    base: String,
    item: Item,
    launch: RwSignal<Option<LaunchSession>>,
    ui: LaunchUi,
    warm_profile: RwSignal<Option<String>>,
    details: RwSignal<Option<Opening>>,
    installs: Installs,
    active_launch: ActiveLaunch,
    /// Keep or cancel the page's launch as it goes (see `leave_game_page`).
    leave: Rc<dyn Fn()>,
    /// Back, as the remote's.
    close: Rc<dyn Fn()>,
    requests_media: RwSignal<Option<String>>,
    browsing: RwSignal<bool>,
    browse_source: RwSignal<String>,
    rows: RwSignal<Vec<Row>>,
    /// The game as it is now, once an install finished on the page.
    fresh: RwSignal<Option<Item>>,
}

/// A game's page's launch and controls, wired to the app.
fn game_extras(page: GamePage) -> GameExtras {
    let GamePage {
        base, item, launch, ui, warm_profile, details, installs, active_launch, leave, close, requests_media,
        browsing, browse_source, rows, fresh,
    } = page;
    let id = item.id.clone();
    let on_install = Callback::new({
        let (base, id) = (base.clone(), id.clone());
        move |_| install_game(&base, &id, installs)
    });
    let on_cancel_install = Callback::new({
        let (base, id) = (base.clone(), id.clone());
        move |job_id: String| cancel_game_install(&base, &id, job_id)
    });
    let on_source = Callback::new(move |source: String| {
        leave();
        batch(|| {
            details.set(None);
            requests_media.set(None);
            // Remounts with the filter if the library was open.
            browsing.set(false);
            browse_source.set(source);
            browsing.set(true);
        });
    });
    // The share is saved first, then claimed again with it.
    let on_profile = Callback::new({
        let (base, item, active_launch) = (base.clone(), item.clone(), active_launch.clone());
        move |profile: String| {
            let (base, item, active_launch) = (base.clone(), item.clone(), active_launch.clone());
            spawn_local(async move {
                if let Err(e) = api::put_gpu_profile(&base, &item.id, &profile).await {
                    leptos::logging::error!("put_gpu_profile failed: {e}");
                    return;
                }
                let still_open = details.with_untracked(|d| d.as_ref().map(|o| o.item.id == item.id)) == Some(true);
                let item = fresh.get_untracked().filter(|f| f.id == item.id).unwrap_or(item);
                if still_open && is_launchable_game(&item) {
                    let target = target_for(&base, &item);
                    start_launch(&base, target, Some(profile), false, false, launch, ui, active_launch);
                }
            });
        }
    });
    let on_prompt = Callback::new(move |prompt: Prompt| match prompt {
        Prompt::Confirm => confirm_launch(&base, launch),
        Prompt::Replace => {
            start_launch(&base, target_for(&base, &item), None, true, false, launch, ui, active_launch.clone());
            // "Quit it and play".
            ui.play_pressed.set(true);
        }
        Prompt::Resume => {
            details.set(None);
            // Only a game this backend started can be named.
            let running = take_running_app().and_then(|id| {
                rows.with_untracked(|rows| rows.iter().flat_map(|r| r.items.iter()).find(|i| i.id == id).cloned())
            });
            match running {
                Some(item) => {
                    try_start_game_launch(&base, &item, launch, ui, active_launch.clone());
                }
                None => launch.set(None),
            }
        }
        Prompt::Cancel => {
            cancel_launch(&base, launch, active_launch.clone());
            close();
        }
    });
    GameExtras {
        session: launch.into(),
        warm_profile: warm_profile.into(),
        on_install,
        on_cancel_install,
        on_source: Some(on_source),
        on_profile,
        on_prompt,
        fresh: fresh.into(),
    }
}

#[component]
pub fn App() -> impl IntoView {
    bridge::install_browser_stub_if_absent();
    let base = backend_base_url();
    let caps = bridge::host_capabilities();

    let rows = create_rw_signal(Vec::<Row>::new());
    // Which section the side rail has chosen, and everything that follows from it.
    // Memos, so a poll that changes nothing rebuilds nothing.
    let section = create_rw_signal(Section::Home);
    let shown_rows = create_memo(move |_| rows.with(|r| section_rows(r, section.get())));
    let slides = create_memo(move |_| shown_rows.with(|r| select_slides(r)));
    let row_builds = create_memo(move |prev: Option<&Vec<(RowKey, Row)>>| {
        keyed_rows(prev.map(Vec::as_slice).unwrap_or(&[]), shown_rows.get())
    });
    // Remembered by id, as positions shift whenever the rows do. This lives out here
    // because the view below is rebuilt on every change to the rows.
    let slide_id = create_rw_signal(None::<String>);
    let slide_index = create_memo(move |_| {
        let id = slide_id.get();
        slides.with(|s| s.iter().position(|i| Some(&i.id) == id.as_ref())).unwrap_or(0)
    });
    let current_slide = create_memo(move |_| slides.with(|s| s.get(slide_index.get()).cloned()));
    let rail_open = create_rw_signal(false);
    let rail_cursor = create_rw_signal(0usize);
    // What holds the slide's timer: input a moment ago, or the pointer on one of the
    // hero's buttons, where a slide changing would change what a click does.
    let input_recent = create_rw_signal(false);
    let input_token = store_value(0u32);
    // Turns the timer made since the last input; enough of them and it rests.
    let idle_turns = create_rw_signal(0usize);
    let note_input = move || {
        let token = input_token.get_value().wrapping_add(1);
        input_token.set_value(token);
        input_recent.set(true);
        if idle_turns.get_untracked() != 0 {
            idle_turns.set(0);
        }
        set_timeout(
            move || {
                if input_token.get_value() == token {
                    input_recent.set(false);
                }
            },
            std::time::Duration::from_millis(HOLD_AFTER_INPUT_MS),
        );
    };
    let pointer_on_control = create_rw_signal(false);
    // Whether the pointer is resting at one of the hero's sides.
    let edge_dir = create_rw_signal(0i32);
    let edge_turns = create_rw_signal(0u32);
    let edge_y = create_rw_signal(0.0f64);
    let scrolled = create_rw_signal(false);
    // The series whose seasons are open, by Jellyfin id.
    let series = create_rw_signal(None::<String>);
    let settings_open = create_rw_signal(false);
    let ha_open = create_rw_signal(false);
    // The card the ≡ key opened a menu on.
    let context_item = create_rw_signal(None::<crate::model::Item>);
    // Search, when open, with what was typed to open it.
    let search_open = create_rw_signal(None::<String>);
    // The remote's microphone, as the search screen shows it.
    let voice = create_rw_signal(VoiceStatus::Idle);
    // Search was opened by voice over a film or a page: it sits on top and
    // takes the remote until it closes, and the film waits under it.
    let search_over = create_rw_signal(false);
    // Closed, however: whatever voice was still doing is dropped, and what
    // was under it comes back.
    create_effect(move |_| {
        if search_open.with(|s| s.is_none()) {
            search::voice_cancel();
            search_over.set(false);
        }
    });
    // Focus is on the homescreen's search button, above the hero.
    let search_button = create_rw_signal(false);
    // Search over the homescreen, with `initial` already typed. The rail
    // would sit above it, so it goes.
    let open_search = move |initial: String| {
        batch(|| {
            search_button.set(false);
            rail_open.set(false);
            search_open.set(Some(initial));
        });
    };
    // Which media list the library screen shows. `None` is the game catalogue.
    let library_kind = create_rw_signal(None::<String>);
    let focus = create_rw_signal(Focus { row: 0, col: 0, on_hero: true });
    // Focus moved on the homescreen (a hover, say): it is off the button.
    create_effect(move |prev: Option<Focus>| {
        let now = focus.get();
        if prev.is_some_and(|p| p != now) {
            search_button.set(false);
        }
        now
    });
    let playing = create_rw_signal(None::<String>);
    // A title chosen in search over a film: the film is on its way out and
    // must not play again as search goes.
    let film_leaving = create_rw_signal(false);
    create_effect(move |_| {
        if playing.with(|p| p.is_none()) {
            film_leaving.set(false);
        }
    });
    let overlay = create_rw_signal(None::<crate::model::Item>);
    // A film's or episode's page, and the card rect its poster came from.
    let details = create_rw_signal(None::<Opening>);
    let launcher = Launcher::new(playing, details);
    // The season an episode's page asked the seasons screen to open on.
    let series_season = create_rw_signal(None::<i32>);
    hide_card_under_poster(details);
    // Rows that arrived mid-launch, applied once it's over.
    let pending_rows = store_value(None::<Vec<Row>>);
    create_effect(move |_| {
        let held = rows_held(&launcher.phase.get(), details.with(|d| d.is_some()));
        let mut released = None;
        pending_rows.update_value(|p| released = release_rows(p, held));
        if let Some(r) = released {
            rows.set(r);
        }
    });
    let launch = create_rw_signal(None::<LaunchSession>);
    let ui = LaunchUi { quiet: create_rw_signal(false), play_pressed: create_rw_signal(false) };
    // The GPU share a claim kept from the last game has, as a game's page opened.
    let warm_profile = create_rw_signal(None::<String>);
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
    // Every other remote key while a film is up, numbered like play_pause.
    let player_keys = create_rw_signal((0u32, Direction::Back));
    // The item id of the launch the user currently has open, shared by every
    // launch entry point, the WS handler, and cancel. Only messages for this
    // item are ever applied (see `classify_launch_msg`) — this is what stops
    // a stale/redelivered message from a previous launch, or one racing a
    // cancel, from acting on the wrong session.
    let active_launch: ActiveLaunch = Rc::new(RefCell::new(None));
    provide_context(installs);
    // Download progress for incoming titles, keyed by identity. `None` until
    // the first snapshot arrives over the WS; until then cards read the
    // progress the rows were fetched with. Its own signal, so a ticking
    // percent never rebuilds a row and resets its scroll.
    let downloads = create_rw_signal(None::<std::collections::HashMap<String, crate::model::Download>>);
    provide_context(downloads);
    // A game's page whose install finished while it was up: the game as it is
    // now, so Play appears there, and the PC starts getting ready then.
    let fresh_game = create_rw_signal(None::<Item>);
    {
        let base = base.clone();
        let caps = caps.clone();
        let active_launch = active_launch.clone();
        let refreshing = store_value(None::<String>);
        create_effect(move |_| {
            let Some(item) = details.with(|d| d.as_ref().map(|o| o.item.clone())) else {
                refreshing.set_value(None);
                return;
            };
            if item.item_type != ItemType::Game || is_launchable_game(&item) {
                return;
            }
            let done = installs.with(|m| m.get(&item.id).map(|j| j.state == "done")) == Some(true);
            if !done || refreshing.get_value().as_deref() == Some(item.id.as_str()) {
                return;
            }
            refreshing.set_value(Some(item.id.clone()));
            let (base, caps, active_launch) = (base.clone(), caps.clone(), active_launch.clone());
            spawn_local(async move {
                let Some(now) = installed_copy(&base, &caps, &item).await else { return };
                let still_open = details.with_untracked(|d| d.as_ref().map(|o| o.item.id == now.id)) == Some(true);
                if still_open {
                    fresh_game.set(Some(now.clone()));
                    claim_for_page(&base, &now, launch, ui, warm_profile, active_launch);
                }
            });
        });
    }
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
    // The gamepads the TV sees, for the launch screen's check-in. Each launch
    // screen checks the players in afresh: a game's page claims quietly, and
    // presses that steered around it before Play don't count.
    let pads = create_rw_signal(pads::Pads::default());
    pads::register_pads(move |event| pads.update(|p| p.apply(event)));
    {
        let launching = create_memo(move |_| {
            let shown = !ui.quiet.get() || launcher.spotlight.get().is_some();
            launch.with(|s| s.as_ref().filter(|_| shown).map(|s| s.item_id.clone()))
        });
        create_effect(move |_| {
            let on = launching.get().is_some();
            if on {
                pads.update(pads::Pads::new_launch);
            }
            // Only while the launch screen shows does the shell send what's
            // done on the pads: steering home or a film runs no script per move.
            spawn_local(bridge::watch_pads(on));
        });
    }
    // window.__HOMEPLAYER_OPEN_STORE__(source): the in-game menu quit its game
    // to that store's library. The shell calls it once the game's stream has
    // ended and the homescreen is in front; it opens as the library's own
    // open-store would, so Moonlight comes back into the library.
    {
        let base = base.clone();
        let active_launch = active_launch.clone();
        let open = wasm_bindgen::closure::Closure::<dyn Fn(wasm_bindgen::JsValue)>::new(move |source: wasm_bindgen::JsValue| {
            let Some(source) = source.as_string() else { return };
            let title = stores
                .with_untracked(|all| all.iter().find(|(s, _)| *s == source).map(|(_, t)| t.clone()))
                .unwrap_or_default();
            start_store_launch(&base, &source, &title, launch, ui, active_launch.clone());
        });
        let _ = js_sys::Reflect::set(&gloo_utils::window(), &"__HOMEPLAYER_OPEN_STORE__".into(), open.as_ref());
        open.forget();
    }
    // An Android app is revealed once it has drawn, or says it couldn't open.
    app_events::register_app_events(move |event, launch| launcher.app_event(event, launch.as_deref()));
    // An app that closes itself hands the kiosk the screen back without a word;
    // its colour, left under it, must not be what's waiting. Likewise a game
    // left from the in-game menu, which brings the kiosk forward as it is:
    // off the black at once, not only once the stream is heard to end.
    {
        let on_focus = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || {
            launcher.came_home();
        });
        let _ = gloo_utils::window().add_event_listener_with_callback("focus", on_focus.as_ref().unchecked_ref());
        on_focus.forget();
    }
    // A stream the launcher stopped itself says nothing of its own: the TV
    // must not stay marked as in use (and nightly updates held off) by it.
    {
        let base = base.clone();
        launcher.on_stream_stopped(move || report_stream(&base, false));
    }
    // Hold the loading screen until the stream is up, and say so if it never was.
    let base_for_stream_end = base.clone();
    let active_for_stream_end = active_launch.clone();
    stream_events::register_stream_events(move |event| {
        let waiting = launch.get_untracked();
        match event {
            StreamEvent::Started => {
                report_stream(&base_for_stream_end, true);
                // A game waiting in the spotlight goes in, if this is its stream.
                // First, so the spotlight's words can fade from what they said.
                // Or it waits on for the game itself to show, saying so.
                let held = launcher.stream_started();
                if let Some(session) = waiting.filter(|s| s.phase == "connecting") {
                    launch.set(held.then(|| launch_message(&session.item_id, STARTING_GAME, None)));
                }
            }
            StreamEvent::Ended { clean, started } => {
                report_stream(&base_for_stream_end, false);
                // Its stream was up: whatever becomes of the launch, it didn't fail.
                if waiting.as_ref().is_some_and(|s| s.phase == STARTING_GAME) {
                    launch.set(None);
                }
                if let Some(session) = waiting.filter(|s| s.phase == "connecting") {
                    if started && clean {
                        launch.set(None);
                    } else {
                        launch.set(Some(launch_message(
                            &session.item_id,
                            "failed",
                            Some(t::games_error_stream_stopped()),
                        )));
                    }
                }
                launcher.stream_ended(started);
                // The backend keeps the game's claim counting down now, as after
                // Back: follow it as a kept launch, so the pill says the PC is
                // still ready and Play on the game claims it again.
                let last = launch_flow::launch_target().map(|t| t.item_id);
                let kept = launch_flow::kept_after_stream(
                    started,
                    launch.get_untracked().as_ref(),
                    active_for_stream_end.borrow().as_deref(),
                    last.as_deref(),
                );
                if let Some(item_id) = kept {
                    batch(|| {
                        ui.quiet.set(true);
                        ui.play_pressed.set(false);
                        launch.set(Some(launch_flow::kept_session(&item_id)));
                    });
                    *active_for_stream_end.borrow_mut() = Some(item_id);
                }
            }
        }
    });
    // A stream held for its game is no longer waited on once it goes in, or
    // the launch is let go.
    create_effect(move |_| {
        if !matches!(launcher.phase.get(), Phase::Lifting | Phase::Holding)
            && launch.with_untracked(|s| s.as_ref().is_some_and(|s| s.phase == STARTING_GAME))
        {
            launch.set(None);
        }
    });
    // A game in the spotlight that can't go in says why there, however its
    // launch failed: refused, the stream stopping, or never starting.
    create_effect(move |_| {
        let failed = launch.with(|s| s.as_ref().filter(|s| s.phase == "failed").map(|s| s.reason.clone().unwrap_or_default()));
        if let Some(reason) = failed {
            if launcher.game_waiting() {
                launcher.send(Event::Failed(reason));
            }
        }
    });
    // A prompt or failure takes the remote's focus, so Select acts on its buttons.
    create_effect(move |_| {
        if (!ui.quiet.get() || launcher.spotlight.get().is_some())
            && launch.with(|s| s.as_ref().map(|s| s.phase == "app_running" || s.phase == "failed" || s.phase == "pending_confirmation")) == Some(true)
        {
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
            let held = rows_held(&launcher.phase.get_untracked(), details.with_untracked(|d| d.is_some()));
            let mut ready = None;
            pending_rows.update_value(|p| ready = offer_rows(p, held, with_browse_entry(r)));
            if let Some(r) = ready {
                rows.set(r);
            }
            load_error.set(None);
        }, move |session: LaunchSession| {
            // Only ever apply a message addressed to the launch the user
            // currently has open — see `classify_launch_msg` for why (fixes:
            // a redelivered `ready` starting the wrong game; a `failed`
            // racing a cancel resurrecting a dismissed overlay).
            let current = active_launch.borrow().clone();
            let action = classify_launch_msg(current.as_deref(), &session, ui.play_pressed.get_untracked());
            if action != LaunchMsgAction::Ignore {
                note_waking(&session, now_s());
            }
            match action {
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
                    // up, and Play has been pressed.
                    if let Some(action) = session.action.clone() {
                        launch.set(Some(session));
                        begin_stream(action, launch, ui, details, &active_launch, launcher);
                    }
                }
            }
        }, move |msg: InstallJobMsg| {
            installs.update(|m| {
                m.insert(msg.item_id.clone(), msg.job.clone());
            });
        }, move |state: game_state::GameState| {
            game_state::remember(&state);
            launcher.game_state(&state.item_id, &state.phase);
        }, move |snapshot| downloads.set(Some(snapshot)));
    }

    // Browser and WebView Back.
    //
    // The Tauri shell already delivers a `back` event (gamepad B / CEC Exit),
    // but a browser's Back button and an Android WebView's BACK key go through
    // session history instead of firing a keydown. Keeping one spare history
    // entry parked means a pop always has something to consume: we close the
    // topmost layer and re-park, so Back unwinds the UI rather than leaving
    // the page.
    // Leaving a game's page keeps a granted claim for the next game (see
    // `leave_game_page`). Every way off the page goes through here.
    let leave_page: Rc<dyn Fn()> = {
        let base = base.clone();
        let active_launch = active_launch.clone();
        Rc::new(move || {
            if let Some(o) = details.get_untracked() {
                leave_game_page(&base, &o.item, launch, ui, active_launch.clone());
            }
        })
    };
    // Back on a page: its poster goes back to its card, if that's still there.
    let close_details = {
        let leave_page = leave_page.clone();
        move || {
            if details_page::is_closing() {
                return;
            }
            leave_page();
            let on_screen = details.with_untracked(|d| d.as_ref().and_then(|o| card_on_screen(&o.item.id)));
            let (to, card) = match on_screen {
                Some((card, rect, _)) => (Some(rect), card.dyn_into::<web_sys::HtmlElement>().ok()),
                None => (None, None),
            };
            if !details_page::request_close(to, card) {
                details.set(None);
            }
        }
    };
    {
        let close_details = close_details.clone();
        let closed_a_layer = move || {
            if launcher.active() {
                launcher.send(Event::Back);
                true
            } else if playing.get_untracked().is_some() {
                launcher.player_closed();
                true
            } else if details.get_untracked().is_some() {
                close_details();
                true
            } else if overlay.get_untracked().is_some() {
                overlay.set(None);
                true
            } else if series.get_untracked().is_some() {
                series.set(None);
                true
            } else if search_open.get_untracked().is_some() {
                search::press(Direction::Back);
                true
            } else if context_item.get_untracked().is_some() {
                context_item.set(None);
                true
            } else if crate::components::settings::list_is_open() {
                crate::components::settings::close_list();
                true
            } else if settings_open.get_untracked() {
                settings_open.set(false);
                true
            } else if ha_open.get_untracked() {
                // Its brightness panel or unlock confirm closes first.
                if !home_screen::press(Direction::Back) {
                    ha_open.set(false);
                }
                true
            } else if filter_menu::is_open() {
                filter_menu::close();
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

    let turn_slide = move |by: i32| {
        slides.with_untracked(|s| {
            let next = step_slide(slide_index.get_untracked(), by, s.len());
            slide_id.set(s.get(next).map(|i| i.id.clone()));
        });
    };
    // The entry for what's on screen, however it was reached.
    let rail_current = create_memo(move |_| {
        if settings_open.get() {
            Section::Settings
        } else if ha_open.get() {
            Section::HomeAssistant
        } else if browsing.get() && requests_media.with(|m| m.is_none()) {
            library_kind.with(|k| Section::of_list(k.as_deref()))
        } else {
            section.get()
        }
    });
    let open_rail = move || {
        let at = SECTIONS.iter().position(|s| *s == rail_current.get_untracked()).unwrap_or(0);
        rail_cursor.set(at);
        rail_open.set(true);
    };
    let choose_section = move |chosen: Section| {
        if chosen == Section::Desktop {
            if bridge::can_show_desktop() {
                rail_open.set(false);
                spawn_local(async move {
                    if let Err(e) = bridge::show_desktop().await {
                        leptos::logging::error!("show desktop failed: {e}");
                    }
                });
            }
            return;
        }
        batch(|| {
            rail_open.set(false);
            overlay.set(None);
            series.set(None);
            context_item.set(None);
            search_open.set(None);
            search_button.set(false);
            settings_open.set(chosen == Section::Settings);
            ha_open.set(chosen == Section::HomeAssistant);
            requests_media.set(None);
            browse_source.set(String::new());
            match chosen.list_kind() {
                Some(kind) => {
                    // Not the last list's cards and count while this one loads.
                    if !browsing.get_untracked() || library_kind.get_untracked().as_deref() != kind {
                        browse_items.set(Vec::new());
                        browse_total.set(0);
                    }
                    library_kind.set(kind.map(str::to_string));
                    browsing.set(true);
                }
                None => browsing.set(false),
            }
            // Closing a list or Settings lands on Home.
            if matches!(chosen, Section::Home | Section::Apps) {
                section.set(chosen);
                slide_id.set(None);
            }
        });
        if chosen.list_kind().is_some() || chosen == Section::Settings {
            return;
        }
        if chosen == Section::HomeAssistant {
            return;
        }
        let has_slides = slides.with_untracked(|s| !s.is_empty());
        focus.set(section_start(has_slides));
        // An empty section has nothing to focus, so the rail stays as the way on.
        if shown_rows.with_untracked(|r| r.is_empty()) && !has_slides {
            open_rail();
        }
        scroll::jump_to_top();
    };
    // Details for anything: a series' are its seasons.
    let open_details = move |item: Item| {
        if item.item_type == ItemType::Series {
            series.set(item.series_id().map(str::to_string));
        } else if is_film(&item) || item.item_type == ItemType::Game {
            open_details_page(item, details);
        } else {
            overlay.set(Some(item));
        }
    };

    // A section can turn out to have no slides, leaving focus on nothing. Not before
    // the rows have arrived, though, or focus would never start on the hero.
    create_effect(move |_| {
        let loaded = rows.with(|r| !r.is_empty());
        if loaded && slides.with(|s| s.is_empty()) && focus.get_untracked().on_hero {
            focus.set(section_start(false));
        }
    });

    // Light the room from what's in focus. Waits a moment on a card, as crossing a
    // row would otherwise flicker every colour along it.
    {
        let base = base.clone();
        create_effect(move |_| {
            let f = focus.get();
            let target = if f.on_hero {
                current_slide.get()
            } else {
                shown_rows.with(|r| r.get(f.row).and_then(|r| r.items.get(f.col)).cloned())
            };
            let Some(item) = target else { return };
            let art = item
                .image_url
                .as_ref()
                .or(item.poster_url.as_ref())
                .map(|u| resolve_image_url(&base, u));
            let wait = if f.on_hero { 0 } else { art::RELIGHT_SETTLE_MS };
            art::light_when_settled(art, item.title, wait);
        });
    }

    // The hero's words fade and its art dims as the rows take over.
    window_event_listener(ev::scroll, move |_| {
        let Some(win) = web_sys::window() else { return };
        let y = win.scroll_y().unwrap_or(0.0);
        scrolled.set(y > 40.0);
        let width = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let rem = scroll::rem(width).max(1.0);
        if let Some(root) = gloo_utils::document().document_element() {
            if let Ok(root) = root.dyn_into::<web_sys::HtmlElement>() {
                let _ = root.style().set_property(
                    "--scrolled",
                    &format!("{:.3}", (y / (40.0 * rem)).clamp(0.0, 1.0)),
                );
            }
        }
    });

    // Same-position moves are the browser re-announcing a pointer nobody touched.
    {
        let last = store_value((i32::MIN, i32::MIN));
        window_event_listener(ev::mousemove, move |ev| {
            let at = (ev.client_x(), ev.client_y());
            if last.get_value() != at {
                last.set_value(at);
                note_input();
            }
        });
    }

    // The hero's Play on a film skips its page and goes straight into the hero's
    // own picture. False for anything else.
    let base_for_hero = store_value(base.clone());
    let play_hero_film = move |item: &Item| -> bool {
        if !is_film(item) {
            return false;
        }
        let source = match hero_art_on_screen() {
            Some((rect, picture, img)) => Source { picture, rect: Some(rect), hide: Some(img), ..Default::default() },
            None => card_source(item, &base_for_hero.get_value()),
        };
        launcher.play_film(item, PlayFrom::Resume, source);
        true
    };
    // The hero's Play on a game goes into the spotlight from the hero's picture.
    let active_launch_for_hero = store_value(active_launch.clone());
    let play_hero_game = move |item: &Item| -> bool {
        let base = base_for_hero.get_value();
        let source = match hero_art_on_screen() {
            Some((rect, picture, img)) => Source { picture, rect: Some(rect), hide: Some(img), ..Default::default() },
            None => card_source(item, &base),
        };
        play_game_spotlight(&base, item, source, launch, ui, details, active_launch_for_hero.get_value(), launcher)
    };

    // Input handling.
    {
        let base_for_input = base.clone();
        let idle_for_input = idle.clone();
        let active_launch_for_input = active_launch.clone();
        let close_details = close_details.clone();
        // Every layer shut and the Home section at its start, from anywhere.
        let go_home = {
            let leave_page = leave_page.clone();
            move || {
                if launcher.active() {
                    launcher.send(Event::Back);
                }
                leave_page();
                if playing.get_untracked().is_some() {
                    // Search over it going must not start it again.
                    film_leaving.set(true);
                    launcher.player_closed();
                }
                details.set(None);
                search_open.set(None);
                choose_section(Section::Home);
            }
        };
        // A key that types a character: on the homescreen it opens search with
        // it, and in search it goes to the field. Anywhere else the key means
        // what it always has.
        input::set_text_entry(move |c: char| {
            // Search over a film or a page has the keys.
            if search_over.get_untracked() && search_open.get_untracked().is_some() {
                return search::type_char(c);
            }
            let nothing_over = playing.get_untracked().is_none()
                && details.get_untracked().is_none()
                && overlay.get_untracked().is_none()
                && series.get_untracked().is_none()
                && context_item.get_untracked().is_none()
                && launch.get_untracked().is_none()
                && !launcher.active()
                && launcher.phase.get_untracked() == Phase::Idle;
            if !nothing_over {
                return false;
            }
            if search_open.get_untracked().is_some() {
                return search::type_char(c);
            }
            let homescreen = !browsing.get_untracked()
                && !settings_open.get_untracked()
                && !ha_open.get_untracked()
                && !filter_menu::is_open();
            if homescreen {
                open_search(c.to_string());
            }
            homescreen
        });
        input::register_input(move |dir| {
            // A key press should always bring the focused card to you; only a
            // hover is position-sensitive (see scroll::should_scroll_for_focus).
            scroll::note_key_focus();
            scroll::enter_key_mode();
            note_input();
            pointer_on_control.set(false);
            // Interacting after a long quiet spell means attention has come
            // back to the device; an active session never triggers this.
            if idle_for_input.note_input() {
                freshness::refresh_after_idle(&base_for_input);
            }
            // Home brings the kiosk back over a game still running, as the
            // in-game menu does: off the black the game was revealed over.
            if matches!(dir, Direction::Home) {
                launcher.came_home();
            }
            // Any key here means an app shown over the kiosk is gone: its
            // colour, left under it, goes, and the key with it.
            if launcher.app_left() {
                return;
            }
            // The launch overlay owns input exclusively while visible: its
            // buttons are otherwise unreachable on a remote/gamepad-only TV,
            // and focus must not move under the opaque overlay. Checked first,
            // before any playing/overlay/focus handling below. A game waiting in
            // the spotlight shows its launch there, so the same goes for it.
            let spotlight = launcher.spotlight.get_untracked().is_some();
            if let Some(session) = launch.get_untracked().filter(|_| !ui.quiet.get_untracked() || spotlight) {
                if matches!(dir, Direction::Left | Direction::Right | Direction::Up | Direction::Down) {
                    dom_nav::step(LAUNCH_SCOPE, dir);
                    return;
                }
                if matches!(dir, Direction::Select) && dom_nav::activate(LAUNCH_SCOPE) {
                    return;
                }
                match launch_input_action(&session.phase, dir) {
                    LaunchInputAction::Confirm => confirm_launch(&base_for_input, launch),
                    // The launcher lets it go as Back on its page would, then home.
                    LaunchInputAction::Cancel if launcher.game_waiting() => {
                        if matches!(dir, Direction::Home) {
                            go_home();
                        } else {
                            launcher.send(Event::Back);
                        }
                    }
                    LaunchInputAction::Cancel => {
                        cancel_launch(&base_for_input, launch, active_launch_for_input.clone());
                        if matches!(dir, Direction::Home) {
                            go_home();
                        }
                    }
                    LaunchInputAction::Swallow => {}
                }
                return;
            }
            // A launch on screen owns the remote. Back abandons it; nothing else
            // reaches the player loading out of sight, or it would start unseen.
            if launcher.active() {
                match dir {
                    Direction::Back => launcher.send(Event::Back),
                    // Select presses a failed app's Back, its only button.
                    Direction::Select if launcher.app_failed() => launcher.send(Event::Back),
                    Direction::Home => go_home(),
                    _ => {}
                }
                return;
            }
            // The TV is changing mode around a film, under the black. Nothing
            // reaches the player, or a key would start it unseen; only leaving.
            if launcher.refresh_switching() {
                match dir {
                    Direction::Back => launcher.player_closed(),
                    Direction::Home => go_home(),
                    _ => {}
                }
                return;
            }
            // The remote's microphone: search opens (over whatever is up) and
            // listens. A second press listens again.
            if matches!(dir, Direction::Voice) {
                // Something up that search would sit under: it comes to the
                // front, over it (a film pauses). That holds for a search
                // already open, with a title's page or its film opened from
                // it on top.
                let over = playing.get_untracked().is_some()
                    || details.get_untracked().is_some()
                    || series.get_untracked().is_some()
                    || settings_open.get_untracked()
                    || ha_open.get_untracked()
                    || browsing.get_untracked();
                batch(|| {
                    overlay.set(None);
                    context_item.set(None);
                    if over {
                        search_over.set(true);
                    }
                    if search_open.get_untracked().is_none() {
                        open_search(String::new());
                    }
                });
                search::voice_press(&base_for_input, voice);
                return;
            }
            if matches!(dir, Direction::VoiceEnd) {
                search::voice_release();
                return;
            }
            // Search over a film or a page takes every key but Home; the film
            // under it waits.
            if search_over.get_untracked() && search_open.get_untracked().is_some() {
                match dir {
                    Direction::Home => go_home(),
                    Direction::PlayPause => {}
                    d => {
                        search::press(d);
                    }
                }
                return;
            }
            // A film's page owns the remote while it's up.
            if details.get_untracked().is_some() && playing.get_untracked().is_none() {
                // On its way out it takes nothing but Home.
                if details_page::is_closing() && !matches!(dir, Direction::Home) {
                    return;
                }
                match dir {
                    Direction::Back => close_details(),
                    Direction::Home => go_home(),
                    Direction::Select => {
                        dom_nav::activate(DETAILS_SCOPE);
                    }
                    Direction::Up | Direction::Down | Direction::Left | Direction::Right => {
                        dom_nav::step(DETAILS_SCOPE, dir)
                    }
                    _ => {}
                }
                return;
            }
            // Back unwinds the deepest layer first, so one key does the
            // obvious thing wherever you are — including closing the library,
            // which previously had no way out at all.
            // Transport keys belong to the player and to nothing else, so
            // they are handled before any navigation and ignored otherwise —
            // Space must not scroll the homescreen.
            // A film on screen takes the remote: Left and Right seek, Select
            // pauses, Up reaches its buttons and ≡ its subtitles. Back closes
            // its menus, then it.
            if playing.get_untracked().is_some()
                && !matches!(dir, Direction::PlayPause | Direction::Home)
            {
                player_keys.update(|(n, d)| {
                    *n = n.wrapping_add(1);
                    *d = dir;
                });
                return;
            }
            if matches!(dir, Direction::PlayPause) {
                if playing.get_untracked().is_some() {
                    play_pause.update(|n| *n = n.wrapping_add(1));
                }
                return;
            }

            if matches!(dir, Direction::Home) {
                go_home();
                return;
            }

            // The context menu owns input while it's up, and ≡ again closes it.
            if context_item.get_untracked().is_some() {
                match dir {
                    Direction::Back | Direction::Menu => context_item.set(None),
                    Direction::Select => {
                        dom_nav::activate(CONTEXT_SCOPE);
                    }
                    Direction::Up | Direction::Down | Direction::Left | Direction::Right => {
                        dom_nav::step(CONTEXT_SCOPE, dir)
                    }
                    _ => {}
                }
                return;
            }

            if matches!(dir, Direction::Back) {
                if playing.get_untracked().is_some() {
                    launcher.player_closed();
                } else if overlay.get_untracked().is_some() {
                    overlay.set(None);
                } else if rail_open.get_untracked() {
                    rail_open.set(false);
                } else if series.get_untracked().is_some() {
                    series.set(None);
                } else if search_open.get_untracked().is_some() {
                    // Clears the field, or closes search when it is empty.
                    search::press(Direction::Back);
                } else if settings_open.get_untracked() {
                    settings_open.set(false);
                } else if ha_open.get_untracked() {
                    // Its brightness panel or unlock confirm closes first.
                    if !home_screen::press(Direction::Back) {
                        ha_open.set(false);
                    }
                } else if filter_menu::is_open() {
                    filter_menu::press(Direction::Back);
                } else if browsing.get_untracked() {
                    browsing.set(false);
                } else {
                    open_rail();
                }
                return;
            }

            // Nothing behind the player should move while it's up.
            if playing.get_untracked().is_some() {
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

            // The rail, when open, sits above everything left to handle here.
            if rail_open.get_untracked() {
                match dir {
                    Direction::Up => rail_cursor.update(|c| *c = c.saturating_sub(1)),
                    Direction::Down => rail_cursor.update(|c| *c = (*c + 1).min(SECTIONS.len() - 1)),
                    Direction::Select => choose_section(SECTIONS[rail_cursor.get_untracked()]),
                    Direction::Right => rail_open.set(false),
                    _ => {}
                }
                return;
            }

            // Settings: its rows take focus; Left, with the language list shut, is the rail.
            if settings_open.get_untracked() {
                use crate::components::settings as st;
                match dir {
                    Direction::Up | Direction::Down => dom_nav::step(st::SCOPE, dir),
                    Direction::Select => {
                        dom_nav::activate(st::SCOPE);
                    }
                    Direction::Left => {
                        if st::list_is_open() {
                            st::close_list();
                        } else {
                            dom_nav::release(st::SCOPE);
                            open_rail();
                        }
                    }
                    _ => {}
                }
                return;
            }

            // The Home screen walks its own rows and layers; Left off the start
            // of a row is the rail.
            if ha_open.get_untracked() {
                if !home_screen::press(dir) && dir == Direction::Left {
                    dom_nav::release(HA_SCOPE);
                    open_rail();
                }
                return;
            }

            // The seasons screen moves real focus between its two columns.
            if series.get_untracked().is_some() {
                let in_seasons = dom_nav::has_focus(SEASONS_SCOPE);
                let scope = if in_seasons { SEASONS_SCOPE } else { EPISODES_SCOPE };
                match dir {
                    Direction::Select => {
                        dom_nav::activate(scope);
                    }
                    Direction::Up | Direction::Down => dom_nav::step(scope, dir),
                    Direction::Right if in_seasons => dom_nav::enter_at(EPISODES_SCOPE, "[data-next-up]"),
                    Direction::Left if in_seasons => open_rail(),
                    Direction::Left => dom_nav::enter_at(SEASONS_SCOPE, "[aria-current]"),
                    _ => {}
                }
                return;
            }

            // Search sits over the homescreen and walks its own results.
            if search_open.get_untracked().is_some() {
                search::press(dir);
                return;
            }

            // The library owns navigation while it is open and nothing is
            // layered above it. Without this, arrow keys moved focus on the
            // homescreen hidden behind it.
            if browsing.get_untracked() && overlay.get_untracked().is_none() {
                // An open filter menu sits over everything else on the list.
                if filter_menu::is_open() {
                    filter_menu::press(dir);
                    return;
                }
                // The filters and A–Z rail have their own focus until left again.
                if dom_nav::has_focus(browse::HEADER_SCOPE) {
                    if browse::bar_press(dir) == browse::BarPress::BackToList {
                        // The list may have been scrolled away from its
                        // focused card in the meantime; bring it back.
                        browse_focus.update(|_| {});
                    }
                    return;
                }
                if dom_nav::has_focus(browse::RAIL_SCOPE) {
                    match dir {
                        Direction::Select => {
                            dom_nav::activate(browse::RAIL_SCOPE);
                        }
                        Direction::Left => {
                            dom_nav::release(browse::RAIL_SCOPE);
                            browse_focus.update(|_| {});
                        }
                        // The rail is one column, so Right has nowhere to go
                        // and must not step along it as if it were Down.
                        Direction::Right => {}
                        d => dom_nav::step(browse::RAIL_SCOPE, d),
                    }
                    return;
                }
                let f = browse_focus.get_untracked();
                if matches!(dir, Direction::Up) && f.row == 0 {
                    browse::enter_bar();
                    return;
                }
                let items = browse_items.get_untracked();
                if matches!(dir, Direction::Left) && f.col == 0 {
                    open_rail();
                    return;
                }
                if matches!(dir, Direction::Right) && browse::enters_rail(f, items.len()) {
                    // At the letter you're looking at, not back at the top.
                    dom_nav::enter_at(browse::RAIL_SCOPE, "[aria-current]");
                    return;
                }
                match dir {
                    Direction::Select => {
                        let idx = browse::flat_index(browse_focus.get_untracked());
                        if let Some(item) = items.get(idx).cloned() {
                            open_details(item);
                        }
                    }
                    d if opens_menu(d) => {
                        let idx = browse::flat_index(browse_focus.get_untracked());
                        context_item.set(items.get(idx).cloned());
                    }
                    d => {
                        let grid = browse::grid_for(items.len());
                        browse_focus.set(move_focus(&grid, browse_focus.get_untracked(), d));
                    }
                }
                return;
            }

            // The search button, above the hero: Select opens search, Down
            // goes back to where focus was.
            if search_button.get_untracked() {
                match dir {
                    Direction::Select => open_search(String::new()),
                    Direction::Down => search_button.set(false),
                    _ => {}
                }
                return;
            }

            let f = focus.get_untracked();
            let slide = current_slide.get_untracked();
            let details_only = slide.as_ref().map(|s| s.action.action_type == ActionType::Details) == Some(true);
            match dir {
                // Up off the hero's top button, or off the first row when there
                // is no hero, is the search button.
                Direction::Up
                    if (f.on_hero && (f.col >= nav::HERO_LAST_BUTTON || details_only))
                        || (!f.on_hero && f.row == 0 && slides.with_untracked(|s| s.is_empty())) =>
                {
                    search_button.set(true);
                }
                // ≡, Info, or Select held: the card's menu, which has its details.
                d if opens_menu(d) => {
                    let current = shown_rows.get_untracked();
                    context_item.set(focused_item(&current, f, slide.as_ref()));
                }
                Direction::Select => {
                    let current = shown_rows.get_untracked();
                    // On the hero, Select acts on whichever button is focused;
                    // otherwise Details would be unreachable by remote.
                    if f.on_hero && f.col >= 1 {
                        if let Some(item) = slide {
                            open_details(item);
                        }
                        return;
                    }
                    if let Some(item) = focused_item(&current, f, slide.as_ref()) {
                        // The hero's Play button plays; only cards open details.
                        if f.on_hero && play_hero_film(&item) {
                            return;
                        }
                        if f.on_hero && play_hero_game(&item)
                        {
                            return;
                        }
                        activate_item(
                            item,
                            playing,
                            overlay,
                            browsing,
                            requests_media,
                            library_kind,
                            series,
                            details,
                            launcher,
                        );
                    }
                }
                // Left and Right turn the slide, and the first slide's left is the rail.
                Direction::Left if f.on_hero => {
                    if slide_index.get_untracked() == 0 {
                        open_rail();
                    } else {
                        turn_slide(-1);
                    }
                }
                Direction::Right if f.on_hero => turn_slide(1),
                Direction::Left if f.col == 0 => open_rail(),
                d => {
                    let grid = focus_grid(&shown_rows.get_untracked());
                    let next = move_focus(&grid, f, d);
                    // A section with no slides has no hero to go up to.
                    if !next.on_hero || !slides.with_untracked(|s| s.is_empty()) {
                        focus.set(next);
                    }
                }
            }
        });
    }

    let base_for_view = base.clone();
    let base_for_settings = base.clone();
    let base_for_launch = base.clone();
    let active_launch_for_browse = active_launch.clone();
    let base_for_browse = base.clone();
    let caps_for_browse = caps.clone();
    let base_for_series = base.clone();
    let caps_for_series = caps.clone();
    let base_for_search = base.clone();
    let caps_for_search = caps.clone();
    let active_launch_for_context = active_launch.clone();
    let base_for_context = base.clone();
    let base_for_ha = base.clone();
    let update_notice = create_rw_signal(None::<api::Notice>);
    {
        // The kiosk page stays up for days, so ask again now and then. A failed
        // ask keeps whatever is showing.
        let fetch = {
            let base = base.clone();
            move || {
                let base = base.clone();
                spawn_local(async move {
                    if let Ok(status) = api::fetch_update_status(&base).await {
                        update_notice.set(status.notice);
                    }
                });
            }
        };
        fetch();
        if let Ok(handle) = set_interval_with_handle(
            fetch,
            std::time::Duration::from_millis(UPDATE_NOTICE_REFRESH_MS),
        ) {
            on_cleanup(move || handle.clear());
        }
    }
    // Nobody can see the hero: motion behind a game, an app or another screen
    // still costs the TV a repaint of every frosted panel, each frame.
    let away = attention::away();
    let hero_covered = Signal::derive(move || {
        overlay.with(|o| o.is_some()) || settings_open.get() || ha_open.get()
            || playing.with(|p| p.is_some()) || browsing.get()
            || series.with(|s| s.is_some())
            || (launch.with(|l| l.is_some()) && !ui.quiet.get())
            || details.with(|d| d.is_some()) || launcher.phase.get() != Phase::Idle
            || search_open.with(|s| s.is_some())
    });
    let base_for_details = base.clone();
    let active_launch_for_details = active_launch.clone();
    view! {
        <main id="home-player-root" data-testid="root">
            // Nothing to show yet: say why, rather than presenting a black
            // screen that looks identical to a crash.
            {move || rows.get().is_empty().then(|| match load_error.get() {
                Some(err) => view! {
                    <div class="boot boot-error" data-testid="boot-error">
                        <h1>{move || t::home_boot_error_title()}</h1>
                        <p class="boot-detail">{err}</p>
                        <p class="boot-hint">
                            {move || i18n::with_code(t::home_boot_hint("just run"), "just run")}
                        </p>
                    </div>
                }.into_view(),
                None => view! {
                    <div class="boot" data-testid="boot-loading">{move || t::home_loading()}</div>
                }.into_view(),
            })}
            <div class="room"><div class="room-layer in"></div><div class="room-layer"></div></div>
            <UpdateNotice notice=update_notice.into() />
            {move || (!hero_covered.get()).then(|| view! {
                <button class="search-button" data-testid="search-button"
                    class:focused=move || search_button.get()
                    aria-label=move || t::search_open()
                    on:click=move |_| open_search(String::new())>"🔍"</button>
            })}
            <Wall held=Signal::derive(move || away.get() || hero_covered.get()) art=Signal::derive({
                let base = base_for_view.clone();
                move || current_slide.with(|s| s.as_ref().and_then(|i| crate::hero::wall_art(i, &base)))
            }) />
            <Rail current=rail_current open=rail_open cursor=rail_cursor
                desktop_available=bridge::can_show_desktop()
                on_select=Callback::new(choose_section)
                on_point=Callback::new(move |index: usize| rail_cursor.set(index))
                on_pointer=Callback::new(move |arrived: bool| {
                    if arrived {
                        if !rail_open.get_untracked() {
                            open_rail();
                        }
                    } else {
                        rail_open.set(false);
                    }
                }) />
            <section class="hero-stage" class:empty=move || slides.with(|s| s.is_empty())
                 on:mousemove=move |ev: web_sys::MouseEvent| {
                     let width = web_sys::window()
                         .and_then(|w| w.inner_width().ok())
                         .and_then(|v| v.as_f64())
                         .unwrap_or(0.0);
                     let rem = scroll::rem(width);
                     let on_control = ev.target()
                         .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                         .and_then(|el| el.closest("button").ok().flatten())
                         .is_some();
                     pointer_on_control.set(on_control);
                     let edge = if on_control || scrolled.get_untracked() || slides.with_untracked(|s| s.len() < 2) {
                         0
                     } else {
                         pointer_edge(ev.client_x() as f64, width, scroll::RAIL_RIGHT_REM * rem)
                     };
                     if edge != edge_dir.get_untracked() {
                         edge_turns.set(0);
                         edge_dir.set(edge);
                     }
                     edge_y.set(ev.client_y() as f64);
                 }
                 on:mouseleave=move |_| {
                     pointer_on_control.set(false);
                     edge_dir.set(0);
                 }
                 on:click=move |_| {
                     // The picture itself does nothing: Play and More info are the
                     // way in. At a side, a click turns now rather than waiting for
                     // the ring.
                     let edge = edge_dir.get_untracked();
                     if edge != 0 {
                         turn_slide(edge);
                     }
                 }>
                {
                    let base = base_for_view.clone();
                    move || current_slide.get().map(|hi| {
                        let index = slide_index.get_untracked();
                        let count = slides.with_untracked(|s| s.len());
                        // Spec R7: hero "Details" button opens the detail overlay.
                        let hi_for_details = hi.clone();
                        let hi_for_play = hi.clone();
                        view! {
                            <HeroBanner item=hi base=base.clone()
                                focused=Signal::derive(move || focus.get().on_hero && !search_button.get())
                                focused_button=Signal::derive(move || focus.get().col)
                                slide_count=count slide_index=index
                                paused=Signal::derive(move || {
                                    input_recent.get() || pointer_on_control.get()
                                        || scrolled.get() || rail_open.get()
                                        || away.get() || hero_covered.get()
                                        || slides.with(|s| carousel_settled(idle_turns.get(), s.len()))
                                })
                                on_slide_end=Callback::new(move |_| {
                                    idle_turns.update(|n| *n += 1);
                                    turn_slide(1)
                                })
                                on_slide_pick=Callback::new(move |picked: usize| {
                                    slide_id.set(slides.with_untracked(|s| s.get(picked).map(|i| i.id.clone())));
                                })
                                on_hover=Callback::new(move |btn: usize| {
                                    focus.set(Focus { row: 0, col: btn, on_hero: true })
                                })
                                on_play=Callback::new(move |_| {
                                    if play_hero_film(&hi_for_play) {
                                        return;
                                    }
                                    // Spec: GPU orchestration — Play on a game shows launch
                                    // progress instead of dispatching Moonlight blind.
                                    let started_game_launch = play_hero_game(&hi_for_play);
                                    if !started_game_launch {
                                        let action = hi_for_play.action.clone();
                                        let hi_item = hi_for_play.clone();
                                        spawn_local(async move {
                                            match dispatch(&action).await {
                                                Ok(DispatchOutcome::Play(url)) => {
                                                    launcher.set_now_playing(&hi_item);
                                                    playing.set(Some(url));
                                                }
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
                                on_details=Callback::new(move |_| open_details(hi_for_details.clone())) />
                        }
                    })
                }
                <EdgeTurn dir=-1 active=edge_dir turns=edge_turns top=edge_y
                    on_turn=Callback::new(move |by: i32| {
                        turn_slide(by);
                        edge_turns.update(|n| *n = n.wrapping_add(1));
                    }) />
                <EdgeTurn dir=1 active=edge_dir turns=edge_turns top=edge_y
                    on_turn=Callback::new(move |by: i32| {
                        turn_slide(by);
                        edge_turns.update(|n| *n = n.wrapping_add(1));
                    }) />
            </section>
            <div class="rows" data-testid="rows">
            {move || {
                let empty = shown_rows.with(|r| r.is_empty()) && slides.with_untracked(|s| s.is_empty())
                    && !rows.with_untracked(|r| r.is_empty());
                empty.then(|| view! {
                    <div class="section-empty" data-testid="section-empty">
                        <h1>{move || section.get_untracked().label()}</h1>
                        <p>{move || section.get_untracked().empty_message()}</p>
                    </div>
                })
            }}
            // Keyed, so fresh rows rebuild only the rows that changed: a film's
            // progress moving on every poll used to rebuild every card and picture.
            // Deliberately does NOT read `focus`: doing so re-rendered every card on
            // every keypress, which reset each row's scrollLeft and made the smooth
            // scroll animate from the far left of the row. Focus reaches the cards
            // as a signal.
            <For each=move || row_builds.get() key=|(key, _)| key.clone()
                 children={
                     let base = base_for_view.clone();
                     move |((idx, _, _), row)| {
                        let on_select = Callback::new(move |col: usize| {
                            // A click both moves focus and activates, so the card
                            // the pointer hit is the one that ends up highlighted.
                            focus.set(Focus { row: idx, col, on_hero: false });
                            let current = shown_rows.get_untracked();
                            if let Some(item) = current.get(idx).and_then(|r| r.items.get(col)).cloned() {
                                activate_item(
                                    item,
                                    playing,
                                    overlay,
                                    browsing,
                                    requests_media,
                                    library_kind,
                                    series,
                                    details,
                                    launcher,
                                );
                            }
                        });
                        let on_hover = Callback::new(move |col: usize| {
                            focus.set(Focus { row: idx, col, on_hero: false });
                        });
                        view! { <ContentRow row base=base.clone() row_index=idx focus
                                            on_select on_hover
                                            away=Signal::derive(move || search_button.get()) /> }
                     }
                 } />
            </div>
            {
                let base = base_for_settings;
                move || settings_open.get().then(|| view! { <SettingsScreen base=base.clone() /> })
            }
            {
                let base = base_for_ha;
                move || ha_open.get().then(|| view! { <HomeAssistantScreen base=base.clone() /> })
            }
            {
                let base = base_for_context;
                let active_launch = active_launch_for_context;
                move || context_item.get().map(|item| {
                    let base = base.clone();
                    let active_launch = active_launch.clone();
                    let for_primary = item.clone();
                    let for_info = item.clone();
                    let for_watched = item.clone();
                    let for_resume = item.clone();
                    let in_continue = rows.with_untracked(|rows| {
                        rows.iter()
                            .any(|r| r.id == "continue-watching" && r.items.iter().any(|i| i.id == item.id))
                    });
                    let base_for_watched = base.clone();
                    let base_for_resume = base.clone();
                    let base_for_cancel = base.clone();
                    let active_launch_for_cancel = active_launch.clone();
                    let base_for_prepare = base.clone();
                    let active_launch_for_prepare = active_launch.clone();
                    let for_prepare = item.clone();
                    let pill_up = launch
                        .get_untracked()
                        .filter(|_| ui.quiet.get_untracked() && details.with_untracked(|d| d.is_none()))
                        .is_some_and(|s| pill_shown(Some(&s), now_s(), launch_flow::waking_since()));
                    view! {
                        <ContextMenu
                            item
                            on_primary=Callback::new(move |_| {
                                context_item.set(None);
                                let it = for_primary.clone();
                                // What the hero's Play does: straight in, details skipped.
                                let source = card_source(&it, &base);
                                if play_game_spotlight(&base, &it, source, launch, ui, details, active_launch.clone(), launcher) {
                                    return;
                                }
                                if it.item_type == ItemType::Game {
                                    let action = it.action.clone();
                                    spawn_local(async move {
                                        if let Err(e) = dispatch(&action).await {
                                            leptos::logging::error!("dispatch error: {e}");
                                        }
                                    });
                                    return;
                                }
                                // Play from the menu skips the page, like the hero's.
                                if is_film(&it) {
                                    launcher.play_film(&it, PlayFrom::Resume, card_source(&it, &base));
                                    return;
                                }
                                activate_item(it, playing, overlay, browsing, requests_media, library_kind, series, details, launcher);
                            })
                            on_info=Callback::new(move |_| {
                                context_item.set(None);
                                open_details(for_info.clone());
                            })
                            on_close=Callback::new(move |_| context_item.set(None))
                            on_watched=watched_target(&for_watched).map(|_| Callback::new(move |played: bool| {
                                context_item.set(None);
                                let (base, id) = (base_for_watched.clone(), for_watched.id.clone());
                                spawn_local(async move {
                                    if let Err(e) = api::set_played(&base, &id, played).await {
                                        leptos::logging::error!("set_played failed: {e}");
                                    }
                                });
                            }))
                            on_remove_resume=has_resume_point(&for_resume, in_continue).then(|| Callback::new(move |_| {
                                context_item.set(None);
                                let (base, id) = (base_for_resume.clone(), for_resume.id.clone());
                                spawn_local(async move {
                                    if let Err(e) = api::reset_resume(&base, &id).await {
                                        leptos::logging::error!("reset_resume failed: {e}");
                                    }
                                });
                            }))
                            on_prepare=offers_prepare(&for_prepare, pill_up).then(|| Callback::new(move |_| {
                                context_item.set(None);
                                prepare_pc(&base_for_prepare, &for_prepare, launch, ui, active_launch_for_prepare.clone());
                            }))
                            on_cancel_waking=pill_up.then(|| Callback::new(move |_| {
                                context_item.set(None);
                                cancel_launch(&base_for_cancel, launch, active_launch_for_cancel.clone());
                            }))
                        />
                    }
                })
            }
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
                        library_kind=library_kind.get()
                        initial_source=initial_source
                        stores=stores.get()
                        on_open_store=Callback::new({
                            let base = base_for_store.clone();
                            let active_launch = active_launch_for_store.clone();
                            move |source: String| {
                                let title = stores.with_untracked(|all| {
                                    all.iter().find(|(s, _)| *s == source).map(|(_, t)| t.clone())
                                }).unwrap_or_default();
                                start_store_launch(&base, &source, &title, launch, ui, active_launch.clone());
                            }
                        })
                        items=browse_items total=browse_total focus=browse_focus
                        on_activate=Callback::new(open_details) />
                }
            })}
            {
                let base = base_for_search;
                let caps = caps_for_search;
                move || search_open.get().map(|initial| view! {
                    <SearchScreen base=base.clone() caps=caps.clone() initial voice
                        over=search_over
                        on_close=Callback::new(move |_| search_open.set(None))
                        on_select=Callback::new(move |item: Item| {
                            // Over a film or a page, the chosen title takes its
                            // place: search goes, and the film with it.
                            if search_over.get_untracked() {
                                if playing.get_untracked().is_some() {
                                    film_leaving.set(true);
                                    launcher.player_closed();
                                }
                                search_open.set(None);
                            }
                            activate_item(
                                item, playing, overlay, browsing, requests_media, library_kind,
                                series, details, launcher,
                            )
                        }) />
                })
            }
            {
                let base = base_for_series;
                let caps = caps_for_series;
                move || series.get().map(|series_id| view! {
                    <SeriesScreen base=base.clone() caps=caps.clone() series_id
                        // One visit's worth, like the library's source.
                        initial_season=series_season.try_update(|s| s.take()).flatten()
                        playing=Signal::derive(move || playing.get().is_some())
                        on_play=Callback::new(move |item: Item| {
                            // An episode opens its page, its still flying from its row.
                            if is_film(&item) {
                                open_details_page(item, details);
                                return;
                            }
                            let action = item.action.clone();
                            spawn_local(async move {
                                match dispatch(&action).await {
                                    Ok(DispatchOutcome::Play(url)) => {
                                        launcher.set_now_playing(&item);
                                        playing.set(Some(url));
                                    }
                                    Ok(_) => {}
                                    Err(e) => leptos::logging::error!("dispatch error: {e}"),
                                }
                            });
                        }) />
                })
            }
            {move || overlay.get().map(|item| {
                // Prefer the row's copy, which a refresh may have changed.
                let item = rows.with(|rows| {
                    rows.iter().flat_map(|r| r.items.iter()).find(|i| i.id == item.id).cloned()
                }).unwrap_or(item);
                // A game opens its page, never this, so Play here is never a game's.
                view! {
                    <DetailOverlay
                        item
                        base=base.clone()
                        on_close=Callback::new(move |_| overlay.set(None))
                        on_series=Callback::new(move |id: String| {
                            overlay.set(None);
                            series.set(Some(id));
                        })
                        on_play=Callback::new(move |_| {
                            if let Some(it) = overlay.get_untracked() {
                                let action = it.action.clone();
                                spawn_local(async move {
                                    match dispatch(&action).await {
                                        Ok(DispatchOutcome::Play(url)) => {
                                            launcher.set_now_playing(&it);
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
            {
                let base = base_for_details;
                let active_launch = active_launch_for_details;
                let leave_page = leave_page.clone();
                let close_page: Rc<dyn Fn()> = Rc::new(close_details.clone());
                move || details.get().map(|Opening { item, from, picture }| {
                    let for_play = item.clone();
                    let picture = picture.or_else(|| details_page::default_picture(&item, &base));
                    let shown = picture.clone();
                    let on_close = Callback::new(move |_| details.set(None));
                    let on_series = Callback::new(move |(id, season): (String, Option<i32>)| {
                        batch(|| {
                            details.set(None);
                            series_season.set(season);
                            series.set(Some(id));
                        });
                    });
                    if item.item_type == ItemType::Game {
                        // Opening the page is wanting to play: the PC starts getting ready now.
                        claim_for_page(&base, &item, launch, ui, warm_profile, active_launch.clone());
                        let extras = game_extras(GamePage {
                            base: base.clone(),
                            item: item.clone(),
                            launch,
                            ui,
                            warm_profile,
                            details,
                            installs,
                            active_launch: active_launch.clone(),
                            leave: leave_page.clone(),
                            close: close_page.clone(),
                            requests_media,
                            browsing,
                            browse_source,
                            rows,
                            fresh: fresh_game,
                        });
                        let base_for_play = base.clone();
                        let active_launch = active_launch.clone();
                        return view! {
                            <DetailsPage item base=base.clone() from picture=shown game=extras
                                on_play=Callback::new(move |_| {
                                    let item = fresh_game.get_untracked().filter(|f| f.id == for_play.id);
                                    let item = item.unwrap_or_else(|| for_play.clone());
                                    let source = page_source(picture.as_ref());
                                    play_game_spotlight(&base_for_play, &item, source, launch, ui, details, active_launch.clone(), launcher);
                                })
                                on_close on_series />
                        };
                    }
                    view! {
                        <DetailsPage item base=base.clone() from picture=shown
                            on_play=Callback::new(move |from: PlayFrom| {
                                launcher.play_film(&for_play, from, page_source(picture.as_ref()));
                            })
                            on_close on_series />
                    }
                })
            }
            // How the gaming PC is getting on, after Back on a game's page.
            <PcPill session=Signal::derive(move || {
                launch.get().filter(|_| ui.quiet.get() && details.with(|d| d.is_none()) && launcher.phase.get() == Phase::Idle)
            }) />
            {move || playing.get().map(|url| view! {
                <PlayerView url base=backend_base_url() play_pause keys=player_keys
                    covered=Signal::derive(move || search_over.get() || film_leaving.get())
                    title=Signal::derive(move || launcher.now_playing.get().map(|n| n.0))
                    subtitle=Signal::derive(move || launcher.now_playing.get().and_then(|n| n.1))
                    held=Signal::derive(move || launcher.held.get())
                    on_ready=Callback::new(move |_| launcher.send(Event::Ready))
                    on_error=Callback::new(move |why: String| launcher.player_failed(why))
                    on_frame_rate=Callback::new(move |fps: Option<f64>| launcher.note_frame_rate(fps))
                    on_ended=Callback::new(move |_| launcher.film_ended())
                    from_start=launcher.from_start.get_untracked()
                    on_close=Callback::new(move |_| launcher.player_closed()) />
            })}
            <LaunchStage launcher />
            {
                let base_for_confirm = base_for_launch.clone();
                let base_for_replace = base_for_launch.clone();
                let active_launch_for_replace = active_launch.clone();
                let base_for_cancel = base_for_launch;
                let active_launch_for_cancel = active_launch.clone();
                let on_confirm = Callback::new(move |_| confirm_launch(&base_for_confirm, launch));
                let on_replace = Callback::new({
                    let base = base_for_replace.clone();
                    let active_launch = active_launch_for_replace.clone();
                    move |_| {
                        let Some(target) = launch_target() else { return };
                        if launcher.game_waiting() {
                            // Still the page's launch, which Back can keep.
                            start_launch(&base, target, None, true, false, launch, ui, active_launch.clone());
                            ui.play_pressed.set(true);
                        } else {
                            start_launch(&base, target, None, true, true, launch, ui, active_launch.clone());
                        }
                    }
                });
                let on_resume = Callback::new({
                    let base = base_for_replace.clone();
                    let active_launch = active_launch_for_replace.clone();
                    move |_| {
                        // Only a game this backend started can be named.
                        let running = take_running_app().and_then(|id| {
                            rows.with_untracked(|rows| {
                                rows.iter().flat_map(|r| r.items.iter()).find(|i| i.id == id).cloned()
                            })
                        });
                        // Out of the spotlight first, letting this launch go.
                        if launcher.game_waiting() {
                            launcher.send(Event::Back);
                        }
                        match running {
                            Some(item) => {
                                try_start_game_launch(&base, &item, launch, ui, active_launch.clone());
                            }
                            None => launch.set(None),
                        }
                    }
                });
                let on_cancel = Callback::new(move |_| {
                    if launcher.game_waiting() {
                        launcher.send(Event::Back);
                    } else {
                        cancel_launch(&base_for_cancel, launch, active_launch_for_cancel.clone())
                    }
                });
                // A game page's launch is on its page, or the pill's, until Play
                // puts it in the spotlight.
                let session = Signal::derive(move || {
                    launch.get().filter(|_| !ui.quiet.get() || launcher.spotlight.get().is_some())
                });
                move || match launcher.spotlight.get() {
                    Some(poster) => view! {
                        <LaunchOverlay session poster pads on_confirm on_replace on_resume on_cancel />
                    },
                    None => view! {
                        <LaunchOverlay session pads on_confirm on_replace on_resume on_cancel />
                    },
                }
            }
        </main>
    }
}
