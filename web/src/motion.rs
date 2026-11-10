//! Thin helpers over the Web Animations API for the launch transitions.
//! Animations run on the compositor; reduced motion degrades to fades only.

use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;

pub const LIFT_MS: u32 = 450;
pub const RUSH_MS: u32 = 550;
pub const FADE_UP_MS: u32 = 300;
pub const LIGHTS_MS: u32 = 450;
pub const FLOOD_MS: u32 = 520;
pub const EASE_OUT: &str = "cubic-bezier(.16,1,.3,1)";
pub const EASE_IN: &str = "cubic-bezier(.55,0,.9,.4)";
pub const EASE_INOUT: &str = "cubic-bezier(.7,0,.2,1)";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Full,
    Fades,
}

/// Fades only when the shell asks for it or the user prefers reduced motion.
pub fn level() -> Level {
    let Some(win) = web_sys::window() else {
        return Level::Full;
    };
    let flag = js_sys::Reflect::get(&win, &JsValue::from_str("__HOMEPLAYER_MOTION__"))
        .ok()
        .and_then(|v| v.as_string());
    if flag.as_deref() == Some("fades") {
        return Level::Fades;
    }
    let reduced = win
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|m| m.matches())
        .unwrap_or(false);
    if reduced {
        Level::Fades
    } else {
        Level::Full
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn rect_of(el: &web_sys::Element) -> Rect {
    let r = el.get_bounding_client_rect();
    Rect {
        left: r.left(),
        top: r.top(),
        width: r.width(),
        height: r.height(),
    }
}

/// The Web Animations API only recognises camelCase property names (`clipPath`);
/// a hyphenated `clip-path` is silently ignored, so callers may write CSS names.
fn camel_case(prop: &str) -> String {
    let mut out = String::with_capacity(prop.len());
    let mut upper = false;
    for c in prop.chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// Runs the keyframes and resolves `true` once finished, `false` if cancelled.
/// Property names may be kebab-case CSS names; they are converted to camelCase.
pub async fn animate(
    el: &web_sys::Element,
    keyframes: &[&[(&str, &str)]],
    ms: u32,
    easing: &str,
) -> bool {
    animate_after(el, keyframes, ms, 0, easing).await
}

/// `animate`, starting `delay` ms from now and holding the first keyframe until then.
pub async fn animate_after(
    el: &web_sys::Element,
    keyframes: &[&[(&str, &str)]],
    ms: u32,
    delay: u32,
    easing: &str,
) -> bool {
    let frames = js_sys::Array::new();
    for frame in keyframes {
        let obj = js_sys::Object::new();
        for (prop, value) in frame.iter() {
            let _ = js_sys::Reflect::set(&obj, &JsValue::from_str(&camel_case(prop)), &JsValue::from_str(value));
        }
        frames.push(&obj);
    }
    // Element.animate with options is gated behind web_sys_unstable_apis, so call it dynamically.
    let opts = js_sys::Object::new();
    for (k, v) in [
        ("duration", JsValue::from_f64(ms as f64)),
        ("easing", JsValue::from_str(easing)),
        ("delay", JsValue::from_f64(delay as f64)),
        ("fill", JsValue::from_str("both")),
    ] {
        let _ = js_sys::Reflect::set(&opts, &JsValue::from_str(k), &v);
    }
    let Ok(animate_fn) = js_sys::Reflect::get(el, &JsValue::from_str("animate")) else {
        return false;
    };
    let Ok(anim) = animate_fn
        .unchecked_into::<js_sys::Function>()
        .call2(el, &frames, &opts)
    else {
        return false;
    };
    let Ok(finished) = js_sys::Reflect::get(&anim, &JsValue::from_str("finished")) else {
        return false;
    };
    JsFuture::from(js_sys::Promise::from(finished)).await.is_ok()
}

/// True once the browser has decoded the image, so a reveal can't pop in half-painted.
pub async fn decoded(src: &str) -> bool {
    let Ok(img) = web_sys::HtmlImageElement::new() else {
        return false;
    };
    img.set_src(src);
    JsFuture::from(img.decode()).await.is_ok()
}

/// Resolves after two animation frames, by which time whatever was changed
/// before the call has been painted.
pub async fn painted() {
    for _ in 0..2 {
        let frame = js_sys::Promise::new(&mut |resolve, _| {
            match web_sys::window() {
                Some(win) => {
                    let _ = win.request_animation_frame(&resolve);
                }
                None => {
                    let _ = resolve.call0(&JsValue::NULL);
                }
            }
        });
        let _ = JsFuture::from(frame).await;
    }
}

/// Cancel every animation on `el`, so it shows its own style again. Finished
/// animations hold their last frame, and would otherwise stack under the next.
pub fn cancel_all(el: &web_sys::Element) {
    let Ok(get) = js_sys::Reflect::get(el, &JsValue::from_str("getAnimations")) else {
        return;
    };
    let Ok(list) = get.unchecked_into::<js_sys::Function>().call0(el) else {
        return;
    };
    for anim in js_sys::Array::from(&list).iter() {
        if let Ok(cancel) = js_sys::Reflect::get(&anim, &JsValue::from_str("cancel")) {
            let _ = cancel.unchecked_into::<js_sys::Function>().call0(&anim);
        }
    }
}

/// Whether `el` has an animation or transition still running.
pub fn is_animating(el: &web_sys::Element) -> bool {
    let Ok(get) = js_sys::Reflect::get(el, &JsValue::from_str("getAnimations")) else {
        return false;
    };
    let Ok(list) = get.unchecked_into::<js_sys::Function>().call0(el) else {
        return false;
    };
    js_sys::Array::from(&list).iter().any(|anim| {
        js_sys::Reflect::get(&anim, &JsValue::from_str("playState"))
            .ok()
            .and_then(|s| s.as_string())
            .is_some_and(|s| s == "running")
    })
}

/// Cancel the animations on `el` that have finished and are only holding their
/// last frame, leaving alone any that a newer fade has started since.
pub fn release_finished(el: &web_sys::Element) {
    let Ok(get) = js_sys::Reflect::get(el, &JsValue::from_str("getAnimations")) else {
        return;
    };
    let Ok(list) = get.unchecked_into::<js_sys::Function>().call0(el) else {
        return;
    };
    for anim in js_sys::Array::from(&list).iter() {
        let finished = js_sys::Reflect::get(&anim, &JsValue::from_str("playState"))
            .ok()
            .and_then(|s| s.as_string())
            .is_some_and(|s| s == "finished");
        if finished {
            if let Ok(cancel) = js_sys::Reflect::get(&anim, &JsValue::from_str("cancel")) {
                let _ = cancel.unchecked_into::<js_sys::Function>().call0(&anim);
            }
        }
    }
}

/// How an element laid out at `base` is transformed and clipped to show its
/// picture exactly over `at`: scaled to cover it, centred on it, and clipped to
/// its shape. So a picture can move between differently shaped boxes using only
/// transform and clip-path, with `transform-origin` at its centre.
/// Returns (transform, clip-path); `zoom` scales further about the centre.
pub fn pose(base: Rect, at: Rect, radius: f64, zoom: f64) -> (String, String) {
    let s = (at.width / base.width).max(at.height / base.height);
    let dx = (at.left + at.width / 2.0) - (base.left + base.width / 2.0);
    let dy = (at.top + at.height / 2.0) - (base.top + base.height / 2.0);
    let ix = ((base.width - at.width / s) / 2.0).max(0.0);
    let iy = ((base.height - at.height / s) / 2.0).max(0.0);
    (
        format!("translate({dx:.2}px, {dy:.2}px) scale({:.5})", s * zoom),
        format!("inset({iy:.2}px {ix:.2}px round {:.2}px)", radius / s),
    )
}

/// Where a picture of `aspect` (width / height) waits for its content: centred,
/// 64% of the screen high, a little above the middle to leave room for a line
/// beneath. Never wider than 64% of the screen.
pub fn wait_spot(aspect: f64, width: f64, height: f64) -> Rect {
    let mut h = height * 0.64;
    let mut w = h * aspect;
    if w > width * 0.64 {
        w = width * 0.64;
        h = w / aspect;
    }
    Rect { left: (width - w) / 2.0, top: (height - h) / 2.0 - height * 0.03, width: w, height: h }
}

/// How much further the waiting picture grows in the rush: well past every edge.
pub fn rush_zoom(at: Rect, width: f64, height: f64) -> f64 {
    (width / at.width).max(height / at.height) * 1.7
}

/// The window's size in CSS pixels.
pub fn viewport() -> (f64, f64) {
    let Some(win) = web_sys::window() else { return (1920.0, 1080.0) };
    let w = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1920.0);
    let h = win.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(1080.0);
    (w, h)
}

/// `prop`'s value as `el` shows it now, mid-animation included. For starting a
/// new motion exactly where an interrupted one left off.
pub fn computed(el: &web_sys::Element, prop: &str) -> Option<String> {
    web_sys::window()?
        .get_computed_style(el)
        .ok()
        .flatten()?
        .get_property_value(prop)
        .ok()
        .filter(|v| !v.is_empty())
}
