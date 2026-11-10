//! What the page learns from the art: the colour of the room, and where a logo's
//! ink actually starts.
//!
//! Both read pixels, so the images are fetched with CORS. If that fails the colour
//! comes from the title and the logo stays as it is, as neither is worth a hole.

use futures::channel::oneshot;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlElement, HtmlImageElement};

use crate::motion;

/// The room's colours, as CSS values. Dark enough for paper-white text to read.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub base: String,
    pub light: String,
    pub glow: String,
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> String {
    format!("hsl({:.0} {:.0}% {:.0}%)", hue, saturation * 100.0, lightness * 100.0)
}

fn room(hue1: f64, sat1: f64, hue2: f64, sat2: f64) -> Palette {
    Palette {
        base: hsl(hue1, sat1.clamp(0.42, 0.72), 0.17),
        light: hsl(hue2, sat2.clamp(0.5, 0.8), 0.27),
        glow: hsl(hue1, (sat1 + 0.25).clamp(0.7, 0.95), 0.6),
    }
}

/// A steady colour for a title whose art can't be read.
pub fn palette_from_name(name: &str) -> Palette {
    let hue = name.chars().fold(0u32, |h, c| (h * 31 + c as u32) % 360) as f64;
    room(hue, 0.55, (hue + 40.0) % 360.0, 0.6)
}

const HUE_BINS: usize = 18;

