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
        ("fill", JsValue::from_str("forwards")),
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
