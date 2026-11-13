//! A film's, an episode's or a game's own page, full screen.
//!
//! Its poster glides here from the card that was chosen and waits in a slot on
//! the left while the page opens around it; Back sends it home again. Play hands
//! the same picture to the launch stage (see `launcher`), so it is one picture
//! all the way from the row into the film.
//!
//! A game's page starts getting the gaming PC ready as it opens (see `GameExtras`)
//! and says how that's going under its buttons, so Play can come whenever.

use crate::api;
use crate::art;
use crate::components::hero::fact_view;
use crate::components::overlay::{install_status_text, GPU_PROFILES};
use crate::components::pc_pill::clock;
use crate::config::resolve_image_url;
use crate::dom_nav;
use crate::hero::hero_facts;
use crate::i18n::t;
use crate::launch_flow::{pc_status_line, profile_mismatch, profile_mismatch_text, waking_since};
use crate::launcher;
use crate::model::{ActionType, InstallJob, Item, ItemType, LaunchSession};
use std::collections::HashMap;
use crate::motion::{self, Level, Rect};
use leptos::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// The page's root, for remote navigation.
pub const DETAILS_SCOPE: &str = ".details-page";

/// The page fades in this long, this much after the poster sets off.
const PAGE_IN_MS: u32 = 380;
const PAGE_IN_DELAY_MS: u32 = 80;
/// Home fades out under it, and back in when it closes.
const HOME_FADE_MS: u32 = 300;
/// The poster's way back to its card.
const RETURN_MS: u32 = 380;
/// The poster's corners, as a card's.
const RADIUS_REM: f64 = 1.8;
/// How long the page waits for a relight still working out its colours.
const LIGHT_PATIENCE_MS: u32 = 400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayFrom {
    Resume,
    Start,
}

/// "Resume from 43:41", for a film part watched. None when there's nothing to resume.
/// Call it inside a closure: the words follow the language.
pub fn resume_label(progress: Option<f64>, runtime_minutes: Option<u64>) -> Option<String> {
    let progress = progress.filter(|p| *p > 0.0 && *p < 1.0)?;
    let Some(runtime) = runtime_minutes else {
        return Some(t::details_resume());
    };
    let at = (runtime as f64 * 60.0 * progress).round() as u64;
    let (h, m, s) = (at / 3600, at / 60 % 60, at % 60);
    Some(t::details_resume_from(if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }))
}

/// The picture the page shows in its slot: the one the card showed, in the
/// card's shape, so it is one picture all the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub src: String,
    /// A 16:9 still or backdrop rather than a portrait poster.
    pub landscape: bool,
}

/// A button on a prompt that comes up on a game's page before Play: another
/// session holds the GPU, or another game is streaming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// "Suspend it".
    Confirm,
    /// "Quit it and play".
    Replace,
    /// "Go back to" what's running.
    Resume,
    Cancel,
}

/// What a game's page adds to a film's: its launch, which starts as the page
/// opens, and the game controls the details sheet used to have.
#[derive(Clone, Copy)]
pub struct GameExtras {
    /// The page's own launch: claiming the GPU and waking the PC.
    pub session: Signal<Option<LaunchSession>>,
    /// The GPU share kept from the game backed out of last, if any.
    pub warm_profile: Signal<Option<String>>,
    pub on_install: Callback<()>,
    pub on_cancel_install: Callback<String>,
    /// Go to the game's store page. Absent, the store is only named.
    pub on_source: Option<Callback<String>>,
    /// A GPU share was chosen: save it and claim again with it.
    pub on_profile: Callback<String>,
    pub on_prompt: Callback<Prompt>,
    /// The game as it is now, once an install finished while the page was up.
    pub fresh: Signal<Option<Item>>,
}

/// What opens a page: the item, the rect its picture flies from, and the
/// picture the card showed.
#[derive(Clone)]
pub struct Opening {
    pub item: Item,
    pub from: Option<Rect>,
    pub picture: Option<Picture>,
}

/// The picture for a page opened with no card to take it from: an episode's
/// still, a film's poster.
pub fn default_picture(item: &Item, base: &str) -> Option<Picture> {
    let episode = item.item_type == ItemType::Episode;
    let src = item.poster_url.as_ref().or(item.image_url.as_ref())?;
    Some(Picture { src: resolve_image_url(base, src), landscape: episode })
}