/// The art's two main hues, from RGBA pixels. Vivid pixels count most, and greys,
/// near-black and near-white not at all, or most films would come out brown.
pub fn palette_from_pixels(rgba: &[u8]) -> Option<Palette> {
    let mut weight = [0.0f64; HUE_BINS];
    let mut sat = [0.0f64; HUE_BINS];
    let mut hue_x = [0.0f64; HUE_BINS];
    let mut hue_y = [0.0f64; HUE_BINS];
    for px in rgba.chunks_exact(4) {
        let (r, g, b) = (px[0] as f64 / 255.0, px[1] as f64 / 255.0, px[2] as f64 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (lightness, delta) = ((max + min) / 2.0, max - min);
        if delta < 0.04 || !(0.07..=0.93).contains(&lightness) {
            continue;
        }
        let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
        let sector = if max == r {
            ((g - b) / delta + 6.0) % 6.0
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        let hue = sector * 60.0;
        let w = saturation * saturation * (1.0 - (lightness - 0.5).abs());
        let bin = (hue / 360.0 * HUE_BINS as f64) as usize % HUE_BINS;
        weight[bin] += w;
        sat[bin] += saturation * w;
        hue_x[bin] += hue.to_radians().cos() * w;
        hue_y[bin] += hue.to_radians().sin() * w;
    }
    let mut order: Vec<usize> = (0..HUE_BINS).collect();
    order.sort_by(|a, b| weight[*b].total_cmp(&weight[*a]));
    let top = order[0];
    if weight[top] <= 0.0 {
        return None;
    }
    let hue_of = |bin: usize| (hue_y[bin].atan2(hue_x[bin]).to_degrees() + 360.0) % 360.0;
    let gap = |a: f64, b: f64| {
        let g = (a - b).abs() % 360.0;
        if g > 180.0 { 360.0 - g } else { g }
    };
    let main = hue_of(top);
    let second = order
        .iter()
        .copied()
        .find(|bin| weight[*bin] > weight[top] * 0.08 && gap(hue_of(*bin), main) > 35.0);
    Some(match second {
        Some(bin) => room(main, sat[top] / weight[top], hue_of(bin), sat[bin] / weight[bin]),
        None => room(main, sat[top] / weight[top], (main + 28.0) % 360.0, 0.6),
    })
}

/// The box around a logo's visible pixels as `(x, y, width, height)`, or `None` if
/// it's blank or already has next to no padding.
pub fn ink_bounds(rgba: &[u8], width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for y in 0..height {
        for x in 0..width {
            if rgba[((y * width + x) * 4 + 3) as usize] > 16 {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    if left < 3 && top < 3 && width - right < 4 && height - bottom < 4 {
        return None;
    }
    Some((left, top, right - left + 1, bottom - top + 1))
}

async fn load_image(url: &str) -> Option<HtmlImageElement> {
    let image = HtmlImageElement::new().ok()?;
    image.set_cross_origin(Some("anonymous"));
    let (send, receive) = oneshot::channel::<bool>();
    let send = Rc::new(RefCell::new(Some(send)));
    let settle = move |loaded: bool| {
        let send = send.clone();
        Closure::once_into_js(move || {
            if let Some(send) = send.borrow_mut().take() {
                let _ = send.send(loaded);
            }
        })
    };
    image.set_onload(Some(settle(true).unchecked_ref()));
    image.set_onerror(Some(settle(false).unchecked_ref()));
    image.set_src(url);
    receive.await.unwrap_or(false).then_some(image)
}

fn canvas(width: u32, height: u32) -> Option<(HtmlCanvasElement, CanvasRenderingContext2d)> {
    let element: HtmlCanvasElement =
        gloo_utils::document().create_element("canvas").ok()?.dyn_into().ok()?;
    element.set_width(width);
    element.set_height(height);
    let context = element.get_context("2d").ok()??.dyn_into().ok()?;
    Some((element, context))
}

thread_local! {
    static PALETTES: RefCell<HashMap<String, Palette>> = RefCell::new(HashMap::new());
    static LOGOS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    static LIGHT_TOKEN: Cell<u32> = const { Cell::new(0) };
    /// The latest relight to have reached the room.
    static LIGHT_DONE: Cell<u32> = const { Cell::new(0) };
    /// A relight waiting for focus to settle, and the mark of its timer.
    static SETTLING: RefCell<Option<(Option<String>, String)>> = const { RefCell::new(None) };
    static SETTLE_TOKEN: Cell<u32> = const { Cell::new(0) };
    /// The colours waiting for the room's off layer to finish fading out.
    static ROOM_WAITING: RefCell<Option<Palette>> = const { RefCell::new(None) };
}

/// The image at `url` drawn `width` by `height`, as RGBA pixels. None if it
/// can't be loaded, or read (it came without CORS headers).
pub async fn pixels(url: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    let image = load_image(url).await?;
    let (_, context) = canvas(width, height)?;
    context
        .draw_image_with_html_image_element_and_dw_and_dh(
            &image, 0.0, 0.0, width as f64, height as f64,
        )
        .ok()?;
    // Throws if the art came without CORS headers.
    let pixels = context.get_image_data(0.0, 0.0, width as f64, height as f64).ok()?;
    Some(pixels.data().0)
}

async fn sample(url: &str) -> Option<Palette> {
    palette_from_pixels(&pixels(url, 48, 27).await?)
}

async fn palette_of(url: Option<&str>, name: &str) -> Palette {
    let Some(url) = url else { return palette_from_name(name) };
    if let Some(known) = PALETTES.with(|p| p.borrow().get(url).cloned()) {
        return known;
    }
    let palette = sample(url).await.unwrap_or_else(|| palette_from_name(name));
    PALETTES.with(|p| p.borrow_mut().insert(url.to_string(), palette.clone()));
    palette
}

/// A background for a cover shown whole on a wider card, in the cover's own colours.
/// None if its art can't be read: then the card's own ground shows through.
pub async fn ground_of(url: &str) -> Option<String> {
    let known = PALETTES.with(|p| p.borrow().get(url).cloned());
    let palette = match known {
        Some(palette) => palette,
        None => {
            let palette = sample(url).await?;
            PALETTES.with(|p| p.borrow_mut().insert(url.to_string(), palette.clone()));
            palette
        }
    };
    Some(format!("linear-gradient(140deg, {}, {})", palette.light, palette.base))
}

/// The root's colours change at once, even with a room swap still waiting: a
/// page's ground reads them, and colours arriving later would snap under an open page.
fn apply(palette: &Palette) {
    let Some(root) = gloo_utils::document().document_element() else { return };
    let Ok(root) = root.dyn_into::<HtmlElement>() else { return };
    pin_outgoing_layer(&root);
    let style = root.style();
    let _ = style.set_property("--a1", &palette.base);
    let _ = style.set_property("--a2", &palette.light);
    let _ = style.set_property("--glow", &palette.glow);
    swap_room_layer(palette);
}

/// A layer that has never been painted inherits its colours from the root, so it would
/// follow the root to the new palette and nothing would fade. Hold the root's current
/// colours on the lit layer before the root changes.
fn pin_outgoing_layer(root: &HtmlElement) {
    let Ok(Some(layer)) = gloo_utils::document().query_selector(".room > .room-layer.in") else {
        return;
    };
    let Ok(layer) = layer.dyn_into::<HtmlElement>() else { return };
    let Some(computed) = web_sys::window()
        .and_then(|w| w.get_computed_style(root).ok().flatten())
    else {
        return;
    };
    let style = layer.style();
    for name in ["--a1", "--a2"] {
        if style.get_property_value(name).unwrap_or_default().is_empty() {
            let value = computed.get_property_value(name).unwrap_or_default();
            if !value.trim().is_empty() {
                let _ = style.set_property(name, value.trim());
            }
        }
    }
}

/// Settle after a card takes focus before the room is relit, so that crossing a row
/// doesn't flicker every colour along it.
pub const RELIGHT_SETTLE_MS: u32 = 400;
/// How often a waiting swap looks at the room's fading layer.
const ROOM_POLL_MS: u32 = 100;

fn room_layers() -> Option<(web_sys::Element, web_sys::Element)> {
    let room = gloo_utils::document().query_selector(".room").ok()??;
    let layers = room.children();
    if layers.length() != 2 {
        return None;
    }
    let (a, b) = (layers.item(0)?, layers.item(1)?);
    Some(if a.class_list().contains("in") { (a, b) } else { (b, a) })
}

/// Fade `palette` in on the layer that is off. Only opacity animates, so a relight
/// never restyles the page.
fn paint_room_layer(on: &web_sys::Element, off: &web_sys::Element, palette: &Palette) {
    let Ok(off_html) = off.clone().dyn_into::<HtmlElement>() else { return };
    let style = off_html.style();
    let _ = style.set_property("--a1", &palette.base);
    let _ = style.set_property("--a2", &palette.light);
    let _ = off.class_list().add_1("in");
    let _ = on.class_list().remove_1("in");
}

/// Waits while the layer that is off is still fading out, painting whichever
/// palette is latest once it has gone.
async fn swap_when_room_is_free() {
    loop {
        gloo_timers::future::TimeoutFuture::new(ROOM_POLL_MS).await;
        match room_layers() {
            Some((_, off)) if motion::is_animating(&off) => continue,
            Some((on, off)) => {
                if let Some(palette) = ROOM_WAITING.with(|w| w.borrow_mut().take()) {
                    paint_room_layer(&on, &off, &palette);
                }
                return;
            }
            None => {
                ROOM_WAITING.with(|w| w.borrow_mut().take());
                return;
            }
        }
    }
}

/// Fade the room to `palette`. The layer that is off may still be visibly fading
/// out from the last relight, and painting it now would snap it to the new colours;
/// then only the latest palette is kept until it has finished.
fn swap_room_layer(palette: &Palette) {
    let waiting = ROOM_WAITING.with(|w| {
        let mut w = w.borrow_mut();
        let busy = w.is_some();
        if busy {
            *w = Some(palette.clone());
        }
        busy
    });
    if waiting {
        return;
    }
    let Some((on, off)) = room_layers() else { return };
    if motion::is_animating(&off) {
        ROOM_WAITING.with(|w| *w.borrow_mut() = Some(palette.clone()));
        wasm_bindgen_futures::spawn_local(swap_when_room_is_free());
    } else {
        paint_room_layer(&on, &off, palette);
    }
}

/// Light the room from this art. A newer call wins, however the two finish.
pub fn light_by(url: Option<String>, name: String) {
    let token = LIGHT_TOKEN.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    wasm_bindgen_futures::spawn_local(async move {
        let palette = palette_of(url.as_deref(), &name).await;
        if LIGHT_TOKEN.with(|t| t.get()) == token {
            apply(&palette);
            LIGHT_DONE.with(|d| d.set(token));
        }
    });
}

/// Light the room from this art once focus has rested for `wait_ms`. Moving on
/// sooner cancels it.
pub fn light_when_settled(url: Option<String>, name: String, wait_ms: u32) {
    let token = SETTLE_TOKEN.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    SETTLING.with(|s| *s.borrow_mut() = Some((url, name)));
    leptos::set_timeout(
        move || {
            if SETTLE_TOKEN.with(|t| t.get()) == token {
                flush_relight();
            }
        },
        std::time::Duration::from_millis(wait_ms as u64),
    );
}

/// Light the room now with any relight still waiting for focus to settle, and
/// cancel its timer: a page opening must not have its ground relit from under it.
pub fn flush_relight() {
    SETTLE_TOKEN.with(|t| t.set(t.get().wrapping_add(1)));
    if let Some((url, name)) = SETTLING.with(|s| s.borrow_mut().take()) {
        light_by(url, name);
    }
}

/// Resolves once the latest relight has reached the room. One that outlasts
/// `patience_ms` (art that won't load) is dropped, or it would arrive late and
/// snap whatever is reading the colours by then.
pub async fn lit(patience_ms: u32) {
    let started = js_sys::Date::now();
    while LIGHT_TOKEN.with(|t| t.get()) != LIGHT_DONE.with(|d| d.get()) {
        if js_sys::Date::now() - started >= patience_ms as f64 {
            LIGHT_TOKEN.with(|t| {
                t.set(t.get().wrapping_add(1));
                LIGHT_DONE.with(|d| d.set(t.get()));
            });
            return;
        }
        gloo_timers::future::TimeoutFuture::new(16).await;
    }
}

async fn trim(url: &str) -> Option<String> {
    let image = load_image(url).await?;
    let (width, height) = (image.natural_width(), image.natural_height());
    let (_, context) = canvas(width, height)?;
    context.draw_image_with_html_image_element(&image, 0.0, 0.0).ok()?;
    let pixels = context.get_image_data(0.0, 0.0, width as f64, height as f64).ok()?;
    let (x, y, ink_width, ink_height) = ink_bounds(&pixels.data(), width, height)?;
    let (output, context) = canvas(ink_width, ink_height)?;
    context.draw_image_with_html_image_element(&image, -(x as f64), -(y as f64)).ok()?;
    output.to_data_url().ok()
}

/// `url` with a logo's transparent padding cut away, so that it lines up with the
/// text below it. `url` itself if there's nothing to cut or it can't be read.
pub async fn trimmed_logo(url: String) -> String {
    if let Some(known) = LOGOS.with(|l| l.borrow().get(&url).cloned()) {
        return known;
    }
    let trimmed = trim(&url).await.unwrap_or_else(|| url.clone());
    LOGOS.with(|l| l.borrow_mut().insert(url, trimmed.clone()));
    trimmed
}
