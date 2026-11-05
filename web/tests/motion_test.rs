use home_player_web::motion::{animate, level, Level};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// A div appended to the body; removed on drop so failures don't leak.
struct Node(web_sys::Element);

impl Node {
    fn new() -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let el = doc.create_element("div").unwrap();
        doc.body().unwrap().append_child(&el).unwrap();
        Node(el)
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.0.remove();
    }
}

#[wasm_bindgen_test]
async fn animate_resolves_true_when_finished() {
    let n = Node::new();
    let ok = animate(&n.0, &[&[("opacity", "0")], &[("opacity", "1")]], 10, "linear").await;
    assert!(ok);
}

/// Element.getAnimations() is unstable in web-sys, so cancel through JS.
fn cancel_all(el: &web_sys::Element) {
    let get = js_sys::Reflect::get(el, &JsValue::from_str("getAnimations")).unwrap();
    let list: js_sys::Array = get.unchecked_into::<js_sys::Function>().call0(el).unwrap().into();
    for anim in list.iter() {
        let cancel = js_sys::Reflect::get(&anim, &JsValue::from_str("cancel")).unwrap();
        cancel.unchecked_into::<js_sys::Function>().call0(&anim).unwrap();
    }
}

#[wasm_bindgen_test]
async fn animate_resolves_false_when_cancelled() {
    let n = Node::new();
    let fut = animate(&n.0, &[&[("opacity", "0")], &[("opacity", "1")]], 5000, "linear");
    let cancel = async {
        // `animate` starts its animation synchronously on first poll, so a short wait is enough.
        gloo_timers::future::TimeoutFuture::new(20).await;
        cancel_all(&n.0);
    };
    let (ok, _) = futures::join!(fut, cancel);
    assert!(!ok);
}

#[wasm_bindgen_test]
fn level_is_fades_when_flag_set() {
    let win = web_sys::window().unwrap();
    let key = JsValue::from_str("__HOMEPLAYER_MOTION__");
    js_sys::Reflect::set(&win, &key, &JsValue::from_str("fades")).unwrap();
    assert_eq!(level(), Level::Fades);
    js_sys::Reflect::delete_property(&win, &key).unwrap();
    assert_eq!(level(), Level::Full);
}

#[wasm_bindgen_test]
async fn animate_accepts_kebab_case_properties() {
    let n = Node::new();
    let el = n.0.clone();
    let fut = animate(
        &n.0,
        &[&[("clip-path", "inset(10px)")], &[("clip-path", "inset(0px)")]],
        5000,
        "linear",
    );
    let check = async {
        gloo_timers::future::TimeoutFuture::new(20).await;
        let get = js_sys::Reflect::get(&el, &JsValue::from_str("getAnimations")).unwrap();
        let list: js_sys::Array = get.unchecked_into::<js_sys::Function>().call0(&el).unwrap().into();
        let anim = list.get(0);
        let effect = js_sys::Reflect::get(&anim, &JsValue::from_str("effect")).unwrap();
        let kf = js_sys::Reflect::get(&effect, &JsValue::from_str("getKeyframes")).unwrap();
        let frames: js_sys::Array = kf.unchecked_into::<js_sys::Function>().call0(&effect).unwrap().into();
        let clip = js_sys::Reflect::get(&frames.get(0), &JsValue::from_str("clipPath")).unwrap();
        cancel_all(&el);
        clip.as_string()
    };
    let (_, clip) = futures::join!(fut, check);
    assert_eq!(clip.as_deref(), Some("inset(10px)"));
}
