use crate::config::resolve_image_url;
use crate::i18n::{self, t};
use crate::model::{CardStyle, Download, InstallJob, Item, ItemType};
use leptos::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

/// Choose the image URL for a card based on its row's card style.
pub fn card_image_src(item: &Item, style: &CardStyle, base: &str) -> Option<String> {
    let raw = match style {
        CardStyle::Poster => item.poster_url.as_ref().or(item.image_url.as_ref()),
        CardStyle::Landscape | CardStyle::LandscapeInset => {
            item.image_url.as_ref().or(item.poster_url.as_ref())
        }
    }?;
    Some(resolve_image_url(base, raw))
}

/// What a card says under its name. The backend sends English text and, where
/// it can, the numbers behind it; a card words them itself, in the current
/// language, and falls back to the English when the numbers are absent. Call
/// it inside a closure.
pub fn subtitle_line(item: &Item) -> Option<String> {
    let count = |key: &str| item.metadata.get(key).and_then(|v| v.as_i64());
    if item.is_requests_overflow() {
        if let Some(n) = count("count") {
            return Some(t::home_requests_waiting(n));
        }
    } else if item.item_type == ItemType::Upcoming {
        if let (Some(episodes), Some(seasons)) = (count("episode_count"), count("season_count")) {
            return Some(match count("season_number") {
                Some(season) if seasons == 1 => t::home_season_episodes(season, episodes),
                _ => t::home_seasons_episodes(seasons, episodes),
            });
        }
    } else if item.item_type == ItemType::Game {
        if let Some(label) = item.source().and_then(super::browse::card_source_label) {
            return Some(label);
        }
    }
    item.subtitle.clone()
}

/// Label and completion fraction for a game's in-flight install.
///
/// Returns None when nothing is running, so a card can treat presence as
/// "this game is busy". A running job with no percent still returns a label:
/// installer output drift leaves progress unparseable, and a card that looks
/// idle while a download is underway is worse than one without a bar.
pub fn install_progress(item: &Item) -> Option<(String, Option<f64>)> {
    let job = item.install_job()?;
    let pct = job.percent;
    // Floor, not round: a progress readout must never claim more progress
    // than has actually happened, and 99.6% displayed as 100% reads as done.
    let label = match job.state.as_str() {
        "queued" => t::home_install_queued(),
        "downloading" => match pct {
            Some(p) => t::home_install_installing_pct(i18n::format_percent(p.floor())),
            None => t::home_install_installing(),
        },
        "verifying" => match pct {
            Some(p) => t::home_install_verifying_pct(i18n::format_percent(p.floor())),
            None => t::home_install_verifying(),
        },
        "failed" => t::home_install_failed(),
        "cancelled" => t::home_install_cancelled(),
        "interrupted" => t::home_install_interrupted(),
        // done, or anything we do not recognize: not running, so say nothing.
        _ => return None,
    };
    // Only a running job gets a bar; a terminal one has no progress to show.
    let fraction = if job.is_running() { pct.map(|p| p / 100.0) } else { None };
    Some((label, fraction))
}

/// What the card's ring is doing while a game installs or a title downloads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingPhase {
    /// Waiting its turn: a faint outline, no colour.
    Queued,
    /// Downloading with a known fraction (0-1) of a lap.
    Filling(f64),
    /// Downloading with no percent to show: a short arc going round.
    Spinning,
    /// Checking files: a full ring that breathes, never a smaller fill.
    Verifying,
    /// The bytes are here but a person has to let them in: a still amber ring.
    Blocked,
}

/// The ring for a job, or None when it is not running.
pub fn ring_phase(job: &InstallJob) -> Option<RingPhase> {
    match job.state.as_str() {
        "queued" => Some(RingPhase::Queued),
        "downloading" => Some(match job.percent {
            Some(p) => RingPhase::Filling((p / 100.0).clamp(0.0, 1.0)),
            None => RingPhase::Spinning,
        }),
        "verifying" => Some(RingPhase::Verifying),
        _ => None,
    }
}

