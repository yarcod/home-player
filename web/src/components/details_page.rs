//! A film's or an episode's own page, full screen.
//!
//! Its poster glides here from the card that was chosen and waits in a slot on
//! the left while the page opens around it; Back sends it home again. Play hands
//! the same picture to the launch stage (see `launcher`), so it is one picture
//! all the way from the row into the film.

use crate::components::hero::fact_view;
use crate::config::resolve_image_url;
use crate::dom_nav;
use crate::hero::hero_facts;
use crate::launcher;
use crate::model::{Item, ItemType};
use crate::motion::{self, Level, Rect};
use leptos::*;
use std::cell::RefCell;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlayFrom {
    Resume,
    Start,
}

/// "Resume from 43:41", for a film part watched. None when there's nothing to resume.
pub fn resume_label(progress: Option<f64>, runtime_minutes: Option<u64>) -> Option<String> {
    let progress = progress.filter(|p| *p > 0.0 && *p < 1.0)?;
    let Some(runtime) = runtime_minutes else {
        return Some("Resume".to_string());
    };
    let at = (runtime as f64 * 60.0 * progress).round() as u64;
    let (h, m, s) = (at / 3600, at / 60 % 60, at % 60);
    Some(if h > 0 {
        format!("Resume from {h}:{m:02}:{s:02}")
    } else {
        format!("Resume from {m}:{s:02}")
    })
}

/// Where the poster sits on the page, for a screen `width` wide. Episodes show a
/// landscape still, so theirs is wider.
pub fn slot_rect(episode: bool, width: f64) -> Rect {
    let rem = width / 192.0;
    let (w, h) = if episode { (48.0 * rem, 27.0 * rem) } else { (30.0 * rem, 45.0 * rem) };
    Rect { left: 16.4 * rem, top: 26.0 * rem, width: w, height: h }
}

fn rem() -> f64 {
    motion::viewport().0 / 192.0
}

