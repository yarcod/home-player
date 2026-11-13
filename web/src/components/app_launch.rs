//! An Android app opening the way Android opens one: its icon glides from its
//! card to the middle as the card's colour floods the screen from the card's
//! own shape, and a spinner shows under the icon if the app takes a moment.
//!
//! This draws it, in the pose it starts from; the launcher (`Launcher::play_app`)
//! moves it and says when the app is in or couldn't open.

use crate::art;
use crate::i18n::t;
use crate::launcher::error_note;
use crate::model::Item;
use crate::motion::{self, Level, Rect};
use crate::transition::Phase;
use leptos::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// The icon in the middle: an 18rem square, its centre 4rem above the screen's.
const ICON_REM: f64 = 18.0;
const ICON_RISE_REM: f64 = 4.0;
/// The spinner's gap below the icon.
const SPINNER_GAP_REM: f64 = 6.0;
const SPINNER_REM: f64 = 8.0;
/// The flood's corners as it leaves the card, a card's own, in rem.
pub const RADIUS_REM: f64 = 1.8;
/// Home's own colour, when the icon gives none.
pub const FALLBACK_COLOUR: &str = "var(--a1)";
/// An app card's icon: this share of the card's width, centred, its middle this
/// far down. Matches `.app-card-icon` in app.scss.
const CARD_ICON_WIDTH: f64 = 0.56;
const CARD_ICON_MIDDLE: f64 = 0.42;
/// How much of an icon its colour must cover to be the icon's colour.
const MIN_SHARE_PERCENT: usize = 15;

/// Where the icon waits for the app, on a `width` by `height` screen.
pub fn icon_rect(width: f64, height: f64) -> Rect {
    let rem = width / 192.0;
    let side = ICON_REM * rem;
    Rect { left: (width - side) / 2.0, top: (height - side) / 2.0 - ICON_RISE_REM * rem, width: side, height: side }
}

/// Where the icon is drawn on an app card at `card`.
pub fn icon_in_card(card: Rect) -> Rect {
    let side = card.width * CARD_ICON_WIDTH;
    Rect {
        left: card.left + (card.width - side) / 2.0,
        top: card.top + card.height * CARD_ICON_MIDDLE - side / 2.0,
        width: side,
        height: side,
    }
}

/// The clip-path that shows only `card` of the full-screen flood, with its corners.
pub fn card_inset(card: Rect, width: f64, height: f64) -> String {
    let radius = RADIUS_REM * width / 192.0;
    format!(
        "inset({:.2}px {:.2}px {:.2}px {:.2}px round {radius:.2}px)",
        card.top,
        width - card.left - card.width,
        height - card.top - card.height,
        card.left,
    )
}

/// The flood covering the whole screen, in the same form as `card_inset` so the
/// two interpolate.
pub const FULL_INSET: &str = "inset(0px 0px 0px 0px round 0px)";

/// The transform that puts the icon, laid out at `icon_rect`, over `at`.
pub fn icon_pose(at: Rect, width: f64, height: f64) -> String {
    motion::pose(icon_rect(width, height), at, 0.0, 1.0).0
}

/// The icon's dominant colour, from its RGBA pixels: the commonest of its vivid
/// colours. None when it has no clear colour (greys, black, white, or nothing
/// opaque, as `art::palette_from_pixels` judges it), or when that colour is only
/// an accent: SVT Play's green arrow on its black disc is not its colour.
pub fn app_colour(rgba: &[u8]) -> Option<(u8, u8, u8)> {
    // A round icon's transparent corners say nothing about it.
    let opaque: Vec<u8> = rgba.chunks_exact(4).filter(|px| px[3] >= 128).flatten().copied().collect();
    art::palette_from_pixels(&opaque)?;
    // Near enough colours share a bucket; the answer is the mean of the fullest.
    let mut buckets: HashMap<(u8, u8, u8), (u32, [u32; 3])> = HashMap::new();
    for px in opaque.chunks_exact(4) {
        let (max, min) = (px[0].max(px[1]).max(px[2]), px[0].min(px[1]).min(px[2]));
        let lightness = (max as u32 + min as u32) / 2;
        // As palette_from_pixels: greys, near-black and near-white don't count.
        if max - min < 10 || !(18..=237).contains(&lightness) {
            continue;
        }
        let (count, sum) = buckets.entry((px[0] >> 4, px[1] >> 4, px[2] >> 4)).or_default();
        *count += 1;
        for (s, c) in sum.iter_mut().zip(px) {
            *s += *c as u32;
        }
    }
    let (count, sum) = buckets.into_values().max_by_key(|(count, _)| *count)?;
    if (count as usize) * 100 < (opaque.len() / 4) * MIN_SHARE_PERCENT {
        return None;
    }
    Some(((sum[0] / count) as u8, (sum[1] / count) as u8, (sum[2] / count) as u8))
}

