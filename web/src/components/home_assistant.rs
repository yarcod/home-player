//! The Home screen: moods, the house and each room, as rows of tiles the
//! remote walks like the homescreen. Up and Down move between rows, Left and
//! Right along one; the evening-lights chip sits above the first row.
//!
//! The screen owns two small layers over its rows: a brightness panel (a long
//! press of Select on a light) and the unlock confirm, which opens with No
//! focused so a stray press never opens the door. `lib.rs` hands every key to
//! [`press`] while the screen is up, and Back to it before closing the screen.

use crate::api::{self, EveningStatus, HomeDevice, HomeStatus};
use crate::dom_nav;
use crate::i18n::{self, t};
use crate::nav::Direction;
use leptos::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, MouseEvent};

/// The screen's rows, for remote navigation.
pub const HA_SCOPE: &str = ".ha-rows";
/// The unlock confirm's two buttons.
const CONFIRM_SCOPE: &str = ".ha-confirm";
/// The key `dom_nav` remembers this screen's focus under.
const NAV_KEY: &str = "home-assistant";
/// How often an open screen re-reads states, so a light switched from a phone
/// shows here too.
pub const REFRESH_MS: u64 = 5_000;
/// How long a mood's tile says "Done" after it ran.
const DONE_MS: u64 = 2_000;
/// How long Yes ignores presses after the unlock confirm opens. An air-mouse
/// double click on the door lands its second click where Yes appears.
pub const YES_GUARD_MS: f64 = 600.0;
/// Room left around a revealed tile, in px, for its focus scale and glow.
const REVEAL_MARGIN_PX: f64 = 40.0;

/// The path of a mood's glyph, for a 24x24 box filled with currentColor so it
/// inverts with the tile. Unknown keys get the generic sparkle.
pub fn mood_glyph(key: &str) -> &'static str {
    match key {
        // Clapperboard: slate bar over a body.
        "film" => "M3.2 4.6l15.4-1.6.5 3.2L3.7 7.8zM4 9h16v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1z",
        "pause" => "M6.5 4h4v16h-4zM13.5 4h4v16h-4z",
        // Candle: flame over a stub.
        "cozy" => "M12 2c2.5 3 4 4.8 4 7a4 4 0 0 1-8 0c0-2.2 1.5-4 4-7zM8 15h8v6a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1z",
        // Sun: disc and eight rays.
        "bright" => "M12 8a4 4 0 1 1 0 8 4 4 0 0 1 0-8zM11 1.5h2v3h-2zM11 19.5h2v3h-2zM1.5 11h3v2h-3zM19.5 11h3v2h-3zM4.2 5.6l1.4-1.4 2.1 2.1-1.4 1.4zM16.3 6.3l2.1-2.1 1.4 1.4-2.1 2.1zM4.2 18.4l2.1-2.1 1.4 1.4-2.1 2.1zM16.3 17.7l1.4-1.4 2.1 2.1-1.4 1.4z",
        "night" => "M12.3 3a9 9 0 1 0 8.7 11.4A7.5 7.5 0 0 1 12.3 3z",
        _ => "M12 2l2.4 7.6L22 12l-7.6 2.4L12 22l-2.4-7.6L2 12l7.6-2.4z",
    }
}

/// A light's next level in 10 % steps, clamped to 0..=100. `level` is what
/// [`current_level`] gives; None counts as 0, so Right from a dark light comes
/// up at 10 %.
pub fn level_step(level: Option<u8>, up: bool) -> u8 {
    let at = level.unwrap_or(0).min(100);
    if up {
        (at + 10).min(100)
    } else {
        at.saturating_sub(10)
    }
}

/// The level a light is at as far as stepping and its bar go: 0 while off,
/// and full when on without a reported level (a light that only switches).
pub fn current_level(d: &HomeDevice) -> Option<u8> {
    match d.on {
        Some(true) => Some(d.level.unwrap_or(100).min(100)),
        _ => Some(0),
    }
}

