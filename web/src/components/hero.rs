use crate::art;
use crate::config::resolve_image_url;
use crate::hero::{hero_facts, Fact};
use crate::i18n::t;
use crate::model::{ActionType, Item, ItemType};
use leptos::*;
use wasm_bindgen_futures::spawn_local;

const ICON_PLAY: &str = r#"<path d="M6 3.6a1 1 0 0 1 1.5-.86l13.4 8.4a1 1 0 0 1 0 1.72L7.5 21.26A1 1 0 0 1 6 20.4z"/>"#;
const ICON_INFO: &str = r#"<circle cx="12" cy="12" r="9.4" fill="none" stroke="currentColor" stroke-width="2.6"/><path d="M12 11v6" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/><circle cx="12" cy="7.4" r="1.4"/>"#;
const ICON_STAR: &str = r#"<path d="m12 2.6 2.9 6.2 6.8.8-5 4.6 1.3 6.7L12 17.6l-6 3.3 1.3-6.7-5-4.6 6.8-.8z"/>"#;

pub fn fact_view(fact: Fact) -> View {
    match fact {
        Fact::Plain(text) => view! { <span>{text}</span> }.into_view(),
        Fact::Certificate(text) => view! { <span class="fact-certificate">{text}</span> }.into_view(),
        Fact::Rating(text) => view! {
            <span class="fact-rating">
                <svg viewBox="0 0 24 24" fill="currentColor" inner_html=ICON_STAR></svg>
                {text}
            </span>
        }.into_view(),
    }
}

/// One slide's words and controls. `focused_button` is Play (0) or More info (1).
///
/// Rebuilt for each slide, so the timer on the current segment starts over by itself.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn HeroBanner(
    item: Item,
    base: String,
    focused: Signal<bool>,
    focused_button: Signal<usize>,
    on_play: Callback<()>,
    on_details: Callback<()>,
    on_hover: Callback<usize>,
    /// How many slides there are, and which this is. One slide has no segments.
    #[prop(default = 1)]
    slide_count: usize,
    #[prop(default = 0)]
    slide_index: usize,
    /// Whether the slide's timer should hold.
    #[prop(optional, into)]
    paused: Option<Signal<bool>>,
    /// The timer ran out.
    #[prop(optional)]
    on_slide_end: Option<Callback<()>>,
    /// A segment was chosen.
    #[prop(optional)]
    on_slide_pick: Option<Callback<usize>>,
) -> impl IntoView {
    let logo = item.logo_url.as_ref().map(|u| resolve_image_url(&base, u));
    let progress = item.progress;
    let resuming = matches!(progress, Some(p) if p > 0.0);
    let is_game = item.item_type == ItemType::Game;
    // A details-only hero (e.g. a game in a browser) has nothing to "play" —
    // mirror the overlay's gate (see overlay.rs) and hide the button entirely.
    let show_play = item.action.action_type != ActionType::Details;
    // With no Play button, Details is the only target, so it owns index 0 as
    // well as 1 — otherwise focus would sit on a button that is not rendered.
    let play_focused = Signal::derive(move || focused.get() && focused_button.get() == 0);
    let details_focused = Signal::derive(move || {
        focused.get() && (focused_button.get() >= 1 || !show_play)
    });
    let logo_failed = create_rw_signal(false);
    // The padded original first, then the trimmed one, rather than nothing for a moment.
    let logo_src = create_rw_signal(logo.clone());
    if let Some(url) = logo {
        spawn_local(async move {
            let trimmed = art::trimmed_logo(url).await;
            logo_src.try_set(Some(trimmed));
        });
    }
    // A game with only a cover has no wall art, so its cover stands beside the words.
    let boxart = crate::hero::is_box_art_only(&item)
        .then(|| item.poster_url.as_ref().map(|u| resolve_image_url(&base, u)))
        .flatten();
    let title = item.title.clone();
    let long_title = title.chars().count() > 22;
    // For a game, the subtitle only names the store again, which the facts cover.
    let subtitle = item.subtitle.clone().filter(|_| item.item_type != ItemType::Game);
    // Rebuilt in the view: the genres follow a change of language.
    let facts_item = item.clone();
    let description = item.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
    let is_held = move || paused.map(|p| p.get()).unwrap_or(false);
    view! {
        <header class="hero" class:focused=move || focused.get() data-testid="hero">
            {boxart.map(|src| view! { <img class="hero-boxart" src=src alt="" /> })}
            <div class="hero-copy">
                {move || match logo_src.get().filter(|_| !logo_failed.get()) {
                    Some(l) => view! {
                        <img class="hero-logo" src=l on:error=move |_| logo_failed.set(true) />
                    }.into_view(),
                    None => view! {
                        <h1 class="hero-title" class:long=long_title>{title.clone()}</h1>
                    }.into_view(),
                }}
                {subtitle.map(|s| view! { <p class="hero-subtitle">{s}</p> })}
                {move || {
                    let facts = hero_facts(&facts_item);
                    (!facts.is_empty()).then(|| view! {
                        <div class="hero-facts">{facts.into_iter().map(fact_view).collect_view()}</div>
                    })
                }}
                {description.map(|d| view! { <p class="hero-description">{d}</p> })}
                {progress.filter(|p| *p > 0.0).map(|p| {
                    let pct = format!("{}%", (p * 100.0).round());
                    view! { <div class="hero-progress"><div class="hero-progress-fill" style=format!("width:{pct}") /></div> }
                })}
                <button class="hero-btn hero-info" data-testid="hero-details" tabindex="-1"
                    class:focused=move || details_focused.get()
                    on:mouseenter=move |ev: web_sys::MouseEvent| {
                        crate::scroll::note_pointer_focus(ev.client_x());
                        on_hover.call(1)
                    }
                    on:click=move |ev: web_sys::MouseEvent| {
                        ev.stop_propagation();
                        on_details.call(())
                    }>
                    <svg viewBox="0 0 24 24" fill="currentColor" inner_html=ICON_INFO></svg>
                    {move || t::home_more_info()}
                </button>
            </div>
            <div class="hero-actions">
                {show_play.then(|| view! {
                    <button class="hero-btn primary" data-testid="hero-play" tabindex="-1"
                        class:focused=move || play_focused.get()
                        on:mouseenter=move |ev: web_sys::MouseEvent| {
                            crate::scroll::note_pointer_focus(ev.client_x());
                            on_hover.call(0)
                        }
                        on:click=move |ev: web_sys::MouseEvent| {
                            ev.stop_propagation();
                            on_play.call(())
                        }>
                        <svg viewBox="0 0 24 24" fill="currentColor" inner_html=ICON_PLAY></svg>
                        {move || if resuming { t::home_resume() } else if is_game { t::home_play_game() } else { t::home_play() }}
                    </button>
                })}
                {(slide_count > 1).then(|| view! {
                    <div class="hero-segments" data-testid="hero-segments">
                        {(0..slide_count).map(|index| view! {
                            <button class="hero-segment" class:done=index < slide_index
                                    class:current=index == slide_index
                                    class:held=is_held
                                    tabindex="-1"
                                    aria-label=move || t::home_slide_of(index + 1, slide_count)
                                    on:click=move |ev: web_sys::MouseEvent| {
                                        ev.stop_propagation();
                                        if let Some(pick) = on_slide_pick { pick.call(index) }
                                    }>
                                <i><b on:animationend=move |_| {
                                    if let Some(end) = on_slide_end { end.call(()) }
                                }></b></i>
                            </button>
                        }).collect_view()}
                    </div>
                })}
            </div>
        </header>
    }
}

