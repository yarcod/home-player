//! The Home screen's pure helpers: what a tile says and what a press does.

use home_player_web::api::{EveningStatus, HomeDevice};
use home_player_web::components::home_assistant::{
    current_level, device_label, following_chip, level_step, lock_press, row_step, LockPress, REFRESH_MS,
    YES_GUARD_MS,
};
use home_player_web::i18n::{format_percent, set_language};
use home_player_web::nav::Direction;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

fn device(kind: &str, state: &str, on: Option<bool>, level: Option<u8>) -> HomeDevice {
    HomeDevice {
        id: format!("{kind}.x"),
        name: "X".into(),
        kind: kind.into(),
        on,
        level,
        reachable: true,
        group: false,
        state: state.into(),
    }
}

fn evening(start: &str, following: bool) -> EveningStatus {
    EveningStatus {
        in_window: true,
        following,
        start: start.into(),
        end: "02:00".into(),
        run: "idle".into(),
    }
}

#[wasm_bindgen_test]
fn level_step_moves_by_ten_and_clamps() {
    assert_eq!(level_step(Some(50), true), 60);
    assert_eq!(level_step(Some(50), false), 40);
    assert_eq!(level_step(Some(95), true), 100);
    assert_eq!(level_step(Some(100), true), 100);
    assert_eq!(level_step(Some(5), false), 0);
    assert_eq!(level_step(Some(0), false), 0);
    assert_eq!(level_step(None, true), 10);
    assert_eq!(level_step(None, false), 0);
}

#[wasm_bindgen_test]
fn a_light_on_without_a_level_steps_down_from_full() {
    let on_no_level = device("light", "on", Some(true), None);
    assert_eq!(current_level(&on_no_level), Some(100));
    assert_eq!(level_step(current_level(&on_no_level), false), 90);
    let off = device("light", "off", Some(false), Some(70));
    assert_eq!(current_level(&off), Some(0));
    assert_eq!(level_step(current_level(&off), true), 10);
    assert_eq!(current_level(&device("light", "on", Some(true), Some(40))), Some(40));
}

#[wasm_bindgen_test]
fn lock_press_by_state() {
    assert_eq!(lock_press(&device("lock", "unlocked", Some(true), None)), LockPress::LockNow);
    assert_eq!(lock_press(&device("lock", "locked", Some(false), None)), LockPress::AskUnlock);
    // A jammed or vanished lock is never guessed at.
    assert_eq!(lock_press(&device("lock", "jammed", None, None)), LockPress::Nothing);
    assert_eq!(lock_press(&device("lock", "unavailable", None, None)), LockPress::Nothing);
}

#[wasm_bindgen_test]
fn device_label_cases() {
    set_language("sv");
    let unreachable = HomeDevice { reachable: false, ..device("light", "unavailable", None, None) };
    assert_eq!(device_label(&unreachable), "Ej nåbar");
    let dimmed = device("light", "on", Some(true), Some(60));
    assert_eq!(device_label(&dimmed), format!("På · {}", format_percent(60.0)));
    assert!(device_label(&dimmed).starts_with("På · 60"));
    assert_eq!(device_label(&device("switch", "on", Some(true), None)), "På");
    assert_eq!(device_label(&device("light", "off", Some(false), Some(0))), "Av");
    assert_eq!(device_label(&device("lock", "locked", Some(false), None)), "Låst");
    assert_eq!(device_label(&device("lock", "unlocked", Some(true), None)), "Upplåst");
    assert_eq!(device_label(&device("lock", "jammed", None, None)), "jammed");
    assert_eq!(device_label(&device("media", "standby", None, None)), "standby");
    set_language("en");
    assert_eq!(device_label(&unreachable), "Unreachable");
    assert_eq!(device_label(&device("lock", "locked", Some(false), None)), "Locked");
}

#[wasm_bindgen_test]
fn following_chip_reads_the_hour() {
    set_language("sv");
    assert_eq!(following_chip(&evening("19:00", true)), "Följer filmen efter 19 · På");
    assert_eq!(following_chip(&evening("19:30", false)), "Följer filmen efter 19 · Av");
    set_language("en");
    assert_eq!(following_chip(&evening("19:00", true)), "Follows the film after 19 · On");
}