/// What a press on a lock does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockPress {
    LockNow,
    AskUnlock,
    Nothing,
}

/// Locking is always safe, so it happens at once; unlocking asks first. A
/// jammed or unavailable lock is left alone rather than guessed at.
pub fn lock_press(d: &HomeDevice) -> LockPress {
    match d.state.as_str() {
        "unlocked" => LockPress::LockNow,
        "locked" => LockPress::AskUnlock,
        _ => LockPress::Nothing,
    }
}

/// The line under a tile's name.
pub fn device_label(d: &HomeDevice) -> String {
    if !d.reachable {
        return t::home_ha_unreachable();
    }
    if d.kind == "lock" {
        return match d.state.as_str() {
            "locked" => t::home_ha_locked(),
            "unlocked" => t::home_ha_unlocked(),
            other => other.to_string(),
        };
    }
    match (d.on, d.level) {
        (Some(true), Some(level)) => t::home_ha_on_brightness(i18n::format_percent(level as f64)),
        (Some(true), None) => t::home_ha_on(),
        (Some(false), _) => t::home_ha_off(),
        (None, _) => d.state.clone(),
    }
}

/// The evening-lights chip: "Follows the film after 19 · On". The hour is
/// the window's start, which is what the household thinks of it as.
pub fn following_chip(e: &EveningStatus) -> String {
    let hour = e.start.split(':').next().unwrap_or(&e.start).to_string();
    if e.following {
        t::home_ha_following_on(hour)
    } else {
        t::home_ha_following_off(hour)
    }
}

/// Where to go from `at` (row, column) given how many pressable tiles each row
/// has. Up and Down keep the column where the next row reaches it, else land
/// on its last tile, and skip rows with nothing to press. None at an edge, so
/// the caller can hand the press on: Left off a row's start opens the rail.
pub fn row_step(rows: &[usize], at: (usize, usize), dir: Direction) -> Option<(usize, usize)> {
    let (row, col) = at;
    let land = |r: usize| (r, col.min(rows[r] - 1));
    match dir {
        Direction::Left if col > 0 => Some((row, col - 1)),
        Direction::Right if col + 1 < rows.get(row).copied().unwrap_or(0) => Some((row, col + 1)),
        Direction::Up => (0..row).rev().find(|&r| rows[r] > 0).map(land),
        Direction::Down => (row + 1..rows.len()).find(|&r| rows[r] > 0).map(land),
        _ => None,
    }
}

#[derive(Clone, PartialEq)]
enum Load {
    Loading,
    Ready(HomeStatus),
    Failed,
}

/// The open screen's state, for `press` to reach from the app's key handler.
#[derive(Clone, Copy)]
struct Handle {
    load: RwSignal<Load>,
    /// The light whose brightness panel is open.
    panel: RwSignal<Option<String>>,
    /// The lock waiting on a yes.
    confirm: RwSignal<Option<String>>,
    /// When the confirm opened (ms since the epoch), for Yes's guard.
    confirm_at: StoredValue<f64>,
    base: StoredValue<String>,
}

thread_local! {
    static ON_SCREEN: Cell<Option<Handle>> = const { Cell::new(None) };
}

fn devices(status: &HomeStatus) -> impl Iterator<Item = &HomeDevice> {
    status.house.iter().chain(status.rooms.iter().flat_map(|r| r.devices.iter()))
}

fn find_device(load: RwSignal<Load>, id: &str) -> Option<HomeDevice> {
    load.with_untracked(|l| match l {
        Load::Ready(s) => devices(s).find(|d| d.id == id).cloned(),
        _ => None,
    })
}

/// Change the shown status. The rows re-render, so focus that was on a tile is
/// put back on the same one afterwards.
fn update_status(load: RwSignal<Load>, f: impl FnOnce(&mut HomeStatus)) {
    let had_focus = dom_nav::has_focus(HA_SCOPE);
    load.update(|l| {
        if let Load::Ready(s) = l {
            f(s)
        }
    });
    if had_focus {
        dom_nav::after_render(|| dom_nav::enter(HA_SCOPE, NAV_KEY));
    }
}