/// The ring around a card, for whatever is arriving: a game installing or a
/// film coming down.
///
/// While it fills, the rest of the lap carries a faint, slowly breathing
/// trail of the same colours, so a ring at 2 % still reads as "working on
/// it" rather than an empty edge. The breathing is stepped so the TV
/// repaints a few times a second, not every frame.
///
/// The ring element exists only while there is something to show, and is
/// then updated in place: percent changes touch its style, not its node.
fn ring_view(phase: Signal<Option<RingPhase>>, bloom: Signal<bool>) -> impl IntoView {
    let visible = create_memo(move |_| phase.get().is_some() || bloom.get());
    let filling = create_memo(move |_| matches!(phase.get(), Some(RingPhase::Filling(_))));
    let still = move || crate::motion::level() == crate::motion::Level::Fades;
    move || {
        visible.get().then(|| {
            let class = move || {
                let mut c = String::from("install-ring");
                match phase.get() {
                    Some(RingPhase::Queued) => c.push_str(" queued"),
                    Some(RingPhase::Filling(_)) => c.push_str(" filling"),
                    Some(RingPhase::Spinning) => c.push_str(" spinning"),
                    Some(RingPhase::Verifying) => c.push_str(" verifying"),
                    Some(RingPhase::Blocked) => c.push_str(" blocked"),
                    None => c.push_str(" bloom"),
                }
                if still() {
                    c.push_str(" still");
                }
                c
            };
            let style = move || match phase.get() {
                Some(RingPhase::Filling(f)) => format!("--p:{}", (f * 100.0 + 1e-6).floor() as i64),
                Some(RingPhase::Queued) => "--p:0".to_string(),
                _ => "--p:100".to_string(),
            };
            let trail = move || filling.get().then(|| view! {
                <div class="install-trail" class:still=still data-testid="ring-trail" />
            });
            view! {
                {trail}
                <div class=class style=style data-testid="progress-ring"><div class="install-glow" /></div>
            }
        })
    }
}

fn install_view(item: &Item) -> impl IntoView {
    // Live from the WebSocket rather than the row, which only refetches now and
    // then, and rebuilding a row on every update would reset its scroll position.
    let installs = use_context::<RwSignal<HashMap<String, InstallJob>>>();
    let item = item.clone();
    let current = std::rc::Rc::new(move || {
        let job = installs.and_then(|m| m.with(|m| m.get(&item.id).cloned()));
        job.map(|j| item.with_install_job(&j)).unwrap_or_else(|| item.clone())
    });
    let for_state = current.clone();

    // The furthest this job's ring has got: a re-check reports a lower percent,
    // and the ring may never run backwards. A new job starts over.
    let furthest = store_value((None::<String>, 0.0_f64));
    // (phase, finished): the ring's whole state, so a memo only wakes it on a change.
    let state = create_memo(move |_| {
        let job = for_state().install_job();
        let phase = job.as_ref().and_then(|j| {
            let phase = ring_phase(j)?;
            Some(furthest.try_update_value(|(id, high)| {
                if id.as_deref() != Some(j.job_id.as_str()) || phase == RingPhase::Queued {
                    *id = Some(j.job_id.clone());
                    *high = 0.0;
                }
                match phase {
                    RingPhase::Filling(f) => {
                        *high = high.max(f);
                        RingPhase::Filling(*high)
                    }
                    other => other,
                }
            })
            .unwrap_or(phase))
        });
        (phase, job.as_ref().map(|j| j.state == "done").unwrap_or(false))
    });
    // Only a lap that was under way blooms; a card mounted already done stays quiet.
    let prev = store_value(None::<RingPhase>);
    let bloom = create_rw_signal(false);
    create_effect(move |_| {
        let (phase, done) = state.get();
        if phase.is_some() {
            bloom.set(false);
        } else if done && matches!(prev.get_value(), Some(RingPhase::Filling(_) | RingPhase::Verifying)) {
            bloom.set(true);
        }
        prev.set_value(phase);
    });
    let ring = ring_view(Signal::derive(move || state.get().0), bloom.into());
    let badge = move || {
        let (label, _) = install_progress(&current())?;
        Some(view! { <span class="install-badge">{label}</span> })
    };
    view! { {badge} {ring} }
}

