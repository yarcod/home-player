//! The search screen: a field, what is here ("Hemma"), and what could be
//! wished for ("Kan önskas").
//!
//! Typing searches after a pause (see `search_state`); each new query aborts
//! the one in flight, and a late answer is dropped by its id. Focus stays in
//! the field while typing; Down goes into the results. Results re-render only
//! when their ids change, so nothing jumps under the focused card.
//!
//! The app's one key handler reaches the open screen through `press`, as it
//! does the Home Assistant screen.

use crate::api::{self, WishResults};
use crate::components::cards::Card;
use crate::config::Capability;
use crate::i18n::t;
use crate::model::{CardStyle, Item};
use crate::nav::Direction;
use crate::components::wish_details::{self, WishDetails};
use crate::search_state::{same_cards, same_ids, BackOutcome, Query, SearchState};
use leptos::leptos_dom::helpers::{set_timeout_with_handle, TimeoutHandle};
use leptos::*;
use std::cell::Cell;
use std::time::Duration;
use wasm_bindgen::JsCast;
use web_sys::{AbortController, HtmlElement, HtmlInputElement};

pub const SCOPE: &str = ".search-screen";
const FIELD: &str = ".search-screen .search-field";

/// Where the remote's microphone is. Voice drives it (Task 13); the screen
/// only shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceStatus {
    Idle,
    Listening,
    Transcribing,
    Unavailable,
}

/// The open screen's state, for `press` and friends to reach.
#[derive(Clone, Copy)]
struct Handle {
    state: StoredValue<SearchState>,
    text: RwSignal<String>,
    local: RwSignal<Vec<Item>>,
    wishes: RwSignal<Vec<Item>>,
    unavailable: RwSignal<bool>,
    nothing: RwSignal<bool>,
    focused: RwSignal<Option<String>>,
    /// The wish whose details are open over the results.
    wish: RwSignal<Option<Item>>,
    timer: StoredValue<Option<TimeoutHandle>>,
    inflight: StoredValue<Option<AbortController>>,
    base: StoredValue<String>,
    caps: StoredValue<Vec<Capability>>,
    on_close: Callback<()>,
}

thread_local! {
    static ON_SCREEN: Cell<Option<Handle>> = const { Cell::new(None) };
}

fn now() -> f64 {
    js_sys::Date::now()
}

/// Bring the signals in line with the state, touching the result lists only
/// when what they hold has changed.
fn sync(h: Handle) {
    let (text, local, wishes, unavailable, nothing) = h.state.with_value(|s| {
        (s.text().to_string(), s.local().to_vec(), s.wishes().to_vec(), s.wishes_unavailable(), s.found_nothing())
    });
    if h.text.get_untracked() != text {
        h.text.set(text);
    }
    if !h.local.with_untracked(|l| same_ids(l, &local)) {
        h.local.set(local);
    }
    if !h.wishes.with_untracked(|w| same_cards(w, &wishes)) {
        h.wishes.set(wishes);
    }
    if h.unavailable.get_untracked() != unavailable {
        h.unavailable.set(unavailable);
    }
    if h.nothing.get_untracked() != nothing {
        h.nothing.set(nothing);
    }
}

fn stop_timer(h: Handle) {
    h.timer.update_value(|t| {
        if let Some(t) = t.take() {
            t.clear();
        }
    });
}

fn abort_inflight(h: Handle) {
    h.inflight.update_value(|c| {
        if let Some(c) = c.take() {
            c.abort();
        }
    });
}

/// Wait out the pause, then fire whatever is due.
fn schedule(h: Handle) {
    stop_timer(h);
    let Some(wait) = h.state.with_value(|s| s.due_in(now())) else { return };
    let timer = set_timeout_with_handle(
        move || {
            if h.state.try_with_value(|_| ()).is_none() {
                return;
            }
            match h.state.try_update_value(|s| s.tick(now())).flatten() {
                Some(q) => fire(h, q),
                None => schedule(h),
            }
        },
        Duration::from_millis(wait.ceil() as u64),
    );
    h.timer.set_value(timer.ok());
}