/// Swap in a device's fresh state wherever it shows (the house row and a room
/// can hold the same one).
fn replace_device(load: RwSignal<Load>, fresh: HomeDevice) {
    update_status(load, |s| {
        let all = s.house.iter_mut().chain(s.rooms.iter_mut().flat_map(|r| r.devices.iter_mut()));
        for slot in all.filter(|d| d.id == fresh.id) {
            *slot = fresh.clone();
        }
    });
}

fn focus_tile(id: &str) {
    dom_nav::enter_at(HA_SCOPE, &format!("[data-nav=\"{id}\"]"));
}

fn set_level(h: Handle, id: String, pct: u8) {
    // Shown at once, so presses in a row each step from the last, not from
    // whatever Home Assistant has answered so far.
    update_status(h.load, |s| {
        let all = s.house.iter_mut().chain(s.rooms.iter_mut().flat_map(|r| r.devices.iter_mut()));
        for d in all.filter(|d| d.id == id) {
            d.level = Some(pct);
            d.on = Some(pct > 0);
        }
    });
    let base = h.base.get_value();
    spawn_local(async move {
        match api::set_device_level(&base, &id, pct).await {
            Ok(fresh) => replace_device(h.load, fresh),
            Err(e) => leptos::logging::warn!("home: {e}"),
        }
    });
}

fn open_confirm(h: Handle, id: String) {
    h.confirm_at.set_value(js_sys::Date::now());
    h.confirm.set(Some(id));
    dom_nav::release(HA_SCOPE);
    // No first: Select straight after the press that asked must not unlock.
    dom_nav::after_render(|| dom_nav::enter_at(CONFIRM_SCOPE, "[data-nav=no]"));
}

fn close_confirm(h: Handle) {
    if let Some(id) = h.confirm.get_untracked() {
        h.confirm.set(None);
        dom_nav::after_render(move || focus_tile(&id));
    }
}

/// Yes on the unlock confirm, by key or pointer. Too soon after it opened is
/// the tail of a double click and is ignored; a door no longer locked (someone
/// opened it meanwhile, or it jammed) closes the question without unlocking.
fn confirm_yes(h: Handle) {
    if js_sys::Date::now() - h.confirm_at.get_value() < YES_GUARD_MS {
        return;
    }
    let Some(id) = h.confirm.get_untracked() else { return };
    let still_locked = find_device(h.load, &id).is_some_and(|d| d.reachable && lock_press(&d) == LockPress::AskUnlock);
    close_confirm(h);
    if !still_locked {
        return;
    }
    let base = h.base.get_value();
    spawn_local(async move {
        match api::unlock_device(&base, &id).await {
            Ok(fresh) => replace_device(h.load, fresh),
            Err(e) => leptos::logging::warn!("home: {e}"),
        }
    });
}

/// Scroll the focused tile's row fully into view on the page, and the tile
/// into view along its row. Done by hand on each scroller rather than with
/// `scrollIntoView`, whose smooth scrolls cancel each other when two run.
fn reveal(tile: &web_sys::Element) {
    let smooth = |el: &web_sys::Element, left: f64, top: f64| {
        let opts = web_sys::ScrollToOptions::new();
        opts.set_behavior(web_sys::ScrollBehavior::Smooth);
        opts.set_left(left);
        opts.set_top(top);
        el.scroll_by_with_scroll_to_options(&opts);
    };
    // How far `inner` must move to sit inside `outer`, keeping its start in
    // view when it can't fit.
    let shift = |start: f64, end: f64, lo: f64, hi: f64| {
        if start < lo {
            start - lo
        } else if end > hi {
            (end - hi).min(start - lo)
        } else {
            0.0
        }
    };
    let m = REVEAL_MARGIN_PX;
    if let (Some(row), Ok(Some(page))) = (tile.closest(".ha-row").ok().flatten(), tile.closest(".ha-screen")) {
        let (r, p) = (row.get_bounding_client_rect(), page.get_bounding_client_rect());
        let dy = shift(r.top(), r.bottom(), p.top() + m, p.bottom() - m);
        if dy != 0.0 {
            smooth(&page, 0.0, dy);
        }
    }
    if let Ok(Some(track)) = tile.closest(".ha-tiles") {
        let (t, k) = (tile.get_bounding_client_rect(), track.get_bounding_client_rect());
        let dx = shift(t.left(), t.right(), k.left() + m, k.right() - m);
        if dx != 0.0 {
            smooth(&track, dx, 0.0);
        }
    }
}