/// An ISO date as the current language writes dates; anything that isn't one, as given.
fn date_label(iso: &str) -> String {
    let mut parts = iso.splitn(3, '-').map(|p| p.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(y), Some(m), Some(d)) if (1..=12).contains(&m) => {
            i18n::format_date(&js_sys::Date::new_with_year_month_day(y, m as i32 - 1, d as i32))
        }
        _ => iso.to_string(),
    }
}

/// Today, as an ISO date, for comparing against release dates.
fn today() -> String {
    let d = js_sys::Date::new_0();
    format!("{:04}-{:02}-{:02}", d.get_full_year(), d.get_month() + 1, d.get_date())
}

/// Badge for a requested or incoming title.
///
/// Availability decides the wording, not the request's own status. Seerr
/// calls a request "processing" the moment it hands it to Radarr, which for
/// an unreleased film means nothing is happening and never will until it is
/// out — so a date still in the future beats any in-progress wording.
pub fn request_badge_at(item: &Item, today: &str) -> Option<String> {
    let state = item.metadata.get("request_state").and_then(|v| v.as_str());

    // Actually here: nothing outranks that.
    if state == Some("available") {
        return Some(t::home_badge_available());
    }

    // Not out yet: say when, rather than implying work is underway.
    let expected = item.metadata.get("expected_at").and_then(|v| v.as_str());
    if let Some(date) = expected {
        if date > today {
            return Some(date_label(date));
        }
    }

    match state {
        Some("downloading") => Some(t::home_badge_downloading()),
        // Due, wanted, and nothing found — the interesting case, because it
        // is the only one where something might actually be wrong.
        Some("searching") => Some(t::home_badge_searching()),
        Some("approved") => Some(t::home_badge_approved()),
        Some("requested") => Some(t::home_badge_requested()),
        _ => expected.map(date_label),
    }
}

/// A wish's state, as its badge says it. A title that can still be wished
/// for has none: its details view has the button instead.
pub fn wish_badge(state: &str) -> Option<String> {
    match state {
        "requested" => Some(t::wish_requested()),
        "approved" => Some(t::wish_approved()),
        "downloading" => Some(t::wish_downloading()),
        "declined" => Some(t::wish_declined()),
        _ => None,
    }
}

pub fn request_badge(item: &Item) -> Option<String> {
    request_badge_at(item, &today())
}

/// What a download's badge says. A percent while it is coming down, and
/// plain words for the states where a number would mislead.
pub fn download_badge(download: &Download) -> Option<String> {
    Some(match download.state.as_str() {
        "downloading" => match download.percent {
            Some(p) => t::home_badge_downloading_percent(crate::i18n::format_percent(p.floor())),
            None => t::home_badge_downloading(),
        },
        "queued" => t::home_badge_queued(),
        "stalled" => t::home_badge_stalled(),
        "importing" => t::home_badge_importing(),
        "blocked" => t::home_badge_blocked(),
        _ => return None,
    })
}

/// How far a card's title has come down: live from the WS once a snapshot
/// has arrived, and until then as the rows were fetched.
pub fn current_download(item: &Item, live: Option<RwSignal<Option<HashMap<String, Download>>>>) -> Option<Download> {
    if item.item_type != ItemType::Upcoming {
        return None;
    }
    match live.and_then(|l| l.get()) {
        Some(map) => map.get(&item.identity()?).cloned(),
        None => item.download(),
    }
}

/// The ring for a download. Finished-but-blocked is a full amber lap, so
/// "it is here, someone has to let it in" reads at a glance.
pub fn download_phase(download: &Download) -> Option<RingPhase> {
    Some(match download.state.as_str() {
        "queued" => RingPhase::Queued,
        "importing" => RingPhase::Verifying,
        "blocked" => RingPhase::Blocked,
        // Stalled keeps what it has; it is the badge that says it stopped.
        "downloading" | "stalled" => match download.percent {
            Some(p) => RingPhase::Filling((p / 100.0).clamp(0.0, 1.0)),
            None => RingPhase::Spinning,
        },
        _ => return None,
    })
}