thread_local! {
    static COLOURS: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
}

/// The CSS colour of the icon at `url`, or None if it has none or can't be read.
/// Remembered once read, so the card and its launch ask once; an icon that
/// couldn't be read (as while Android rewrites them) is tried again next time.
pub async fn colour_of(url: &str) -> Option<String> {
    if let Some(known) = COLOURS.with(|c| c.borrow().get(url).cloned()) {
        return known;
    }
    let pixels = art::pixels(url, 48, 48).await?;
    let colour = app_colour(&pixels).map(|(r, g, b)| format!("rgb({r}, {g}, {b})"));
    COLOURS.with(|c| c.borrow_mut().insert(url.to_string(), colour.clone()));
    colour
}

/// An Android app's launch, over home: the colour, the icon (or its title's
/// tile, without one), the spinner while waiting, and why it couldn't open.
/// Drawn in the pose it starts from, the card at `from`.
#[component]
pub fn AppLaunch(
    item: Item,
    from: Rect,
    colour: String,
    on_back: Callback<()>,
    /// The launch's phase: the spinner shows while waiting, the reason once failed.
    #[prop(into)]
    phase: Signal<Phase>,
    /// The icon's URL, resolved; None for the title's tile.
    #[prop(default = None)]
    icon: Option<String>,
) -> impl IntoView {
    let (width, height) = motion::viewport();
    let rem = width / 192.0;
    let at = icon_rect(width, height);
    let full = motion::level() == Level::Full;
    // With fades only, both appear where they end, from nothing.
    let flood_style = if full {
        format!("background-color:{colour};clip-path:{}", card_inset(from, width, height))
    } else {
        format!("background-color:{colour};clip-path:{FULL_INSET};opacity:0")
    };
    let icon_style = format!(
        "left:{}px;top:{}px;width:{}px;height:{}px;{}",
        at.left,
        at.top,
        at.width,
        at.height,
        if full { format!("transform:{}", icon_pose(icon_in_card(from), width, height)) } else { "opacity:0".into() },
    );
    let spinner_style = format!(
        "left:{}px;top:{}px",
        at.left + at.width / 2.0 - SPINNER_REM * rem / 2.0,
        at.top + at.height + SPINNER_GAP_REM * rem,
    );
    let title = item.title.clone();
    let picture = match icon {
        Some(src) => view! { <img src=src alt="" /> }.into_view(),
        None => view! {
            <div class="card-art card-art-tile"></div>
            <span class="card-title poster-title">{title}</span>
        }
        .into_view(),
    };
    // Only once the flood is over and the app still isn't in: not over the flood,
    // nor flickering in as the app is revealed at its end.
    let waiting = move || phase.get() == Phase::Holding;
    let failed = move || match phase.get() {
        Phase::Failed(why) => Some(error_note(&why)),
        _ => None,
    };
    let note_top = at.top + at.height + SPINNER_GAP_REM * rem;
    view! {
        <div class="app-launch" data-testid="app-launch">
            <div class="app-flood" style=flood_style></div>
            <div class="app-icon" style=icon_style>{picture}</div>
            <Show when=waiting>
                <div class="launch-spinner app-spinner" style=spinner_style.clone()></div>
            </Show>
            {move || failed().map(|why| view! {
                <div class="app-error" style=format!("top:{note_top}px")>
                    <p class="launch-note error">{why}</p>
                    <button class="app-back focused" data-nav="back" on:click=move |_| on_back.call(())>{move || t::common_back()}</button>
                </div>
            })}
        </div>
    }
}
