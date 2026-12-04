//! The Home screen's pure helpers: what a tile says and what a press does.

use home_player_web::api::{EveningStatus, HomeDevice};
use home_player_web::components::home_assistant::{
    device_label, following_chip, level_step, lock_press, row_step, LockPress,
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

use home_player_web::components::home_assistant::{press, HomeAssistantScreen};

const HOME_JSON: &str = r#"{"configured": true,
  "moods": [{"id": "film", "name": "Film"}, {"id": "mys", "name": "Mys"}],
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
    set_language("sv");
    fake_backend();
    let container = gloo_utils::document().create_element("div").unwrap();
    gloo_utils::body().append_child(&container).unwrap();
    let el: web_sys::HtmlElement = wasm_bindgen::JsCast::unchecked_into(container.clone());
    let handle = leptos::mount_to(el, || {
        leptos::view! { <HomeAssistantScreen base="http://127.0.0.1:1".to_string() /> }
    });
    settle().await;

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

    drop(handle);
    container.remove();
    js_sys::eval("window.fetch = window.__realFetch; delete window.__realFetch").unwrap();
}