fn press_device(h: Handle, d: &HomeDevice) {
    let base = h.base.get_value();
    let id = d.id.clone();
    match d.kind.as_str() {
        "lock" => match lock_press(d) {
            LockPress::LockNow => spawn_local(async move {
                match api::lock_device(&base, &id).await {
                    Ok(fresh) => replace_device(h.load, fresh),
                    Err(e) => leptos::logging::warn!("home: {e}"),
                }
            }),
            LockPress::AskUnlock => open_confirm(h, id),
            LockPress::Nothing => {}
        },
        "light" | "switch" | "media" => spawn_local(async move {
            match api::activate_device(&base, &id).await {
                Ok(fresh) => replace_device(h.load, fresh),
                Err(e) => leptos::logging::warn!("home: {e}"),
            }
        }),
        _ => {}
    }
}

/// Move along the rows. False when the press went off an edge.
fn step_rows(dir: Direction) -> bool {
    let document = gloo_utils::document();
    let Ok(row_list) = document.query_selector_all(&format!("{HA_SCOPE} .ha-row")) else { return false };
    let rows: Vec<Vec<HtmlElement>> = (0..row_list.length())
        .filter_map(|i| row_list.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|row| {
            let Ok(list) = row.query_selector_all("[data-nav]:not([disabled])") else { return Vec::new() };
            (0..list.length())
                .filter_map(|i| list.item(i))
                .filter_map(|n| n.dyn_into::<HtmlElement>().ok())
                .collect()
        })
        .collect();
    let active = document.active_element();
    let at = rows.iter().enumerate().find_map(|(r, tiles)| {
        tiles.iter().position(|el| Some(el.as_ref()) == active.as_ref()).map(|c| (r, c))
    });
    let Some(at) = at else {
        // Focus was elsewhere (on the rail, or lost to a pointer): pick up where we were.
        dom_nav::enter(HA_SCOPE, NAV_KEY);
        return dom_nav::has_focus(HA_SCOPE);
    };
    let counts: Vec<usize> = rows.iter().map(Vec::len).collect();
    match row_step(&counts, at, dir) {
        Some((r, c)) => {
            dom_nav::focus(&rows[r][c]);
            true
        }
        None => false,
    }
}

/// A key while the Home screen is up. True when the screen used it; false
/// hands it back (Back closes the screen, Left off a row opens the rail).
pub fn press(dir: Direction) -> bool {
    let Some(h) = ON_SCREEN.get() else { return false };
    let Some(confirm) = h.confirm.try_get_untracked() else { return false };
    if confirm.is_some() {
        match dir {
            Direction::Left | Direction::Right => dom_nav::step(CONFIRM_SCOPE, dir),
            Direction::Select => {
                if !dom_nav::activate(CONFIRM_SCOPE) {
                    // A pointer moved focus off; come back to No, never Yes.
                    dom_nav::enter_at(CONFIRM_SCOPE, "[data-nav=no]");
                }
            }
            Direction::Back | Direction::Menu => close_confirm(h),
            _ => {}
        }
        return true;
    }
    if let Some(id) = h.panel.get_untracked() {
        match dir {
            Direction::Left | Direction::Right => {
                let level = find_device(h.load, &id).and_then(|d| current_level(&d));
                set_level(h, id, level_step(level, dir == Direction::Right));
            }
            Direction::Back | Direction::Select | Direction::Menu => h.panel.set(None),
            _ => {}
        }
        return true;
    }
    match dir {
        Direction::Select => {
            if !dom_nav::activate(HA_SCOPE) {
                dom_nav::enter(HA_SCOPE, NAV_KEY);
            }
            true
        }
        // A long press of Select arrives as Menu: on a light, its brightness.
        Direction::Menu => {
            let focused = gloo_utils::document().active_element();
            let light = focused
                .filter(|el| el.get_attribute("data-kind").as_deref() == Some("light"))
                .and_then(|el| el.get_attribute("data-nav"));
            if let Some(id) = light {
                h.panel.set(Some(id));
            }
            true
        }
        Direction::Up | Direction::Down | Direction::Left | Direction::Right => step_rows(dir),
        _ => false,
    }
}