/// Ask both endpoints for `q`, cancelling whatever was still being asked.
fn fire(h: Handle, q: Query) {
    abort_inflight(h);
    sync(h);
    if q.text.is_empty() {
        return;
    }
    let Ok(controller) = AbortController::new() else { return };
    let signal = controller.signal();
    h.inflight.set_value(Some(controller));
    let (base, caps) = (h.base.get_value(), h.caps.get_value());
    {
        let (base, caps, signal, q) = (base.clone(), caps.clone(), signal.clone(), q.clone());
        spawn_local(async move {
            // A failed local search shows as nothing here, not as an error:
            // the wishes may still answer.
            let items = api::search_local(&base, &q.text, &caps, &signal).await.unwrap_or_default();
            if h.state.try_update_value(|s| s.accept_local(q.id, items)) == Some(true) {
                sync(h);
            }
        });
    }
    spawn_local(async move {
        let answer = api::search_wishes(&base, &q.text, &caps, &signal)
            .await
            .unwrap_or(WishResults { items: Vec::new(), unavailable: true });
        if h.state.try_update_value(|s| s.accept_wishes(q.id, answer.items, answer.unavailable)) == Some(true) {
            sync(h);
        }
    });
}

fn field() -> Option<HtmlInputElement> {
    gloo_utils::document().query_selector(FIELD).ok().flatten().and_then(|e| e.dyn_into().ok())
}

fn focus_field() {
    if let Some(f) = field() {
        let _ = f.focus();
        // The caret at the end, after what was typed to get here.
        let end = f.value().encode_utf16().count() as u32;
        let _ = f.set_selection_range(end, end);
    }
}

/// The field changed under the user's fingers.
fn edited(h: Handle, value: String) {
    let due = h.state.try_update_value(|s| s.type_text(&value, now())).flatten();
    if let Some(q) = due {
        fire(h, q);
    } else {
        sync(h);
        schedule(h);
    }
}

fn back(h: Handle) {
    match h.state.try_update_value(|s| s.back()) {
        Some(BackOutcome::Cleared) => {
            stop_timer(h);
            abort_inflight(h);
            sync(h);
            if let Some(f) = field() {
                f.set_value("");
            }
            focus_field();
        }
        Some(BackOutcome::Close) => h.on_close.call(()),
        None => {}
    }
}

/// The result groups on screen, each a list of its cards.
fn groups() -> Vec<Vec<HtmlElement>> {
    let doc = gloo_utils::document();
    let Ok(list) = doc.query_selector_all(".search-screen .search-group") else { return Vec::new() };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::Element>().ok())
        .map(|g| {
            let Ok(cards) = g.query_selector_all("[data-nav]") else { return Vec::new() };
            (0..cards.length())
                .filter_map(|i| cards.item(i))
                .filter_map(|n| n.dyn_into::<HtmlElement>().ok())
                .collect()
        })
        .filter(|g: &Vec<HtmlElement>| !g.is_empty())
        .collect()
}

/// Where focus is among the results: (group, card).
fn position(groups: &[Vec<HtmlElement>]) -> Option<(usize, usize)> {
    let active = gloo_utils::document().active_element()?;
    groups.iter().enumerate().find_map(|(g, cards)| {
        cards.iter().position(|c| {
            let c: &web_sys::Element = c.as_ref();
            c == &active
        }).map(|i| (g, i))
    })
}

fn in_field() -> bool {
    let active = gloo_utils::document().active_element();
    match (active, field()) {
        (Some(a), Some(f)) => {
            let f: &web_sys::Element = f.as_ref();
            &a == f
        }
        _ => false,
    }
}

/// Close a wish's details, focus back on its card.
fn close_wish(h: Handle) {
    let Some(item) = h.wish.get_untracked() else { return };
    h.wish.set(None);
    // The card may have been redrawn with its new state meanwhile.
    let selector = format!("{SCOPE} [data-nav=\"{}\"]", item.id.replace('"', "\\\""));
    crate::dom_nav::after_render(move || {
        let card = gloo_utils::document().query_selector(&selector).ok().flatten();
        match card.and_then(|c| c.dyn_into::<HtmlElement>().ok()) {
            Some(card) => crate::dom_nav::focus(&card),
            None => focus_field(),
        }
    });
}