#[wasm_bindgen_test]
fn mood_glyph_has_a_path_for_every_key_and_falls_back() {
    let keys = ["film", "pause", "cozy", "bright", "night", "mood"];
    for k in keys {
        assert!(!mood_glyph(k).is_empty(), "{k}");
    }
    let distinct: std::collections::HashSet<_> = keys.iter().map(|k| mood_glyph(k)).collect();
    assert_eq!(distinct.len(), keys.len());
    assert_eq!(mood_glyph("whatever"), mood_glyph("mood"));
}

#[wasm_bindgen_test]
fn rows_walk_up_down_and_along() {
    // Chip, moods (3), house (2), one room (4).
    let rows = [1, 3, 2, 4];
    assert_eq!(row_step(&rows, (1, 2), Direction::Right), None);
    assert_eq!(row_step(&rows, (1, 0), Direction::Left), None);
    assert_eq!(row_step(&rows, (1, 1), Direction::Right), Some((1, 2)));
    // Down keeps the column where the next row has one, else its last tile.
    assert_eq!(row_step(&rows, (1, 2), Direction::Down), Some((2, 1)));
    assert_eq!(row_step(&rows, (2, 1), Direction::Down), Some((3, 1)));
    assert_eq!(row_step(&rows, (3, 3), Direction::Down), None);
    // The chip sits above the first row.
    assert_eq!(row_step(&rows, (1, 2), Direction::Up), Some((0, 0)));
    assert_eq!(row_step(&rows, (0, 0), Direction::Up), None);
    // A row with nothing pressable is stepped over.
    assert_eq!(row_step(&[2, 0, 3], (0, 1), Direction::Down), Some((2, 1)));
}

// --- the mounted screen, against a fake backend -----------------------------------

use home_player_web::components::home_assistant::{mood_glyph, press, HomeAssistantScreen};

const HOME_JSON: &str = r#"{"configured": true,
  "moods": [{"id": "film", "name": "Film", "icon": "film"}, {"id": "mys", "name": "Mys", "icon": "bogus"}],
  "house": [{"id": "lock.ytterdorr", "name": "Ytterdörr", "kind": "lock", "on": false, "level": null,
             "reachable": true, "group": false, "state": "locked"}],
  "rooms": [{"id": "kok", "name": "Kök", "devices": [
     {"id": "light.kok", "name": "Kök", "kind": "light", "on": true, "level": 50, "reachable": true, "group": true, "state": "on"},
     {"id": "light.kok_tak", "name": "Tak", "kind": "light", "on": null, "level": null, "reachable": false, "group": false, "state": "unavailable"}]}],
  "evening": {"in_window": true, "following": true, "start": "19:00", "end": "02:00", "run": "idle"}}"#;