/// "S2 · E3 · Who Is Alive?", for an episode.
fn episode_line(item: &Item) -> Option<String> {
    let m = &item.metadata;
    let mut parts = Vec::new();
    if let Some(s) = m.get("season_number").and_then(|v| v.as_i64()) {
        parts.push(format!("S{s}"));
    }
    if let Some(e) = m.get("episode_number").and_then(|v| v.as_i64()) {
        parts.push(format!("E{e}"));
    }
    if let Some(t) = m.get("episode_title").and_then(|v| v.as_str()) {
        parts.push(t.to_string());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The open page's way of closing itself, with its poster flying to a rect.
type Closer = Rc<dyn Fn(Option<Rect>)>;

thread_local! {
    static CLOSER: RefCell<Option<Closer>> = const { RefCell::new(None) };
}

/// Ask the open page to close, its poster returning to `to` (the card's rect now)
/// or fading if there's no card to go to. False if no page is open.
pub fn request_close(to: Option<Rect>) -> bool {
    let closer = CLOSER.with(|c| c.borrow().clone());
    match closer {
        Some(close) => {
            close(to);
            true
        }
        None => false,
    }
}

fn find(selector: &str) -> Option<web_sys::HtmlElement> {
    gloo_utils::document()
        .query_selector(selector)
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
}

/// Where the open page's poster is now, for the launch to take it from there.
pub fn poster_rect() -> Option<Rect> {
    find(".details-poster").map(|el| motion::rect_of(&el))
}

/// Play was pressed: the stage's flyer now carries the poster, so the page's own
/// goes, and the rest of the page fades away over `ms`.
pub fn fade_for_launch(ms: u32) {
    if let Some(poster) = find(".details-poster") {
        let _ = poster.style().set_property("visibility", "hidden");
    }
    if let Some(ground) = find(".details-ground") {
        spawn_local(async move {
            motion::animate(&ground, &[&[("opacity", "1")], &[("opacity", "0")]], ms, "ease").await;
        });
    }
}

#[component]
pub fn DetailsPage(
    item: Item,
    base: String,
    /// The card's rect, for the poster to set off from. None opens with a fade.
    from: Option<Rect>,
    on_play: Callback<PlayFrom>,
    /// The page has closed itself (see `request_close`).
    on_close: Callback<()>,
    /// Go to an episode's series, at its season.
    #[prop(optional)]
    on_series: Option<Callback<(String, Option<i32>)>>,
) -> impl IntoView {
    let episode = item.item_type == ItemType::Episode;
    let poster = item.poster_url.as_ref().or(item.image_url.as_ref()).map(|u| resolve_image_url(&base, u));
    let backdrop = item.image_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let logo_failed = create_rw_signal(false);
    let facts = hero_facts(&item);
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    let runtime = item.metadata.get("runtime_minutes").and_then(|v| v.as_f64()).map(|m| m.round() as u64);
    let resume = resume_label(item.progress, runtime);
    let line = episode.then(|| episode_line(&item)).flatten();
    let title = item.title.clone();
    let series_button = item
        .series_id()
        .filter(|_| episode)
        .map(str::to_string)
        .zip(on_series)
        .map(|(id, open)| {
            let season = item.metadata.get("season_number").and_then(|v| v.as_i64()).map(|n| n as i32);
            view! {
                <button class="hero-btn" data-nav="series" on:mouseenter=point_at
                    on:click=move |_| open.call((id.clone(), season))>"Go to series"</button>
            }
        });

    // The opening. Inline styles hold the first frame, so whatever paints before
    // the animations start is already right.
    let level = motion::level();
    let flies = from.is_some() && level == Level::Full;
    let slot = slot_rect(episode, motion::viewport().0);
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

    let poster_src = poster.clone();
    dom_nav::after_render(move || {
        let (Some(poster), Some(ground)) = (poster_ref.get_untracked(), ground_ref.get_untracked()) else {
            return;
        };
        let poster: web_sys::HtmlElement = (*poster).clone().into();
        let ground: web_sys::HtmlElement = (*ground).clone().into();
        spawn_local(async move {
            if let Some(src) = &poster_src {
                motion::decoded(src).await;
            }
            for layer in launcher::home_layers() {
                spawn_local(async move {
                    motion::animate(&layer, &[&[("opacity", "1")], &[("opacity", "0")]], HOME_FADE_MS, "ease").await;
                });
            }
            {
                let ground = ground.clone();
                spawn_local(async move {
                    if motion::animate_after(&ground, &[&[("opacity", "0")], &[("opacity", "1")]], PAGE_IN_MS, PAGE_IN_DELAY_MS, "ease").await {
                        let _ = ground.style().remove_property("opacity");
                        motion::cancel_all(&ground);
                    }
                });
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
            if done {
                for prop in ["transform", "clip-path", "opacity"] {
                    let _ = poster.style().remove_property(prop);
                }
                motion::cancel_all(&poster);
            }
        });
    });

    // Closing: the poster flies back to its card, or fades with the page.
    let closing = store_value(false);
    let closer: Closer = Rc::new(move |to: Option<Rect>| {
        if closing.get_value() {
            return;
        }
        closing.set_value(true);
        let (Some(poster), Some(ground)) = (poster_ref.get_untracked(), ground_ref.get_untracked()) else {
            on_close.call(());
            return;
        };
        let poster: web_sys::HtmlElement = (*poster).clone().into();
        let ground: web_sys::HtmlElement = (*ground).clone().into();
        spawn_local(async move {
            for layer in launcher::home_layers() {
                motion::cancel_all(&layer);
                spawn_local(async move {
                    motion::animate(&layer, &[&[("opacity", "0")], &[("opacity", "1")]], HOME_FADE_MS, "ease").await;
                });
            }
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
            on_close.call(());
        });
    });
    CLOSER.with(|c| *c.borrow_mut() = Some(closer.clone()));
    on_cleanup(move || {
        // Only this page's closer: a new page may already have replaced it.
        CLOSER.with(|c| {
            let mut c = c.borrow_mut();
            if c.as_ref().map(|mine| Rc::ptr_eq(mine, &closer)) == Some(true) {
                *c = None;
            }
        });
        // Home is shown again as the page goes, however it went.
        for layer in launcher::home_layers() {
            motion::cancel_all(&layer);
        }
    });

    let buttons = match resume {
        Some(label) => view! {
            <button class="hero-btn primary" data-nav="resume" data-primary="true" on:mouseenter=point_at
                on:click=move |_| on_play.call(PlayFrom::Resume)>{label}</button>
            <button class="hero-btn" data-nav="start" on:mouseenter=point_at
                on:click=move |_| on_play.call(PlayFrom::Start)>"Play from the beginning"</button>
        }
        .into_view(),
        None => view! {
            <button class="hero-btn primary" data-nav="play" data-primary="true" on:mouseenter=point_at
                on:click=move |_| on_play.call(PlayFrom::Start)>"Play"</button>
        }
        .into_view(),
    };

    view! {
        <div class="details-page" class:episode=episode data-testid="details-page">
            <div class="details-ground" node_ref=ground_ref style="opacity:0">
                {backdrop.map(|b| view! { <img class="details-backdrop" src=b alt="" /> })}
                <div class="details-col">
                    {move || match logo.clone().filter(|_| !logo_failed.get()) {
                        Some(l) => view! {
                            <img class="details-logo" src=l alt=title.clone() on:error=move |_| logo_failed.set(true) />
                        }.into_view(),
                        None => view! { <h1 class="details-title">{title.clone()}</h1> }.into_view(),
                    }}
                    {line.map(|l| view! { <p class="details-episode">{l}</p> })}
                    <div class="hero-facts">{facts.into_iter().map(fact_view).collect_view()}</div>
                    {description.map(|d| view! { <p class="details-description">{d}</p> })}
                    <div class="details-buttons">
                        {buttons}
                        {series_button}
                    </div>
                </div>
            </div>
            <div class="details-poster" node_ref=poster_ref style=poster_style>
                {poster.map(|p| view! { <img src=p alt="" /> })}
            </div>
        </div>
    }
}

fn point_at(ev: web_sys::MouseEvent) {
    if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = el.focus();
    }
}