/// A wish was sent: its card shows it at once, without waiting for a search.
fn wished(h: Handle, id: &str) {
    h.state.update_value(|s| s.set_wish_state(id, "requested"));
    h.wishes.update(|w| {
        for item in w.iter_mut().filter(|i| i.id == id) {
            crate::search_state::set_wish_state(item, "requested");
        }
    });
}

/// A remote key while search is open. False when no search screen is up.
pub fn press(dir: Direction) -> bool {
    let Some(h) = ON_SCREEN.get() else { return false };
    if h.state.try_with_value(|_| ()).is_none() {
        return false;
    }
    // A wish's details sit over the results and take every key; Back closes
    // them.
    if h.wish.get_untracked().is_some() {
        match dir {
            Direction::Back => close_wish(h),
            d => {
                wish_details::press(d);
            }
        }
        return true;
    }
    let groups = groups();
    let at = position(&groups);
    let focus = |g: usize, i: usize| {
        if let Some(card) = groups.get(g).and_then(|cards| cards.get(i.min(cards.len() - 1))) {
            crate::dom_nav::focus(card);
        }
    };
    match (at, dir) {
        // Back from the results goes up to the field, keeping what was typed;
        // Back in the field clears it, then closes.
        (Some(_), Direction::Back) => focus_field(),
        (None, Direction::Back) => back(h),
        (None, Direction::Down | Direction::Select) if in_field() => focus(0, 0),
        (None, Direction::Up | Direction::Left | Direction::Right) if in_field() => {}
        // Focus is nowhere (after a page over search closed, or a click
        // outside): any move picks it up again.
        (None, Direction::Down) => focus(0, 0),
        (None, Direction::Up | Direction::Left | Direction::Right | Direction::Select) => focus_field(),
        (Some((g, i)), Direction::Left) => focus(g, i.saturating_sub(1)),
        (Some((g, i)), Direction::Right) => focus(g, i + 1),
        (Some((0, _)), Direction::Up) => focus_field(),
        (Some((g, i)), Direction::Up) => focus(g - 1, i),
        (Some((g, i)), Direction::Down) if g + 1 < groups.len() => focus(g + 1, i),
        (Some((g, i)), Direction::Select) => groups[g][i].click(),
        _ => {}
    }
    true
}

/// A character typed while search is open but the field has no focus: back to
/// the field, with it added.
pub fn type_char(c: char) -> bool {
    let Some(h) = ON_SCREEN.get() else { return false };
    let Some(f) = field() else { return false };
    // Typing goes to the field, so the details over it give way.
    h.wish.set(None);
    let mut value = f.value();
    value.push(c);
    f.set_value(&value);
    focus_field();
    edited(h, value);
    true
}

/// What was said into the remote: it fills the field and searches at once.
pub fn voice_text(text: &str) -> bool {
    let Some(h) = ON_SCREEN.get() else { return false };
    stop_timer(h);
    // What was said goes to the field, so the details over it give way.
    h.wish.set(None);
    let Some(q) = h.state.try_update_value(|s| s.set_voice_text(text)) else { return false };
    if let Some(f) = field() {
        f.set_value(text);
    }
    focus_field();
    fire(h, q);
    true
}

// --- voice ---------------------------------------------------------------------

/// How long Search waits for the recording to end by itself (the backend's
/// 8 s cap, and a margin) before it gives up.
const VOICE_WAIT_MS: u32 = 10_000;
/// How long Search waits for what was said once the recording has ended.
const VOICE_STOP_MS: u32 = 8000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Nothing in flight (or the press was settled).
    Idle,
    /// The microphone is open; the input ends when the utterance does.
    Listening,
    /// The recording ended; waiting for the text.
    Transcribing,
}