fn download_ring(download: impl Fn() -> Option<Download> + 'static) -> impl IntoView {
    let phase = Signal::derive(move || download().and_then(|d| download_phase(&d)));
    ring_view(phase, Signal::derive(|| false))
}

fn badge_text(item: &Item, download: Option<Download>) -> Option<String> {
    if item.item_type != ItemType::Upcoming {
        return None;
    }
    // A title found to wish for: its wish is all there is to say.
    if let Some(state) = item.metadata.get("wish_state").and_then(|v| v.as_str()) {
        return wish_badge(state);
    }
    // A download in flight is the freshest thing known about the title,
    // except that it has already arrived.
    let arrived = item.metadata.get("request_state").and_then(|v| v.as_str()) == Some("available");
    if let Some(badge) = download.as_ref().filter(|_| !arrived).and_then(download_badge) {
        return Some(badge);
    }
    if let Some(badge) = request_badge(item) {
        return Some(badge);
    }
    // Nothing known beyond a date: an episode's air date, say.
    item.metadata
        .get("air_date")
        .and_then(|v| v.as_str())
        .map(date_label)
}

/// A card's art, or a plain tile where there is none to show. The card's title
/// sits on top either way, so a game whose art can't be reached still reads as
/// that game, and an image that failed is gone rather than a broken-image icon.
#[component]
fn CardArt(src: Option<String>, #[prop(optional)] contain: bool) -> impl IntoView {
    let failed = create_rw_signal(false);
    // Once per card, from its own cover and only once it has been fetched anyway.
    let ground = create_rw_signal(None::<String>);
    move || match src.clone().filter(|_| !failed.get()) {
        Some(s) => {
            let cover = s.clone();
            let on_load = move |_| {
                if contain {
                    let cover = cover.clone();
                    spawn_local(async move {
                        ground.try_set(crate::art::ground_of(&cover).await);
                    });
                }
            };
            view! {
                <img class="card-art" class:boxart=contain src=s loading="lazy"
                     style=move || ground.get().map(|g| format!("background:{g}"))
                     on:load=on_load on:error=move |_| failed.set(true) />
            }
            .into_view()
        }
        None => view! { <div class="card-art card-art-tile" data-testid="card-art-tile"></div> }.into_view(),
    }
}

/// An Android app's icon, on a tile in the icon's own colour: the colour its
/// launch floods the screen with. The plain tile if the icon can't be loaded.
#[component]
fn AppIcon(src: String) -> impl IntoView {
    let colour = create_rw_signal(None::<String>);
    let failed = create_rw_signal(false);
    {
        let src = src.clone();
        spawn_local(async move {
            let found = crate::components::app_launch::colour_of(&src).await;
            colour.try_set(found);
        });
    }
    move || {
        if failed.get() {
            return view! { <div class="card-art card-art-tile" data-testid="card-art-tile"></div> }.into_view();
        }
        view! {
            <div class="card-art card-art-tile" style=move || colour.get().map(|c| format!("background:{c}"))></div>
            <img class="app-card-icon" src=src.clone() alt="" on:error=move |_| failed.set(true) />
        }
        .into_view()
    }
}

/// A game's logo over its art, which says more than its name would. The name comes
/// back if the logo can't be loaded.
#[component]
fn GameMark(logo: String, title: String) -> impl IntoView {
    let failed = create_rw_signal(false);
    move || {
        if failed.get() {
            view! { <div class="card-caption"><span class="card-title">{title.clone()}</span></div> }.into_view()
        } else {
            view! {
                <div class="card-mark">
                    <img src=logo.clone() loading="lazy" on:error=move |_| failed.set(true) />
                </div>
            }.into_view()
        }
    }
}