/// Long enough for the wall's opacity transition to finish.
const WALL_FADE_MS: u64 = 1600;

/// The art behind everything. It never meets an edge: a mask fades it left and down
/// into the room. Old layers stay until the new one has loaded, then cross-fade out.
///
/// `held` stops the drift while the wall is covered or nobody is watching: each
/// frame of it repaints every frosted panel over it.
#[component]
pub fn Wall(
    #[prop(into)] art: Signal<Option<String>>,
    #[prop(optional, into)] held: Option<Signal<bool>>,
) -> impl IntoView {
    let layers = create_rw_signal(Vec::<(u32, String)>::new());
    let next_id = store_value(0u32);
    // Layers up to this id are on their way out with no art to replace them.
    let faded_through = create_rw_signal(0u32);
    create_effect(move |_| {
        let Some(url) = art.get() else {
            // They fade like any other change of art, and go once they have.
            let last = layers.with_untracked(|l| l.last().map(|(id, _)| *id));
            if let Some(last) = last {
                faded_through.set(last);
                set_timeout(
                    move || {
                        layers.try_update(|l| l.retain(|(id, _)| *id > last));
                    },
                    std::time::Duration::from_millis(WALL_FADE_MS),
                );
            }
            return;
        };
        // The same art again counts as new only if it was on its way out.
        let on_wall = layers.with_untracked(|l| {
            l.last().map(|(id, u)| *u == url && *id > faded_through.get_untracked()).unwrap_or(false)
        });
        if on_wall {
            return;
        }
        let id = next_id.get_value().wrapping_add(1);
        next_id.set_value(id);
        layers.update(|l| l.push((id, url)));
    });
    view! {
        <div class="wall" class:held=move || held.map(|h| h.get()).unwrap_or(false) data-testid="wall">
            <For each=move || layers.get() key=|(id, _)| *id
                 children=move |(id, url)| {
                     let shown = create_rw_signal(false);
                     view! {
                         <img src=url class:drift-a=id % 2 == 0 class:drift-b=id % 2 == 1
                              class:in={move || shown.get() && id > faded_through.get()}
                              on:load=move |_| {
                                  shown.set(true);
                                  // Long enough for the cross-fade to finish.
                                  set_timeout(move || layers.update(|l| l.retain(|(other, _)| *other >= id)),
                                              std::time::Duration::from_millis(WALL_FADE_MS));
                              }
                              // Bare rather than leaving the last slide's art behind this one's words.
                              on:error=move |_| layers.update(|l| l.clear()) />
                     }
                 } />
        </div>
    }
}

/// The ring that shows a resting pointer how long until the slide changes. It's a CSS
/// animation, so its end is the timer and it can't drift from what's drawn.
#[component]
pub fn EdgeTurn(
    /// -1 or 1: the side this one sits on.
    dir: i32,
    #[prop(into)] active: Signal<i32>,
    /// Bumped each time the slide turns, which starts the ring over.
    #[prop(into)]
    turns: Signal<u32>,
    #[prop(into)] top: Signal<f64>,
    on_turn: Callback<i32>,
) -> impl IntoView {
    let chevron = if dir < 0 { "M15 4l-8 8 8 8" } else { "M9 4l8 8-8 8" };
    let (is_left, is_right) = (dir < 0, dir > 0);
    view! {
        <div class="edge-turn" class:left=is_left class:right=is_right
             class:on=move || active.get() == dir
             style:top=move || format!("{}px", top.get())>
            {move || {
                let on = active.get() == dir;
                let repeat = turns.get() > 0;
                view! {
                    <svg class="edge-ring" viewBox="0 0 100 100">
                        <circle cx="50" cy="50" r="48" pathLength="100"
                            class:run=on class:again=repeat
                            on:animationend=move |_| on_turn.call(dir) />
                    </svg>
                }
            }}
            <svg class="edge-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                 stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
                <path d=chevron />
            </svg>
        </div>
    }
}