/// Where along `bar` a click landed, in percent.
fn clicked_pct(ev: &MouseEvent) -> Option<u8> {
    let bar = ev.current_target()?.dyn_into::<web_sys::Element>().ok()?;
    let rect = bar.get_bounding_client_rect();
    if rect.width() <= 0.0 {
        return None;
    }
    let pct = (ev.client_x() as f64 - rect.left()) / rect.width() * 100.0;
    Some(pct.round().clamp(0.0, 100.0) as u8)
}

fn device_tile(h: Handle, d: HomeDevice) -> impl IntoView {
    // Closures, so a change of language reaches the tiles at once.
    let (group, plain) = (d.group, d.name.clone());
    let name = move || if group { t::home_ha_all_lights() } else { plain.clone() };
    let labelled = d.clone();
    let label = move || device_label(&labelled);
    let is_light = d.kind == "light";
    let shown_level = current_level(&d).unwrap_or(0);
    // A lock in an odd state ("jammed") has nothing safe to do, so it can't be pressed.
    let pressable = d.reachable && !(d.kind == "lock" && lock_press(&d) == LockPress::Nothing);
    let reachable = d.reachable;
    let id = d.id.clone();
    let bar_id = d.id.clone();
    let pressed = d.clone();
    view! {
        <button class="ha-tile" data-nav=d.id.clone() data-kind=d.kind.clone()
                data-testid=format!("ha-{}", d.id)
                class:on=d.on == Some(true) class:group=d.group
                disabled=!pressable
                on:click=move |_| press_device(h, &pressed)>
            <span class="ha-name">{name}</span>
            <span class="ha-state">{label}</span>
            {is_light.then(|| view! {
                // The pointer can set a level straight from the bar.
                <span class="ha-bar" data-testid=format!("ha-bar-{id}")
                      on:click=move |ev: MouseEvent| {
                          ev.stop_propagation();
                          if !reachable {
                              return;
                          }
                          if let Some(pct) = clicked_pct(&ev) {
                              set_level(h, bar_id.clone(), pct);
                          }
                      }>
                    <span class="ha-bar-fill" style=format!("width: {shown_level}%")></span>
                </span>
            })}
        </button>
    }
}

fn row(title: impl Fn() -> String + 'static, tiles: View) -> impl IntoView {
    view! {
        <div class="ha-row">
            <h2 class="ha-heading">{move || title()}</h2>
            <div class="ha-tiles">{tiles}</div>
        </div>
    }
}