/// One press of the voice key, from start to what was heard.
#[derive(Clone)]
struct Listen {
    /// Bumped on every press and every cancel; a late answer for an older
    /// press is dropped by it.
    id: u32,
    base: String,
    voice: Option<RwSignal<VoiceStatus>>,
    stage: Stage,
    /// The backend has said the recording started.
    started: bool,
    /// A second press before the start answered: the finish is sent once it
    /// has (a finish that overtook its start would find nothing to end).
    pending_finish: bool,
    /// Something answered or gave up: the rest are ignored.
    settled: bool,
}

thread_local! {
    static LISTEN: std::cell::RefCell<Listen> = std::cell::RefCell::new(Listen {
        id: 0, base: String::new(), voice: None, stage: Stage::Idle, started: false,
        pending_finish: false, settled: true,
    });
    /// A press cancelled before its start answered: the recording it starts
    /// is stopped as soon as it has.
    static ORPHANED: Cell<Option<u32>> = const { Cell::new(None) };
    static VOICE_TIMING: Cell<(u32, u32)> = const { Cell::new((VOICE_WAIT_MS, VOICE_STOP_MS)) };
}

/// Shorter waits, for tests: (wait for the recording to end, wait for the
/// text), in ms.
pub fn set_voice_timing(wait_ms: u32, stop_ms: u32) {
    VOICE_TIMING.set((wait_ms, stop_ms));
}

fn set_voice(status: VoiceStatus) {
    if let Some(v) = LISTEN.with_borrow(|l| l.voice) {
        let _ = v.try_set(status);
    }
}

/// Settle press `id` once; false when it is stale or already settled.
fn settle(id: u32) -> bool {
    LISTEN.with_borrow_mut(|l| {
        let fresh = l.id == id && !l.settled;
        if fresh {
            l.settled = true;
            l.stage = Stage::Idle;
        }
        fresh
    })
}

/// Is press `id` still in `stage`?
fn in_stage(id: u32, stage: Stage) -> bool {
    LISTEN.with_borrow(|l| l.id == id && !l.settled && l.stage == stage)
}

/// Give up on press `id` if it is still in `stage` after `ms`.
fn give_up_after(id: u32, stage: Stage, ms: u32) {
    set_timeout(
        move || {
            if in_stage(id, stage) && settle(id) {
                set_voice(VoiceStatus::Unavailable);
            }
        },
        Duration::from_millis(ms as u64),
    );
}

/// Stop the microphone without waiting to hear what it got.
fn drop_recording(base: String) {
    spawn_local(async move {
        let _ = api::voice_stop(&base).await;
    });
}