#[component]
pub fn LandscapeCard(
    item: Item,
    base: String,
    focused: Signal<bool>,
    on_click: Callback<()>,
    on_hover: Callback<()>,
) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Landscape, &base);
    let contain = crate::hero::is_box_art_only(&item);
    let live_downloads = use_context::<RwSignal<Option<HashMap<String, Download>>>>();
    let download = {
        let item = item.clone();
        move || current_download(&item, live_downloads)
    };
    let badge = {
        let item = item.clone();
        let download = download.clone();
        move || badge_text(&item, download())
    };
    let sub_item = item.clone();
    view! {
        <div class="card landscape" class:focused=move || focused.get()
             data-testid="card-landscape"
             data-item=item.id.clone()
             on:mouseenter=move |ev: web_sys::MouseEvent| {
                 crate::scroll::note_pointer_focus(ev.client_x());
                 on_hover.call(())
             }
             on:click=move |_| on_click.call(())>
            <CardArt src contain />
            {move || badge().map(|b| view! { <span class="badge">{b}</span> })}
            {download_ring(download.clone())}
            <div class="card-caption">
                <span class="card-title">{item.title.clone()}</span>
                {item.subtitle.is_some().then(|| view! { <span class="card-subtitle">{move || subtitle_line(&sub_item)}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn LandscapeInsetCard(
    item: Item,
    base: String,
    focused: Signal<bool>,
    on_click: Callback<()>,
    on_hover: Callback<()>,
) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::LandscapeInset, &base);
    let contain = crate::hero::is_box_art_only(&item);
    let progress = item.progress;
    let install = install_view(&item);
    let logo = (item.item_type == ItemType::Game)
        .then(|| item.logo_url.as_ref().map(|u| resolve_image_url(&base, u)))
        .flatten();
    let title = item.title.clone();
    let subtitle = item.subtitle.clone();
    let sub_item = item.clone();
    view! {
        <div class="card landscape-inset" class:focused=move || focused.get()
             data-testid="card-landscape-inset"
             data-item=item.id.clone()
             on:mouseenter=move |ev: web_sys::MouseEvent| {
                 crate::scroll::note_pointer_focus(ev.client_x());
                 on_hover.call(())
             }
             on:click=move |_| on_click.call(())>
            <CardArt src contain />
            {match logo {
                Some(logo) => view! { <GameMark logo title=title.clone() /> }.into_view(),
                None => view! {
                    <div class="card-caption">
                        <span class="card-title">{title.clone()}</span>
                        {subtitle.is_some().then(|| { let it = sub_item.clone(); view! { <span class="card-subtitle">{move || subtitle_line(&it)}</span> } })}
                    </div>
                }.into_view(),
            }}
            // After the caption: it is a near-opaque gradient, and paints over
            // anything positioned ahead of it.
            {install}
            {progress.map(|p| {
                let pct = format!("{}%", (p * 100.0).round());
                view! { <div class="progress"><div class="progress-fill" style=format!("width:{pct}") /></div> }
            })}
        </div>
    }
}

/// The animation whose end retires the title.
///
/// The send-off is two animations on one element — the halo, then the
/// collapse — and both raise `animationend`. Reporting on the halo would
/// retire a card still sitting in the row at full size.
pub fn ends_the_send_off(animation_name: &str) -> bool {
    animation_name == "arrival-collapse"
}

/// Report a played send-off, then ask for fresh rows.
///
/// The refresh is the point: the collapsed card keeps its slot in the row
/// until new data arrives, and a zero-width card is still something focus can
/// land on. Asking for rows now keeps that ghost to a moment rather than a
/// whole poll interval.
fn report_send_off(base: String, key: String) {
    spawn_local(async move {
        if let Err(e) = crate::api::mark_celebrated(&base, &key).await {
            // Worth no more than a log: the row simply says goodbye again
            // next time, which is the failure mode we designed for.
            leptos::logging::warn!("celebration report failed: {e}");
            return;
        }
        if let Err(e) = crate::api::refresh(&base).await {
            leptos::logging::warn!("refresh after celebration failed: {e}");
        }
    });
}

#[component]
pub fn PosterCard(
    item: Item,
    base: String,
    focused: Signal<bool>,
    on_click: Callback<()>,
    on_hover: Callback<()>,
) -> impl IntoView {
    let src = card_image_src(&item, &CardStyle::Poster, &base);
    let install = install_view(&item);
    // Poster cards carry badges too. The upcoming rows are poster-styled, so
    // without this the request state — the whole point of those rows — was
    // computed and then never shown.
    let live_downloads = use_context::<RwSignal<Option<HashMap<String, Download>>>>();
    let download = {
        let item = item.clone();
        move || current_download(&item, live_downloads)
    };
    let badge = {
        let item = item.clone();
        let download = download.clone();
        move || badge_text(&item, download())
    };
    // A title that has just landed leaves the row, but not before the row
    // gets to say so once. The class carries the whole send-off.
    let send_off = item.arrival_key().map(|k| (base.clone(), k.to_string()));
    let celebrating = send_off.is_some();
    let android = crate::is_android_app(&item);
    view! {
        <div class="card poster" class:focused=move || focused.get()
             class:celebrating=celebrating
             data-testid="card-poster"
             data-item=item.id.clone()
             on:animationend=move |ev: web_sys::AnimationEvent| {
                 if !ends_the_send_off(&ev.animation_name()) { return }
                 if let Some((base, key)) = send_off.clone() {
                     report_send_off(base, key)
                 }
             }
             on:mouseenter=move |ev: web_sys::MouseEvent| {
                 crate::scroll::note_pointer_focus(ev.client_x());
                 on_hover.call(())
             }
             on:click=move |_| on_click.call(())>
            {match src {
                Some(src) if android => view! { <AppIcon src /> }.into_view(),
                src => view! { <CardArt src /> }.into_view(),
            }}
            {move || badge().map(|b| view! { <span class="badge">{b}</span> })}
            {download_ring(download.clone())}
            <span class="card-title poster-title">{item.title.clone()}</span>
            {install}
        </div>
    }
}

/// A card that opens a whole list. Rendered from a sentinel Item so it participates
/// in focus and navigation like any other card; only its appearance is special.
#[component]
pub fn BrowseEntryCard(
    item: Item,
    style: CardStyle,
    focused: Signal<bool>,
    on_click: Callback<()>,
    on_hover: Callback<()>,
) -> impl IntoView {
    let shape = match style {
        CardStyle::Poster => "card poster browse-card",
        _ => "card landscape-inset browse-card",
    };
    view! {
        <div class=shape class:focused=move || focused.get()
             data-testid="browse-entry"
             on:mouseenter=move |ev: web_sys::MouseEvent| {
                 crate::scroll::note_pointer_focus(ev.client_x());
                 on_hover.call(())
             }
             on:click=move |_| on_click.call(())>
            <div class="card-caption">
                <span class="card-title">{move || t::browse_entry_title()}</span>
                {item.subtitle.map(|_| view! { <span class="card-subtitle">{move || t::browse_entry_subtitle()}</span> })}
            </div>
        </div>
    }
}

#[component]
pub fn Card(
    item: Item,
    base: String,
    style: CardStyle,
    focused: Signal<bool>,
    on_click: Callback<()>,
    on_hover: Callback<()>,
) -> impl IntoView {
    if item.is_browse_entry() {
        return view! { <BrowseEntryCard item style focused on_click on_hover /> }.into_view();
    }
    if item.is_requests_overflow() {
        let overflow = item.clone();
        return view! {
            <div class="card poster requests-card" class:focused=move || focused.get()
                 data-testid="requests-overflow"
                 on:mouseenter=move |ev: web_sys::MouseEvent| {
                     crate::scroll::note_pointer_focus(ev.client_x());
                     on_hover.call(())
                 }
                 on:click=move |_| on_click.call(())>
                <div class="card-caption">
                    <span class="card-title">{move || t::home_requests()}</span>
                    <span class="card-subtitle">{move || subtitle_line(&overflow).unwrap_or_default()}</span>
                </div>
            </div>
        }.into_view();
    }
    match style {
        CardStyle::Landscape => view! { <LandscapeCard item base focused on_click on_hover /> }.into_view(),
        CardStyle::LandscapeInset => view! { <LandscapeInsetCard item base focused on_click on_hover /> }.into_view(),
        CardStyle::Poster => view! { <PosterCard item base focused on_click on_hover /> }.into_view(),
    }
}