/// Every request goes to `window.__calls` as "METHOD url body"; GET /home gets
/// the status above, a device call gets that device back.
fn fake_backend() {
    js_sys::eval("window.__realFetch = window.fetch; window.__calls = [];").unwrap();
    let script = format!(
        r#"window.__home = {HOME_JSON};
        window.fetch = async (input, init) => {{
            const url = typeof input === 'string' ? input : input.url;
            const method = (init && init.method) || (input.method) || 'GET';
            const body = init && init.body ? String(init.body) : (typeof input === 'string' ? '' : await input.clone().text());
            window.__calls.push(method + ' ' + url + ' ' + body);
            const json = (v) => (new Response(JSON.stringify(v), {{headers: {{'Content-Type': 'application/json'}}}}));
            if (url.endsWith('/home')) return json(window.__home);
            const m = url.match(/\/home\/devices\/([^/]+)\//);
            if (m) {{
                const all = window.__home.house.concat(...window.__home.rooms.map(r => r.devices));
                return json(all.find(d => d.id === m[1]));
            }}
            return new Response(null, {{status: 204}});
        }};"#
    );
    js_sys::eval(&script).unwrap();
}

fn calls() -> Vec<String> {
    let v = js_sys::eval("window.__calls").unwrap();
    js_sys::Array::from(&v).iter().filter_map(|c| c.as_string()).collect()
}

fn focused_nav() -> Option<String> {
    gloo_utils::document().active_element()?.get_attribute("data-nav")
}

async fn settle() {
    gloo_timers::future::TimeoutFuture::new(60).await;
}

#[wasm_bindgen_test]
async fn the_screen_walks_rows_and_never_unlocks_without_a_yes() {
    let _one_at_a_time = serial().await;
    set_language("sv");
    fake_backend();
    let (container, _guard) = mount_screen();
    until_focused().await;

    // Each mood tile carries its glyph above the name.
    for id in ["film", "mys"] {
        let sel = format!("[data-testid=ha-mood-{id}] svg path");
        assert!(container.query_selector(&sel).unwrap().is_some(), "{id}");
    }

    // Arrives on the first mood; the chip reads the evening hour.
    assert_eq!(focused_nav().as_deref(), Some("mood:film"));
    let chip = container.query_selector("[data-testid=ha-following]").unwrap().unwrap();
    assert_eq!(chip.text_content().unwrap(), "Följer filmen efter 19 · På");
    assert!(press(Direction::Right));
    assert_eq!(focused_nav().as_deref(), Some("mood:mys"));
    // Off the end of a row is handed back; Left off its start too (the rail).
    assert!(!press(Direction::Right));
    assert!(press(Direction::Left));
    assert!(!press(Direction::Left));
    assert!(press(Direction::Up));
    assert_eq!(focused_nav().as_deref(), Some("following"));
    assert!(press(Direction::Down));
    assert!(press(Direction::Down));
    assert_eq!(focused_nav().as_deref(), Some("lock.ytterdorr"));

    // A locked door asks, with No focused; Select there leaves it locked.
    assert!(press(Direction::Select));
    settle().await;
    assert!(container.query_selector("[data-testid=ha-unlock-confirm]").unwrap().is_some());
    assert_eq!(focused_nav().as_deref(), Some("no"));
    assert!(press(Direction::Select));
    settle().await;
    assert!(container.query_selector("[data-testid=ha-unlock-confirm]").unwrap().is_none());
    assert!(!calls().iter().any(|c| c.contains("/unlock")), "No must not unlock: {:?}", calls());
    assert_eq!(focused_nav().as_deref(), Some("lock.ytterdorr"));

    // Back closes the confirm too, without unlocking.
    press(Direction::Select);
    settle().await;
    assert!(press(Direction::Back));
    settle().await;
    assert!(!calls().iter().any(|c| c.contains("/unlock")));

    // Yes, reached on purpose, unlocks with the explicit flag.
    press(Direction::Select);
    settle().await;
    press(Direction::Right);
    assert_eq!(focused_nav().as_deref(), Some("yes"));
    past_yes_guard().await;
    press(Direction::Select);
    settle().await;
    let unlock: Vec<_> = calls().into_iter().filter(|c| c.contains("/unlock")).collect();
    assert_eq!(unlock, vec![r#"POST http://127.0.0.1:1/home/devices/lock.ytterdorr/unlock {"confirmed":true}"#]);

    // The room's group is "Alla lampor"; its unreachable lamp is disabled and skipped.
    press(Direction::Down);
    assert_eq!(focused_nav().as_deref(), Some("light.kok"));
    let group = container.query_selector("[data-nav='light.kok'] .ha-name").unwrap().unwrap();
    assert_eq!(group.text_content().unwrap(), "Alla lampor");
    assert!(container.query_selector("[data-nav='light.kok_tak']").unwrap().unwrap().has_attribute("disabled"));
    assert!(!press(Direction::Right));

    // A long press (Menu) opens brightness; Right steps 10 %, Back closes it.
    assert!(press(Direction::Menu));
    settle().await;
    assert!(container.query_selector("[data-testid=ha-brightness]").unwrap().is_some());
    press(Direction::Right);
    settle().await;
    assert!(calls().iter().any(|c| c == r#"POST http://127.0.0.1:1/home/devices/light.kok/level {"pct":60}"#), "{:?}", calls());
    assert!(press(Direction::Back));
    settle().await;
    assert!(container.query_selector("[data-testid=ha-brightness]").unwrap().is_none());
    // With nothing open, Back is the app's: it closes the screen.
    assert!(!press(Direction::Back));

    container.remove();
}

async fn past_yes_guard() {
    gloo_timers::future::TimeoutFuture::new(YES_GUARD_MS as u32 + 100).await;
}

fn mount_screen() -> (web_sys::Element, impl Drop) {
    // dom_nav remembers the last tile per screen; each test starts fresh.
    home_player_web::dom_nav::enter(".nothing-here", "another-screen");
    let container = gloo_utils::document().create_element("div").unwrap();
    gloo_utils::body().append_child(&container).unwrap();
    let el: web_sys::HtmlElement = wasm_bindgen::JsCast::unchecked_into(container.clone());
    let handle = leptos::mount_to(el, || {
        leptos::view! { <HomeAssistantScreen base="http://127.0.0.1:1".to_string() /> }
    });
    (container, Guard(Some(handle)))
}

/// Unmounts and puts the real fetch back, whatever the test did.
struct Guard<T>(Option<T>);
impl<T> Drop for Guard<T> {
    fn drop(&mut self) {
        drop(self.0.take());
        let _ = js_sys::eval("if (window.__realFetch) { window.fetch = window.__realFetch; delete window.__realFetch }");
    }
}

fn click(container: &web_sys::Element, selector: &str) {
    let el = container.query_selector(selector).unwrap().expect(selector);
    wasm_bindgen::JsCast::unchecked_into::<web_sys::HtmlElement>(el).click();
}

fn unlocks() -> usize {
    calls().iter().filter(|c| c.contains("/unlock")).count()
}

#[wasm_bindgen_test]
async fn a_double_click_on_the_door_never_lands_on_yes() {
    let _one_at_a_time = serial().await;
    fake_backend();
    let (container, _guard) = mount_screen();
    until_focused().await;
    // The pointer's two clicks: the door, then where Yes has just appeared.
    click(&container, "[data-nav='lock.ytterdorr']");
    settle().await;
    click(&container, "[data-testid=ha-unlock-yes]");
    settle().await;
    assert_eq!(unlocks(), 0, "{:?}", calls());
    assert!(container.query_selector("[data-testid=ha-unlock-confirm]").unwrap().is_some(), "the question stays up");
    // Select on Yes is held off the same way.
    press(Direction::Right);
    press(Direction::Select);
    settle().await;
    assert_eq!(unlocks(), 0);
    // A deliberate yes, later, unlocks.
    past_yes_guard().await;
    click(&container, "[data-testid=ha-unlock-yes]");
    settle().await;
    let unlock: Vec<_> = calls().into_iter().filter(|c| c.contains("/unlock")).collect();
    assert_eq!(unlock, vec![r#"POST http://127.0.0.1:1/home/devices/lock.ytterdorr/unlock {"confirmed":true}"#]);
    container.remove();
}

#[wasm_bindgen_test]
async fn yes_rechecks_the_door_and_odd_locks_cannot_be_pressed() {
    let _one_at_a_time = serial().await;
    fake_backend();
    let (container, _guard) = mount_screen();
    until_focused().await;
    click(&container, "[data-nav='lock.ytterdorr']");
    settle().await;
    // Meanwhile the door jams; the next refresh (every 5 s) brings it in.
    js_sys::eval("window.__home.house[0].state = 'jammed'; window.__home.house[0].on = null;").unwrap();
    gloo_timers::future::TimeoutFuture::new(5_300).await;
    click(&container, "[data-testid=ha-unlock-yes]");
    settle().await;
    assert_eq!(unlocks(), 0, "a door no longer locked is not unlocked: {:?}", calls());
    assert!(container.query_selector("[data-testid=ha-unlock-confirm]").unwrap().is_none());
    let door = container.query_selector("[data-nav='lock.ytterdorr']").unwrap().unwrap();
    assert!(door.has_attribute("disabled"), "a jammed lock can't be pressed");
    container.remove();
}

#[wasm_bindgen_test]
async fn the_focused_tile_is_brought_on_screen() {
    let _one_at_a_time = serial().await;
    fake_backend();
    // Many rooms of wide tiles in a short screen, so both scrollers must move.
    js_sys::eval(
        r#"const lamp = (r, i) => ({id: `light.${r}_${i}`, name: `L${i}`, kind: 'light', on: false, level: 0,
                                    reachable: true, group: false, state: 'off'});
           window.__home.rooms = [...Array(6).keys()].map(r => ({id: `r${r}`, name: `Rum ${r}`,
               devices: [...Array(8).keys()].map(i => lamp(r, i))}));"#,
    )
    .unwrap();
    let style = gloo_utils::document().create_element("style").unwrap();
    style.set_text_content(Some(
        ".ha-screen { position: fixed; top: 0; left: 0; width: 600px; height: 300px; overflow: auto; }
         .ha-tiles { display: flex; overflow-x: auto; gap: 10px; }
         .ha-tile { flex: 0 0 200px; height: 120px; }",
    ));
    gloo_utils::head().append_child(&style).unwrap();
    let (container, _guard) = mount_screen();
    until_focused().await;
    for _ in 0..5 {
        press(Direction::Down);
    }
    for _ in 0..5 {
        press(Direction::Right);
    }
    gloo_timers::future::TimeoutFuture::new(1_200).await;
    let tile = gloo_utils::document().active_element().unwrap();
    assert_eq!(tile.get_attribute("data-nav").as_deref(), Some("light.3_5"));
    let screen = container.query_selector(".ha-screen").unwrap().unwrap();
    let row = tile.closest(".ha-row").unwrap().unwrap();
    let track = tile.closest(".ha-tiles").unwrap().unwrap();
    let (s, r) = (screen.get_bounding_client_rect(), row.get_bounding_client_rect());
    assert!(screen.scroll_top() > 0);
    // The whole row, heading and room for the focus glow included, not just
    // the tile edge the browser's own focus scroll settles for.
    assert!(r.top() >= s.top() + 30.0 && r.bottom() <= s.bottom() - 30.0, "row {}..{} in screen {}..{}", r.top(), r.bottom(), s.top(), s.bottom());
    let (t, k) = (tile.get_bounding_client_rect(), track.get_bounding_client_rect());
    assert!(track.scroll_left() > 0);
    assert!(t.left() >= k.left() + 30.0 && t.right() <= k.right() - 30.0, "tile {}..{} in track {}..{}", t.left(), t.right(), k.left(), k.right());

    // The browser scrolls a focused tile into view on its own, but not its
    // row's heading. Leave the tile showing with the heading cut off at the
    // top, then move along the row: the whole row comes back.
    let heading = row.query_selector(".ha-heading").unwrap().unwrap();
    let cut = heading.get_bounding_client_rect().bottom() - s.top() + 2.0;
    screen.set_scroll_top(screen.scroll_top() + cut as i32);
    gloo_timers::future::TimeoutFuture::new(100).await;
    assert!(heading.get_bounding_client_rect().top() < s.top(), "heading is cut off before the move");
    press(Direction::Left);
    gloo_timers::future::TimeoutFuture::new(1_200).await;
    let r = row.get_bounding_client_rect();
    assert!(r.top() >= s.top() + 30.0, "row top {} back below screen top {}", r.top(), s.top());
    style.remove();
    container.remove();
}

thread_local! {
    static MOUNTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// wasm-bindgen-test runs async tests concurrently, but these share the page,
/// its fetch and the one screen on show; each waits for the last to finish.
async fn serial() -> impl Drop {
    while MOUNTED.with(|m| m.replace(true)) {
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            MOUNTED.with(|m| m.set(false));
        }
    }
    Release
}

/// Wait for the first render to land focus on a tile, however busy the machine.
async fn until_focused() {
    for _ in 0..100 {
        if focused_nav().is_some() {
            return;
        }
        gloo_timers::future::TimeoutFuture::new(20).await;
    }
    panic!("the screen never took focus");
}

#[wasm_bindgen_test]
async fn a_refresh_waits_for_the_last_one_to_answer() {
    let _one_at_a_time = serial().await;
    // A Home Assistant that never answers: refreshes must not pile up behind
    // the first request (and answer out of order when it comes back).
    js_sys::eval(
        "window.__realFetch = window.fetch; window.__calls = [];
         window.fetch = (input) => { window.__calls.push('GET ' + (typeof input === 'string' ? input : input.url)); return new Promise(() => {}); };",
    )
    .unwrap();
    let (container, _guard) = mount_screen();
    gloo_timers::future::TimeoutFuture::new(REFRESH_MS as u32 + 700).await;
    let homes = calls().iter().filter(|c| c.ends_with("/home")).count();
    assert_eq!(homes, 1, "{:?}", calls());
    container.remove();
}