fn rows_view(h: Handle, status: HomeStatus, done: RwSignal<Option<String>>) -> View {
    let chip = status.evening.clone().map(|e| {
        let next = !e.following;
        view! {
            <div class="ha-row ha-chip-row">
                <button class="ha-chip" class:on=e.following data-nav="following" data-testid="ha-following"
                        on:click=move |_| {
                            let base = h.base.get_value();
                            spawn_local(async move {
                                match api::set_following(&base, next).await {
                                    Ok(fresh) => update_status(h.load, |s| s.evening = Some(fresh)),
                                    Err(e) => leptos::logging::warn!("home: {e}"),
                                }
                            });
                        }>
                    {move || following_chip(&e)}
                </button>
            </div>
        }
    });
    let moods = (!status.moods.is_empty()).then(|| {
        let tiles = status.moods.iter().enumerate().map(|(i, m)| {
            let id = m.id.clone();
            let shown = m.id.clone();
            view! {
                <button class="ha-tile ha-mood" data-nav=format!("mood:{}", m.id)
                        data-testid=format!("ha-mood-{}", m.id) data-primary=(i == 0).then_some("")
                        on:click=move |_| {
                            let (base, id) = (h.base.get_value(), id.clone());
                            spawn_local(async move {
                                match api::run_mood(&base, &id).await {
                                    Ok(()) => {
                                        done.set(Some(id.clone()));
                                        set_timeout(
                                            move || {
                                                if done.try_get_untracked().flatten().as_deref() == Some(id.as_str()) {
                                                    done.set(None);
                                                }
                                            },
                                            std::time::Duration::from_millis(DONE_MS),
                                        );
                                    }
                                    Err(e) => leptos::logging::warn!("home: {e}"),
                                }
                            });
                        }>
                    <svg class="ha-glyph" viewBox="0 0 24 24" fill="currentColor"><path d=mood_glyph(&m.icon)/></svg>
                    <span class="ha-name">{m.name.clone()}</span>
                    <span class="ha-state">
                        {move || (done.get().as_deref() == Some(shown.as_str())).then(t::home_ha_done)}
                    </span>
                </button>
            }
        });
        row(t::home_ha_moods, tiles.collect_view())
    });
    let house = (!status.house.is_empty()).then(|| {
        row(t::home_ha_house, status.house.iter().cloned().map(|d| device_tile(h, d)).collect_view())
    });
    let rooms = status
        .rooms
        .into_iter()
        .filter(|r| !r.devices.is_empty())
        .map(|r| {
            let name = r.name.clone();
            row(move || name.clone(), r.devices.into_iter().map(|d| device_tile(h, d)).collect_view())
        })
        .collect_view();
    view! { <div class="ha-rows">{chip}{moods}{house}{rooms}</div> }.into_view()
}