/// The voice key was pressed: listen; while listening, end it now; while
/// transcribing, nothing.
pub fn voice_press(base: &str, voice: RwSignal<VoiceStatus>) {
    enum Act {
        Begin(u32),
        Finish(bool),
        Ignore,
    }
    let act = LISTEN.with_borrow_mut(|l| {
        if !l.settled && l.stage == Stage::Transcribing {
            return Act::Ignore;
        }
        if !l.settled && l.stage == Stage::Listening {
            // The running chain carries on to the text once the recording ends.
            if l.started {
                return Act::Finish(true);
            }
            l.pending_finish = true;
            return Act::Finish(false);
        }
        l.id = l.id.wrapping_add(1);
        l.base = base.to_string();
        l.voice = Some(voice);
        l.stage = Stage::Listening;
        l.started = false;
        l.pending_finish = false;
        l.settled = false;
        Act::Begin(l.id)
    });
    let id = match act {
        Act::Ignore | Act::Finish(false) => return,
        Act::Finish(true) => {
            let base = base.to_string();
            spawn_local(async move {
                let _ = api::voice_finish(&base).await;
            });
            return;
        }
        Act::Begin(id) => id,
    };
    voice.set(VoiceStatus::Listening);
    let base = base.to_string();
    spawn_local(async move {
        let started = api::voice_start(&base).await;
        let ok = started.is_ok();
        if ORPHANED.get() == Some(id) {
            ORPHANED.set(None);
            if ok {
                drop_recording(base);
            }
            return;
        }
        if !ok {
            if settle(id) {
                // No voice here at all: the key just opens search, with no
                // complaint. A microphone that failed is another matter.
                let configured = started.as_ref().err().map(String::as_str) != Some(api::VOICE_NOT_CONFIGURED);
                set_voice(if configured { VoiceStatus::Unavailable } else { VoiceStatus::Idle });
            }
            return;
        }
        let finish_now = LISTEN.with_borrow_mut(|l| {
            if l.id != id || l.settled {
                return None;
            }
            l.started = true;
            Some(std::mem::take(&mut l.pending_finish))
        });
        let Some(finish_now) = finish_now else { return };
        let (wait_ms, _) = VOICE_TIMING.get();
        give_up_after(id, Stage::Listening, wait_ms);
        if finish_now {
            let base = base.clone();
            spawn_local(async move {
                let _ = api::voice_finish(&base).await;
            });
        }
        let ended = api::voice_wait(&base).await;
        // Cancelled, given up on, or replaced meanwhile: not ours any more.
        if !in_stage(id, Stage::Listening) {
            return;
        }
        if ended.is_err() {
            if settle(id) {
                set_voice(VoiceStatus::Unavailable);
            }
            return;
        }
        LISTEN.with_borrow_mut(|l| l.stage = Stage::Transcribing);
        set_voice(VoiceStatus::Transcribing);
        let (_, stop_ms) = VOICE_TIMING.get();
        give_up_after(id, Stage::Transcribing, stop_ms);
        let heard = api::voice_stop(&base).await;
        if !settle(id) {
            return;
        }
        match heard {
            Ok(text) => {
                set_voice(VoiceStatus::Idle);
                // Nothing heard leaves the field as it was.
                let text = text.trim();
                if !text.is_empty() {
                    voice_text(text);
                }
            }
            Err(_) => set_voice(VoiceStatus::Unavailable),
        }
    });
}

/// Search closed: whatever is still on its way is dropped, and a recording
/// still going is stopped.
pub fn voice_cancel() {
    let (voice, recording) = LISTEN.with_borrow_mut(|l| {
        let recording = (!l.settled && l.stage == Stage::Listening).then(|| (l.id, l.started, l.base.clone()));
        l.id = l.id.wrapping_add(1);
        l.settled = true;
        l.stage = Stage::Idle;
        l.pending_finish = false;
        (l.voice.take(), recording)
    });
    match recording {
        Some((_, true, base)) => drop_recording(base),
        Some((id, false, _)) => ORPHANED.set(Some(id)),
        None => {}
    }
    if let Some(v) = voice {
        let _ = v.try_set(VoiceStatus::Idle);
    }
}

fn voice_line(status: VoiceStatus) -> Option<String> {
    match status {
        VoiceStatus::Listening => Some(t::search_listening()),
        VoiceStatus::Unavailable => Some(t::search_voice_unavailable()),
        VoiceStatus::Idle | VoiceStatus::Transcribing => None,
    }
}

/// One group of results, hidden when it has none.
fn group(
    h: Handle,
    items: RwSignal<Vec<Item>>,
    testid: &'static str,
    title: fn() -> String,
    base: String,
    on_select: Callback<Item>,
) -> impl IntoView {
    move || {
        let base = base.clone();
        (!items.with(|i| i.is_empty())).then(|| view! {
            <section class="search-group" data-testid=testid>
                <h2 class="row-title active">{move || title()}</h2>
                <div class="row-track search-track">
                    // A wish's state is part of its key: the card redraws
                    // with its new badge.
                    <For each=move || items.get()
                         key=|item| (item.id.clone(), item.metadata.get("wish_state").and_then(|v| v.as_str()).map(String::from))
                         children=move |item: Item| {
                        let id = item.id.clone();
                        let focused = Signal::derive({
                            let id = id.clone();
                            move || h.focused.with(|f| f.as_deref() == Some(id.as_str()))
                        });
                        let chosen = item.clone();
                        view! {
                            <div class="search-cell" tabindex="-1" data-nav=id
                                 on:click=move |_| on_select.call(chosen.clone())>
                                <Card item base=base.clone() style=CardStyle::Poster focused
                                    on_click=Callback::new(|_| {}) on_hover=Callback::new(|_| {}) />
                            </div>
                        }
                    } />
                </div>
            </section>
        })
    }
}