/// Where the picture sits on the page, for a screen `width` wide: a portrait
/// poster, or a wider slot for a landscape picture.
pub fn slot_rect(landscape: bool, width: f64) -> Rect {
    let rem = width / 192.0;
    let (w, h) = if landscape { (48.0 * rem, 27.0 * rem) } else { (30.0 * rem, 45.0 * rem) };
    Rect { left: 16.4 * rem, top: 26.0 * rem, width: w, height: h }
}

fn rem() -> f64 {
    motion::viewport().0 / 192.0
}

/// "S2 · E3 · Who Is Alive?", for an episode. Call it inside a closure: the
/// words follow the language.
fn episode_line(item: &Item) -> Option<String> {
    let m = &item.metadata;
    let mut parts = Vec::new();
    if let Some(s) = m.get("season_number").and_then(|v| v.as_i64()) {
        parts.push(t::details_season_short(s));
    }
    if let Some(e) = m.get("episode_number").and_then(|v| v.as_i64()) {
        parts.push(t::details_episode_short(e));
    }
    if let Some(t) = m.get("episode_title").and_then(|v| v.as_str()) {
        parts.push(t.to_string());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The open page, as the rest of the app may ask after it.
#[derive(Clone)]
struct Open {
    /// Closes it, its picture flying to a rect.
    closer: Rc<dyn Fn(Option<Rect>, Option<web_sys::HtmlElement>)>,
    closing: Rc<Cell<bool>>,
    /// Play was pressed: the launch has the screen now.
    launching: Rc<Cell<bool>>,
    landscape: bool,
}

thread_local! {
    static PAGE: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn open_page() -> Option<Open> {
    PAGE.with(|p| p.borrow().clone())
}

/// Ask the open page to close, its picture returning to `to` (the card's rect now)
/// or fading if there's no card to go to. `card` is shown again under the poster
/// once it has landed. False if no page is open.
pub fn request_close(to: Option<Rect>, card: Option<web_sys::HtmlElement>) -> bool {
    match open_page() {
        Some(page) => {
            (page.closer)(to, card);
            true
        }
        None => false,
    }
}

/// The page is on its way out, and takes no more presses.
pub fn is_closing() -> bool {
    open_page().map(|p| p.closing.get()).unwrap_or(false)
}

fn find(selector: &str) -> Option<web_sys::HtmlElement> {
    gloo_utils::document()
        .query_selector(selector)
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
}

/// The open page's picture as drawn now: the slot it is laid out in, and the
/// transform and clip it is drawn with, mid-flight included. A flyer laid out
/// in the same slot with the same pose covers it exactly.
pub fn picture_pose() -> Option<(Rect, Option<(String, String)>)> {
    let page = open_page()?;
    let poster = find(".details-poster")?;
    let slot = slot_rect(page.landscape, motion::viewport().0);
    let transform = motion::computed(&poster, "transform").filter(|t| t != "none");
    let clip = motion::computed(&poster, "clip-path").filter(|c| c != "none");
    let pose = match (transform, clip) {
        (None, None) => None,
        (t, c) => {
            let rest = motion::pose(slot, slot, RADIUS_REM * rem(), 1.0);
            Some((t.unwrap_or(rest.0), c.unwrap_or(rest.1)))
        }
    };
    Some((slot, pose))
}

/// Play was pressed: the stage's flyer now carries the picture, so the page's own
/// goes, and the rest of the page fades away over `ms`. So does home, which is
/// still up if Play came before the page had covered it.
pub fn fade_for_launch(ms: u32) {
    if let Some(page) = open_page() {
        page.launching.set(true);
    }
    fade_home("0", ms);
    if let Some(poster) = find(".details-poster") {
        motion::cancel_all(&poster);
        let _ = poster.style().set_property("visibility", "hidden");
    }
    if let Some(ground) = find(".details-ground") {
        let seen = motion::computed(&ground, "opacity").unwrap_or_else(|| "1".into());
        motion::cancel_all(&ground);
        spawn_local(async move {
            motion::animate(&ground, &[&[("opacity", &seen)], &[("opacity", "0")]], ms, "ease").await;
        });
    }
}

/// Bring the home layers to `to` over `ms`, from wherever they are now.
fn fade_home(to: &'static str, ms: u32) {
    for layer in launcher::home_layers() {
        let seen = motion::computed(&layer, "opacity").unwrap_or_else(|| "1".into());
        motion::cancel_all(&layer);
        spawn_local(async move {
            motion::animate(&layer, &[&[("opacity", &seen)], &[("opacity", to)]], ms, "ease").await;
        });
    }
}

/// Bring the home layers back over `ms`, from wherever they are now to what their
/// own styles say, which for the wall is not 1: it dims as the rows scroll over it.
/// The fades start now; the future is done when they are.
fn bring_home_back(ms: u32) -> (Vec<web_sys::Element>, impl std::future::Future<Output = ()>) {
    let layers = launcher::home_layers();
    let fades: Vec<_> = layers
        .iter()
        .map(|layer| {
            let seen = motion::computed(layer, "opacity").unwrap_or_else(|| "1".into());
            motion::cancel_all(layer);
            let natural = motion::computed(layer, "opacity").unwrap_or_else(|| "1".into());
            let layer = layer.clone();
            async move {
                motion::animate(&layer, &[&[("opacity", &seen)], &[("opacity", &natural)]], ms, "ease").await;
            }
        })
        .collect();
    (layers, async move {
        futures::future::join_all(fades).await;
    })
}

#[component]
pub fn DetailsPage(
    item: Item,
    base: String,
    /// The card's rect, for the picture to set off from. None opens with a fade.
    from: Option<Rect>,
    on_play: Callback<PlayFrom>,
    /// The page has closed itself (see `request_close`).
    on_close: Callback<()>,
    /// Go to an episode's series, at its season.
    #[prop(optional)]
    on_series: Option<Callback<(String, Option<i32>)>>,
    /// The picture the card showed. Without one, `default_picture`.
    #[prop(optional_no_strip)]
    picture: Option<Picture>,
    /// A game's launch and controls.
    #[prop(optional)]
    game: Option<GameExtras>,
) -> impl IntoView {
    // Before the ground starts to show: it reads the room's colours.
    art::flush_relight();
    let episode = item.item_type == ItemType::Episode;
    let game_view = game.map(|extras| game_section(&item, &base, extras));
    let picture = picture.or_else(|| default_picture(&item, &base));
    let landscape = picture.as_ref().map(|p| p.landscape).unwrap_or(episode);
    let poster = picture.map(|p| p.src);
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo_failed = create_rw_signal(false);
    // Rebuilt in the view: the genres follow a change of language.
    let facts_item = item.clone();
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    let runtime = item.metadata.get("runtime_minutes").and_then(|v| v.as_f64()).map(|m| m.round() as u64);
    let progress = item.progress;
    let resumable = resume_label(progress, runtime).is_some();
    let line_item = item.clone();
    let has_line = episode && episode_line(&item).is_some();
    let title = item.title.clone();

    // Unmounted, or on its way out: late motions and presses must leave it be.
    let alive = Rc::new(Cell::new(true));
    let closing = Rc::new(Cell::new(false));
    let launching = Rc::new(Cell::new(false));
    let live = {
        let alive = alive.clone();
        let closing = closing.clone();
        move || alive.get() && !closing.get()
    };

    let series_button = item
        .series_id()
        .filter(|_| episode)
        .map(str::to_string)
        .zip(on_series)
        .map(|(id, open)| {
            let season = item.metadata.get("season_number").and_then(|v| v.as_i64()).map(|n| n as i32);
            let live = live.clone();
            view! {
                <button class="hero-btn" data-nav="series" on:mouseenter=point_at
                    on:click=move |_| if live() { open.call((id.clone(), season)) }>{move || t::details_go_to_series()}</button>
            }
        });

    // The opening. Inline styles hold the first frame, so whatever paints before
    // the animations start is already right.
    let level = motion::level();
    let flies = from.is_some() && level == Level::Full;
    let slot = slot_rect(landscape, motion::viewport().0);
    let radius = RADIUS_REM * rem();
    let poster_style = match from.filter(|_| flies) {
        Some(at) => {
            let (transform, clip) = motion::pose(slot, at, radius, 1.0);
            format!("transform:{transform};clip-path:{clip}")
        }
        None => "opacity:0".to_string(),
    };
    let poster_ref = create_node_ref::<html::Div>();
    let ground_ref = create_node_ref::<html::Div>();

    let focus_key = item.id.clone();
    dom_nav::after_render(move || dom_nav::enter(DETAILS_SCOPE, &focus_key));

    {
        let poster_src = poster.clone();
        let backdrop_src = backdrop.clone();
        let live = live.clone();
        let launching = launching.clone();
        dom_nav::after_render(move || {
            let (Some(poster), Some(ground)) = (poster_ref.get_untracked(), ground_ref.get_untracked()) else {
                return;
            };
            let poster: web_sys::HtmlElement = (*poster).clone().into();
            let ground: web_sys::HtmlElement = (*ground).clone().into();
            // The ground fades in once its backdrop is decoded too, a little after
            // the picture sets off. Home goes only once the ground fully covers it.
            {
                let live = live.clone();
                let launching = launching.clone();
                spawn_local(async move {
                    let asked = js_sys::Date::now();
                    if let Some(src) = &backdrop_src {
                        motion::decoded(src).await;
                    }
                    // The colours the ground reads stay put from here on.
                    art::lit(LIGHT_PATIENCE_MS).await;
                    if !live() || launching.get() {
                        return;
                    }
                    let delay = (PAGE_IN_DELAY_MS as f64 - (js_sys::Date::now() - asked)).max(0.0) as u32;
                    // The finished animation stays, holding the ground up: closing and
                    // Play read it and take it from there.
                    if motion::animate_after(&ground, &[&[("opacity", "0")], &[("opacity", "1")]], PAGE_IN_MS, delay, "ease").await
                        && live()
                    {
                        fade_home("0", HOME_FADE_MS);
                    }
                });
            }
            spawn_local(async move {
                if let Some(src) = &poster_src {
                    motion::decoded(src).await;
                }
                if !live() {
                    return;
                }
                let done = match from.filter(|_| flies) {
                    Some(at) => {
                        let (t0, c0) = motion::pose(slot, at, radius, 1.0);
                        let (t1, c1) = motion::pose(slot, slot, radius, 1.0);
                        motion::animate(
                            &poster,
                            &[&[("transform", &t0), ("clip-path", &c0)], &[("transform", &t1), ("clip-path", &c1)]],
                            motion::LIFT_MS,
                            motion::EASE_OUT,
                        )
                        .await
                    }
                    None => {
                        motion::animate_after(&poster, &[&[("opacity", "0")], &[("opacity", "1")]], PAGE_IN_MS, PAGE_IN_DELAY_MS, "ease").await
                    }
                };
                if done && live() {
                    for prop in ["transform", "clip-path", "opacity"] {
                        let _ = poster.style().remove_property(prop);
                    }
                    motion::cancel_all(&poster);
                }
            });
        });
    }

    // Closing: the picture flies back to its card, or fades with the page.
    let closer: Rc<dyn Fn(Option<Rect>, Option<web_sys::HtmlElement>)> = {
        let closing = closing.clone();
        let alive = alive.clone();
        Rc::new(move |to: Option<Rect>, card: Option<web_sys::HtmlElement>| {
            if closing.replace(true) || !alive.get() {
                return;
            }
            let (Some(poster), Some(ground)) = (poster_ref.get_untracked(), ground_ref.get_untracked()) else {
                on_close.call(());
                return;
            };
            let poster: web_sys::HtmlElement = (*poster).clone().into();
            let ground: web_sys::HtmlElement = (*ground).clone().into();
            let (home, home_back) = bring_home_back(HOME_FADE_MS);
            // From wherever the opening had got to, if it hadn't finished.
            let seen = motion::computed(&ground, "opacity").unwrap_or_else(|| "1".into());
            motion::cancel_all(&ground);
            {
                let ground = ground.clone();
                spawn_local(async move {
                    motion::animate(&ground, &[&[("opacity", &seen)], &[("opacity", "0")]], HOME_FADE_MS, "ease").await;
                });
            }
            let back_to = to.filter(|_| motion::level() == Level::Full);
            let t0 = motion::computed(&poster, "transform").unwrap_or_else(|| "none".into());
            // A clip only interpolates from another inset, so at rest it's the slot's own.
            let c0 = motion::computed(&poster, "clip-path")
                .filter(|c| c != "none")
                .unwrap_or_else(|| motion::pose(slot, slot, radius, 1.0).1);
            let o0 = motion::computed(&poster, "opacity").unwrap_or_else(|| "1".into());
            motion::cancel_all(&poster);
            let alive = alive.clone();
            spawn_local(async move {
                let landed = async {
                    match back_to {
                        Some(card) => {
                            let (t1, c1) = motion::pose(slot, card, radius, 1.0);
                            motion::animate(
                                &poster,
                                &[&[("transform", &t0), ("clip-path", &c0)], &[("transform", &t1), ("clip-path", &c1)]],
                                RETURN_MS,
                                motion::EASE_OUT,
                            )
                            .await;
                        }
                        None => {
                            motion::animate(&poster, &[&[("opacity", &o0)], &[("opacity", "0")]], HOME_FADE_MS, "ease").await;
                        }
                    }
                    // The poster still covers the card: bring the card back and let it
                    // reach the screen before the poster is taken off it.
                    if let Some(card) = card {
                        let _ = card.style().remove_property("opacity");
                        motion::painted().await;
                    }
                };
                futures::future::join(home_back, landed).await;
                if alive.get() {
                    on_close.call(());
                }
                // Home has been showing its own opacity since its fade ended, so
                // nothing on screen changes as the held fades let go.
                motion::painted().await;
                for layer in &home {
                    motion::release_finished(layer);
                }
            });
        })
    };
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Open { closer: closer.clone(), closing: closing.clone(), launching, landscape })
    });
    on_cleanup(move || {
        alive.set(false);
        // Only this page's entry: a new page may already have replaced it.
        PAGE.with(|p| {
            let mut p = p.borrow_mut();
            if p.as_ref().map(|mine| Rc::ptr_eq(&mine.closer, &closer)) == Some(true) {
                *p = None;
            }
        });
        // A page closed by Back brings home back and lets go itself. Anything else
        // that took the page away leaves that to us.
        if !closing.get() {
            for layer in launcher::home_layers() {
                motion::cancel_all(&layer);
            }
        }
    });

    let play = move |from: PlayFrom| {
        let live = live.clone();
        move |_| {
            if live() {
                on_play.call(from)
            }
        }
    };
    let buttons = match (game_view.as_ref(), resumable) {
        // Nothing to play until it's installed, or where it's only shown.
        (Some(g), _) => {
            let playable = g.playable;
            (move || {
                playable.get().then(|| {
                    view! {
                        <button class="hero-btn primary" data-nav="play" data-primary="true" on:mouseenter=point_at
                            on:click=play(PlayFrom::Start)>{move || t::details_play()}</button>
                    }
                })
            })
            .into_view()
        }
        (None, resumable) => match resumable {
        true => view! {
            <button class="hero-btn primary" data-nav="resume" data-primary="true" on:mouseenter=point_at
                on:click=play(PlayFrom::Resume)>{move || resume_label(progress, runtime).unwrap_or_else(t::details_resume)}</button>
            <button class="hero-btn" data-nav="start" on:mouseenter=point_at
                on:click=play(PlayFrom::Start)>{move || t::details_play_from_start()}</button>
        }
        .into_view(),
        false => view! {
            <button class="hero-btn primary" data-nav="play" data-primary="true" on:mouseenter=point_at
                on:click=play(PlayFrom::Start)>{move || t::details_play()}</button>
        }
        .into_view(),
        },
    };
    let (game_badge, game_buttons, game_below) = match game_view {
        Some(g) => (Some(g.badge), Some(g.buttons), Some(g.below)),
        None => (None, None, None),
    };

    view! {
        <div class="details-page" class:landscape=landscape data-testid="details-page">
            <div class="details-ground" node_ref=ground_ref style="opacity:0">
                {backdrop.map(|b| view! { <img class="details-backdrop" src=b alt="" /> })}
                <div class="details-col">
                    {move || match logo.clone().filter(|_| !logo_failed.get()) {
                        Some(l) => view! {
                            <img class="details-logo" src=l alt=title.clone() on:error=move |_| logo_failed.set(true) />
                        }.into_view(),
                        None => view! { <h1 class="details-title">{title.clone()}</h1> }.into_view(),
                    }}
                    {game_badge}
                    {has_line.then(|| view! { <p class="details-episode">{move || episode_line(&line_item)}</p> })}
                    <div class="hero-facts">{move || hero_facts(&facts_item).into_iter().map(fact_view).collect_view()}</div>
                    {description.map(|d| view! { <p class="details-description">{d}</p> })}
                    <div class="details-buttons">
                        {buttons}
                        {game_buttons}
                        {series_button}
                    </div>
                    {game_below}
                </div>
            </div>
            <div class="details-poster" node_ref=poster_ref style=poster_style>
                {poster.map(|p| view! { <img src=p alt="" /> })}
            </div>
        </div>
    }
}