#[component]
pub fn HomeAssistantScreen(base: String) -> impl IntoView {
    let h = Handle {
        load: create_rw_signal(Load::Loading),
        panel: create_rw_signal(None),
        confirm: create_rw_signal(None),
        confirm_at: store_value(0.0),
        base: store_value(base),
    };
    let load = h.load;
    let done = create_rw_signal(None::<String>);
    ON_SCREEN.set(Some(h));
    // Only the screen on show refreshes; one left behind (or replaced by a
    // newer mount) must not pull focus onto the new one's tiles.
    let current = move || ON_SCREEN.get().is_some_and(|c| c.load == load);
    on_cleanup(move || {
        if current() {
            ON_SCREEN.set(None);
        }
    });

    // One read at a time: with Home Assistant slow or gone, a refresh every
    // few seconds would pile up requests that then answer out of order.
    let in_flight = store_value(false);
    let fetch = move || {
        if in_flight.get_value() {
            return;
        }
        in_flight.set_value(true);
        let base = h.base.get_value();
        spawn_local(async move {
            let answer = api::fetch_home(&base).await;
            // The screen may be gone, taking the stored flag with it.
            let _ = in_flight.try_set_value(false);
            let next = match answer {
                Ok(status) => Load::Ready(status),
                Err(e) => {
                    leptos::logging::warn!("home: {e}");
                    Load::Failed
                }
            };
            if !current() {
                return;
            }
            let first = load.get_untracked() == Load::Loading;
            // Unchanged states leave the rows alone, so nothing flickers.
            if load.with_untracked(|l| *l == next) {
                return;
            }
            let had_focus = dom_nav::has_focus(HA_SCOPE);
            load.set(next);
            if first || had_focus {
                dom_nav::after_render(|| dom_nav::enter(HA_SCOPE, NAV_KEY));
            }
        });
    };
    fetch();
    if let Ok(handle) = set_interval_with_handle(
        move || {
            if current() {
                fetch()
            }
        },
        std::time::Duration::from_millis(REFRESH_MS),
    ) {
        on_cleanup(move || handle.clear());
    }

    let panel = move || {
        let id = h.panel.get()?;
        let d = load.with(|l| match l {
            Load::Ready(s) => devices(s).find(|d| d.id == id).cloned(),
            _ => None,
        })?;
        let level = current_level(&d).unwrap_or(0);
        let name = if d.group { t::home_ha_all_lights() } else { d.name.clone() };
        let bar_id = d.id.clone();
        // The veil keeps a pointer off the tiles behind; a click on it closes.
        Some(view! {
            <div class="ha-panel-veil" data-testid="ha-brightness-veil" on:click=move |_| h.panel.set(None)>
                <div class="ha-panel" data-testid="ha-brightness" on:click=|ev: MouseEvent| ev.stop_propagation()>
                    <p class="ha-panel-title">{name} " · " {t::home_ha_brightness()}</p>
                    <div class="ha-panel-bar" on:click=move |ev: MouseEvent| {
                        if let Some(pct) = clicked_pct(&ev) {
                            set_level(h, bar_id.clone(), pct);
                        }
                    }>
                        <span class="ha-bar-fill" style=format!("width: {level}%")></span>
                    </div>
                    <p class="ha-panel-level">{i18n::format_percent(level as f64)}</p>
                </div>
            </div>
        })
    };

    let confirm = move || {
        h.confirm.get()?;
        Some(view! {
            <div class="ha-confirm-veil">
                <div class="ha-confirm" role="dialog" data-testid="ha-unlock-confirm">
                    <p class="ha-confirm-ask">{t::home_ha_unlock_ask()}</p>
                    <div class="ha-confirm-buttons">
                        <button class="ha-confirm-button" data-nav="no" data-testid="ha-unlock-no"
                                on:click=move |_| close_confirm(h)>
                            {t::home_ha_no()}
                        </button>
                        <button class="ha-confirm-button" data-nav="yes" data-testid="ha-unlock-yes"
                                on:click=move |_| confirm_yes(h)>
                            {t::home_ha_yes()}
                        </button>
                    </div>
                </div>
            </div>
        })
    };

    view! {
        // Every way focus reaches a tile (keys, a refresh, a layer closing)
        // ends here, so the tile is always brought fully on screen.
        <section class="ha-screen" data-testid="home-assistant"
                 on:focusin=move |ev: web_sys::FocusEvent| {
                     let tile = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok());
                     if let Some(tile) = tile.filter(|t| t.closest(HA_SCOPE).ok().flatten().is_some()) {
                         reveal(&tile);
                     }
                 }>
            <h1 class="browse-title">{move || t::home_ha_title()}</h1>
            {move || match load.get() {
                Load::Loading => view! { <p class="ha-note">{move || t::home_ha_loading()}</p> }.into_view(),
                Load::Failed => view! { <p class="ha-note">{move || t::home_ha_failed()}</p> }.into_view(),
                Load::Ready(status) if !status.configured => view! {
                    <p class="ha-note">{move || i18n::with_code(t::home_ha_unconfigured("home_assistant"), "home_assistant")}</p>
                }.into_view(),
                Load::Ready(status) if status.moods.is_empty() && status.house.is_empty()
                    && status.rooms.iter().all(|r| r.devices.is_empty()) => view! {
                    <p class="ha-note">{move || i18n::with_code(t::home_ha_empty("home_assistant.floor"), "home_assistant.floor")}</p>
                }.into_view(),
                Load::Ready(status) => rows_view(h, status, done),
            }}
            {panel}
            {confirm}
        </section>
    }
}