#[component]
pub fn SearchScreen(
    base: String,
    caps: Vec<Capability>,
    /// What is already typed: the key that opened search, or nothing.
    initial: String,
    voice: RwSignal<VoiceStatus>,
    on_close: Callback<()>,
    /// Over a film or a page (opened by voice): it sits above them.
    #[prop(optional, into)]
    over: Signal<bool>,
    /// A title that is here: opens as it would from a row.
    #[prop(optional)]
    on_select: Option<Callback<Item>>,
) -> impl IntoView {
    let h = Handle {
        state: store_value(SearchState::default()),
        text: create_rw_signal(String::new()),
        local: create_rw_signal(Vec::new()),
        wishes: create_rw_signal(Vec::new()),
        unavailable: create_rw_signal(false),
        nothing: create_rw_signal(false),
        focused: create_rw_signal(None),
        wish: create_rw_signal(None),
        timer: store_value(None),
        inflight: store_value(None),
        base: store_value(base.clone()),
        caps: store_value(caps),
        on_close,
    };
    ON_SCREEN.set(Some(h));
    let state = h.state;
    on_cleanup(move || {
        stop_timer(h);
        abort_inflight(h);
        if ON_SCREEN.get().is_some_and(|c| c.state == state) {
            ON_SCREEN.set(None);
        }
    });
    if !initial.is_empty() {
        edited(h, initial.clone());
    }
    let base_for_wish = base.clone();
    let input_ref = create_node_ref::<html::Input>();
    input_ref.on_load(|_| crate::dom_nav::after_render(focus_field));

    let on_select = on_select.unwrap_or_else(|| Callback::new(|_| {}));
    // A title that could be wished for opens its details over the results.
    let on_wish_select = Callback::new(move |item: Item| h.wish.set(Some(item)));
    let none_line = move || {
        h.nothing.get().then(|| view! {
            <p class="search-note" data-testid="search-none">{move || t::search_none(h.text.get())}</p>
        })
    };
    view! {
        <div class="search-screen" data-testid="search-screen" class:over=move || over.get()
             on:focusin=move |ev: web_sys::FocusEvent| {
                 let id = ev.target()
                     .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                     .and_then(|e| e.get_attribute("data-nav"));
                 h.focused.set(id);
             }>
            <header class="search-bar">
                <span class="search-glyph" aria-hidden="true">"🔍"</span>
                <input class="search-field" data-testid="search-field" type="search"
                    node_ref=input_ref
                    prop:value=initial
                    autocomplete="off" spellcheck="false"
                    placeholder=move || t::search_placeholder()
                    on:input=move |ev| edited(h, event_target_value(&ev)) />
                <span class="search-mic"
                      class:listening=move || voice.get() == VoiceStatus::Listening
                      class:transcribing=move || voice.get() == VoiceStatus::Transcribing
                      aria-hidden="true">"🎤"</span>
                <button class="search-close" aria-label=move || t::search_close()
                        on:click=move |_| on_close.call(())>"✕"</button>
            </header>
            {move || voice_line(voice.get()).map(|line| view! {
                <p class="search-voice" data-testid="search-voice" aria-live="polite">{line}</p>
            })}
            <div class="search-results">
                {group(h, h.local, "search-home", t::search_home, base.clone(), on_select)}
                {group(h, h.wishes, "search-wishable", t::search_wishable, base, on_wish_select)}
                {move || h.unavailable.get().then(|| view! {
                    <p class="search-note" data-testid="search-wishes-unavailable">
                        {move || t::search_wishes_unavailable()}
                    </p>
                })}
                {none_line}
            </div>
            {
                let base = base_for_wish;
                move || h.wish.get().map(|item| {
                    let id = item.id.clone();
                    view! {
                        <WishDetails base=base.clone() item
                            on_wished=Callback::new(move |_| wished(h, &id)) />
                    }
                })
            }
        </div>
    }
}