/// "In use by A and B", the apps standing in the way.
pub fn in_use_by(apps: &[String]) -> String {
    let (last, others) = match apps.split_last() {
        Some((last, others)) => (last.clone(), others.join(", ")),
        None => (String::new(), String::new()),
    };
    t::details_in_use_by(apps.len() as i64, last, others)
}

fn point_at(ev: web_sys::MouseEvent) {
    if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = el.focus();
    }
}

/// A game's part of its page: the store badge, Install and its progress, the
/// status of the gaming PC, prompts that come up before Play, and the GPU choice.
struct GameView {
    /// Play is offered: the game is installed and can be streamed.
    playable: Signal<bool>,
    badge: View,
    buttons: View,
    below: View,
}

/// The phases that ask something before Play.
fn is_prompt(phase: &str) -> bool {
    matches!(phase, "pending_confirmation" | "app_running")
}

fn game_section(item: &Item, base: &str, extras: GameExtras) -> GameView {
    let GameExtras { session, warm_profile, on_install, on_cancel_install, on_source, on_profile, on_prompt, fresh } =
        extras;
    let id = item.id.clone();
    // Only this game's launch speaks here.
    let mine = {
        let id = id.clone();
        Signal::derive(move || session.get().filter(|s| s.item_id == id))
    };

    // A finished job lives only in the app's WS-fed map, so it's grafted on here:
    // otherwise a failed install just silently brings back the Install button.
    // Once an install is done, the app hands over the game as it is now.
    let installs = use_context::<RwSignal<HashMap<String, InstallJob>>>();
    let shown = {
        let item = item.clone();
        Signal::derive(move || {
            let item = fresh.get().filter(|f| f.id == item.id).unwrap_or_else(|| item.clone());
            let job = installs.and_then(|m| m.with(|m| m.get(&item.id).cloned()));
            match job {
                Some(job) if job.state != "done" => item.with_install_job(&job),
                _ => item,
            }
        })
    };
    let playable = Signal::derive(move || shown.with(|i| i.action.action_type != ActionType::Details));

    let source = item.source().map(str::to_string);
    let badge = source
        .map(|source| {
            let label = source.to_uppercase();
            match on_source {
                Some(open) => view! {
                    <button class="overlay-badge overlay-source" data-nav="source" title={let store = label.clone(); move || t::details_go_to_store(store.clone())}
                        on:click=move |_| open.call(source.clone())>{label.clone()}</button>
                }
                .into_view(),
                None => view! { <span class="overlay-badge">{label}</span> }.into_view(),
            }
        })
        .into_view();

    let buttons = view! {
        {move || shown.with(|i| i.is_installable()).then(|| view! {
            <button class="hero-btn primary" data-nav="install" data-primary="true" on:mouseenter=point_at
                on:click=move |_| on_install.call(())>{move || t::details_install()}</button>
        })}
        {move || shown.with(|i| i.install_job()).filter(|job| job.is_running() && job.cancellable).map(|job| {
            let job_id = job.job_id.clone();
            view! {
                <button class="hero-btn" data-nav="cancel-install" on:mouseenter=point_at
                    on:click=move |_| on_cancel_install.call(job_id.clone())>{move || t::details_cancel_install()}</button>
            }
        })}
    }
    .into_view();

    // The stored choice, fetched fresh each time the page opens; the game's own
    // recommendation otherwise.
    let recommended = item.metadata.get("gpu_profile").and_then(|v| v.as_str()).map(str::to_string);
    let asks_for = recommended.clone();
    let selected = create_rw_signal(None::<String>);
    {
        let base = base.to_string();
        let id = id.clone();
        spawn_local(async move {
            match api::get_gpu_profile(&base, &id).await {
                Ok(profile) => selected.set(profile),
                Err(e) => leptos::logging::error!("get_gpu_profile failed: {e}"),
            }
        });
    }
    let picker = view! {
        <div class="gpu-profile-picker">
            {GPU_PROFILES.iter().map(|p| {
                let profile = p.to_string();
                let for_class = profile.clone();
                let for_click = profile.clone();
                view! {
                    <button class="gpu-profile-btn" data-nav=format!("profile-{profile}")
                        class:recommended=recommended.as_deref() == Some(*p)
                        class:selected=move || selected.get().as_deref() == Some(for_class.as_str())
                        on:mouseenter=point_at
                        on:click=move |_| {
                            // The share already chosen is already claimed.
                            if selected.get_untracked().as_deref() == Some(for_click.as_str()) {
                                return;
                            }
                            selected.set(Some(for_click.clone()));
                            on_profile.call(for_click.clone());
                        }>
                        {profile}
                    </button>
                }
            }).collect_view()}
        </div>
    };

    let now = clock();
    let status = move || {
        // The clock only matters while there's a launch to tell about.
        let s = mine.get()?;
        pc_status_line(Some(&s), now.get(), waking_since())
            .map(|line| view! { <p class="details-status" aria-live="polite">{line}</p> })
    };
    // Backing out of one game kept the GPU at its size; this one wants another,
    // which means a resize and a restart. Said while it's getting ready.
    let mismatch = move || {
        let s = mine.get()?;
        let getting_ready = matches!(s.phase.as_str(), "allocating" | "reconfiguring_gpu" | "waking_vm" | "starting_stream");
        let profile = s.profile.or_else(|| selected.get()).or_else(|| asks_for.clone())?;
        (getting_ready && profile_mismatch(&profile, warm_profile.get().as_deref()))
            .then(|| view! { <p class="details-status details-restart">{profile_mismatch_text()}</p> })
    };
    let install_status = move || {
        shown.with(|i| i.install_job()).map(|job| {
            view! { <p class="overlay-install details-install">{move || install_status_text(&job)}</p> }
        })
    };

    // A prompt takes the remote's focus as it comes up, so Select answers it.
    let prompt_phase = create_memo(move |_| mine.with(|s| s.as_ref().map(|s| s.phase.clone()).filter(|p| is_prompt(p))));
    create_effect(move |_| {
        if prompt_phase.get().is_some() {
            dom_nav::after_render(|| dom_nav::enter_at(DETAILS_SCOPE, ".details-prompt [data-nav]"));
        }
    });
    let prompt = move || {
        let s = mine.get().filter(|s| is_prompt(&s.phase))?;
        let reason = s.reason.clone().unwrap_or_default();
        let cancel = view! {
            <button class="launch-cancel" data-nav="cancel" on:mouseenter=point_at
                on:click=move |_| on_prompt.call(Prompt::Cancel)>{move || t::common_cancel()}</button>
        };
        let blocked = s.blocked_by.clone();
        Some(match s.phase.as_str() {
            "pending_confirmation" => view! {
                <div class="details-prompt">
                    <p class="launch-step">{reason}</p>
                    {(!s.blocked_by.is_empty()).then(|| view! {
                        <p class="launch-blocked">{move || in_use_by(&blocked)}</p>
                    })}
                    <div class="launch-actions">
                        <button class="launch-confirm" data-nav="confirm" on:mouseenter=point_at
                            on:click=move |_| on_prompt.call(Prompt::Confirm)>{move || t::details_suspend_it()}</button>
                        {cancel}
                    </div>
                </div>
            }
            .into_view(),
            _ => {
                let named = reason.clone();
                let running = move || if named.is_empty() { t::details_something() } else { named.clone() };
                let quit = {
                    let reason = reason.clone();
                    move || if reason.is_empty() { t::details_quit_and_play() } else { t::details_quit_app_and_play(reason.clone()) }
                };
                view! {
                    <div class="details-prompt">
                        <p class="launch-step">{let running = running.clone(); move || t::details_still_running(running())}</p>
                        <div class="launch-actions">
                            <button class="launch-confirm" data-nav="resume" on:mouseenter=point_at
                                on:click=move |_| on_prompt.call(Prompt::Resume)>{move || t::details_go_back_to(running())}</button>
                            <button class="launch-cancel" data-nav="replace" on:mouseenter=point_at
                                on:click=move |_| on_prompt.call(Prompt::Replace)>{quit}</button>
                            {cancel}
                        </div>
                    </div>
                }
                .into_view()
            }
        })
    };

    let below = view! {
        {install_status}
        {status}
        {mismatch}
        {prompt}
        {picker}
    }
    .into_view();
    GameView { playable, badge, buttons, below }
}

