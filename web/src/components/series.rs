//! A series' seasons and episodes.
//!
//! Seasons down the left and that season's episodes beside them, both moved through
//! with the remote's real focus (see `dom_nav`), so it and the pointer run the same
//! handlers.

use crate::api::{self, Season, SeriesDetail};
use crate::art;
use crate::components::hero::fact_view;
use crate::config::{resolve_image_url, Capability};
use crate::dom_nav;
use crate::hero::{clock, hero_facts};
use crate::i18n::t;
use crate::model::Item;
use leptos::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

/// The two columns, for remote navigation.
pub const SEASONS_SCOPE: &str = ".series-seasons";
pub const EPISODES_SCOPE: &str = ".series-episodes";

/// The episode to carry on with. Jellyfin reports nothing next for some series that
/// are only part watched, so the first one not yet seen stands in.
pub fn next_episode(detail: &SeriesDetail) -> Option<String> {
    let all = || detail.seasons.iter().flat_map(|s| s.episodes.iter());
    detail
        .next_up
        .as_ref()
        .filter(|id| all().any(|e| e.id == **id))
        .cloned()
        .or_else(|| {
            let watched = |e: &&Item| {
                e.metadata.get("played").and_then(|v| v.as_bool()).unwrap_or(false)
            };
            all().find(|e| !watched(e)).map(|e| e.id.clone())
        })
}

/// The season to open on: `wanted` (a season number) if the series has it, else
/// the one holding the next episode, else the first.
pub fn opening_season(detail: &SeriesDetail, wanted: Option<i32>) -> usize {
    wanted
        .and_then(|n| detail.seasons.iter().position(|s| s.number == n))
        .or_else(|| {
            next_episode(detail)
                .and_then(|id| detail.seasons.iter().position(|s| s.episodes.iter().any(|e| e.id == id)))
        })
        .unwrap_or(0)
}

fn point_at(ev: web_sys::MouseEvent) {
    if let Some(el) = ev.current_target().and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = el.focus();
    }
}

#[component]
fn EpisodeRow(item: Item, base: String, position: usize, is_next: bool, on_play: Callback<Item>) -> impl IntoView {
    let m = &item.metadata;
    let number = m.get("episode_number").and_then(|v| v.as_i64());
    let name = m.get("episode_title").and_then(|v| v.as_str()).map(str::to_string);
    let heading = move || match (number, name.clone()) {
        (Some(n), Some(name)) => format!("{n}. {name}"),
        (Some(n), None) => t::details_episode_n(n),
        (None, Some(name)) => name,
        // Some files carry neither. Their place in the season is all there is to go on.
        (None, None) => t::details_episode_n(position + 1),
    };
    let runtime = m.get("runtime_minutes").and_then(|v| v.as_f64()).map(clock);
    let description = m.get("description").and_then(|v| v.as_str()).map(str::to_string);
    let played = m.get("played").and_then(|v| v.as_bool()).unwrap_or(false);
    let progress = item.progress.filter(|p| *p > 0.0 && *p < 1.0);
    let still = item.poster_url.as_ref().or(item.image_url.as_ref()).map(|u| resolve_image_url(&base, u));
    let still_failed = create_rw_signal(false);
    let nav = item.id.clone();
    let item_for_click = item.clone();
    view! {
        <button class="episode" data-testid="episode" data-nav=nav
                data-next-up=is_next.then_some("true")
                on:mouseenter=point_at
                on:click=move |_| on_play.call(item_for_click.clone())>
            <span class="episode-still">
                {move || still.clone().filter(|_| !still_failed.get()).map(|s| view! {
                    <img src=s loading="lazy" on:error=move |_| still_failed.set(true) />
                })}
                {progress.map(|p| view! {
                    <span class="progress">
                        <span class="progress-fill" style=format!("display:block;width:{}%", (p * 100.0).round())></span>
                    </span>
                })}
            </span>
            <span class="episode-words">
                <span class="episode-heading">{heading}</span>
                <span class="episode-facts">
                    {is_next.then(|| view! { <span class="episode-next">{move || t::details_episode_up_next()}</span> })}
                    {played.then(|| view! { <span data-testid="episode-played">{move || t::details_episode_watched()}</span> })}
                    {runtime.map(|r| view! { <span>{r}</span> })}
                </span>
                {description.map(|d| view! { <span class="episode-description">{d}</span> })}
            </span>
        </button>
    }
}

#[component]
fn SeasonList(
    seasons: Vec<Season>,
    selected: RwSignal<usize>,
) -> impl IntoView {
    view! {
        <div class="series-seasons" data-testid="series-seasons">
            {seasons.into_iter().enumerate().map(|(index, season)| {
                let (title, number, generated) = (season.title.clone(), season.number, season.title_generated);
                view! {
                <button class="series-season" data-nav=format!("season-{}", season.number)
                        class:current=move || selected.get() == index
                        aria-current=move || (selected.get() == index).then_some("true")
                        on:mouseenter=point_at
                        // Moving onto a season shows it, as there's nothing else
                        // to do with one.
                        on:focus=move |_| selected.set(index)
                        on:click=move |_| selected.set(index)>
                    {move || season_label(&title, number, generated)}
                </button>
            }}).collect_view()}
        </div>
    }
}

/// A season's tab. A title Home Player made up ("Season 2", "Specials") is
/// said in the current language; a name that came from the library is kept.
pub fn season_label(title: &str, number: i32, generated: bool) -> String {
    match (generated, number) {
        (true, 0) => t::details_specials(),
        (true, n) => t::details_season_n(n),
        (false, _) => title.to_string(),
    }
}

#[component]
pub fn SeriesScreen(
    base: String,
    caps: Vec<Capability>,
    series_id: String,
    /// Whether something is playing. Episodes are read again when it stops, as their
    /// progress has changed.
    #[prop(into)]
    playing: Signal<bool>,
    on_play: Callback<Item>,
    /// The season to open on, by number, as an episode's page asks for its own.
    #[prop(optional_no_strip)]
    initial_season: Option<i32>,
) -> impl IntoView {
    let detail = create_rw_signal(None::<SeriesDetail>);
    let error = create_rw_signal(None::<String>);
    let selected = create_rw_signal(0usize);
    let loaded_once = store_value(false);

    let load = {
        let base = base.clone();
        move || {
            let base = base.clone();
            let caps = caps.clone();
            let series_id = series_id.clone();
            spawn_local(async move {
                match api::fetch_series(&base, &caps, &series_id).await {
                    Ok(found) => {
                        // Only the first load honours the season asked for; after
                        // playing, what's next decides.
                        let wanted = if loaded_once.get_value() { None } else { initial_season };
                        if !loaded_once.get_value() {
                            loaded_once.set_value(true);
                            art::light_by(
                                found.series.image_url.as_ref().map(|u| resolve_image_url(&base, u)),
                                found.series.title.clone(),
                            );
                        }
                        // Also after an episode has played: what's next has moved on,
                        // perhaps into the next season.
                        selected.set(opening_season(&found, wanted));
                        detail.set(Some(found));
                        error.set(None);
                        dom_nav::after_render(|| {
                            dom_nav::enter_at(EPISODES_SCOPE, "[data-next-up]");
                        });
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    };
    load();
    create_effect({
        let load = load.clone();
        move |was_playing: Option<bool>| {
            let now = playing.get();
            if was_playing == Some(true) && !now {
                load();
            }
            now
        }
    });

    let base_for_episodes = base.clone();
    view! {
        <div class="series-screen" data-testid="series-screen">
            {move || error.get().map(|e| view! {
                <p class="browse-error" data-testid="series-error">{e}</p>
            })}
            {move || detail.get().map(|found| {
                let series = found.series.clone();
                // Rebuilt in the view: the genres follow a change of language.
                let facts_series = series.clone();
                let description = series.metadata.get("description").and_then(|v| v.as_str()).map(str::to_string);
                let next_up = next_episode(&found);
                let seasons = found.seasons.clone();
                let base = base_for_episodes.clone();
                view! {
                    <div class="series-header">
                        <h1 class="series-title">{series.title.clone()}</h1>
                        <div class="hero-facts">
                            {move || hero_facts(&facts_series).into_iter().map(fact_view).collect_view()}
                        </div>
                        {description.map(|d| view! { <p class="series-description">{d}</p> })}
                    </div>
                    <div class="series-body">
                        <SeasonList seasons=seasons.clone() selected />
                        <div class="series-episodes" data-testid="series-episodes">
                            {move || {
                                let season = seasons.get(selected.get()).cloned();
                                let base = base.clone();
                                let next_up = next_up.clone();
                                season.map(|s| s.episodes.into_iter().enumerate().map(|(position, item)| {
                                    let is_next = next_up.as_deref() == Some(item.id.as_str());
                                    view! { <EpisodeRow item base=base.clone() position is_next on_play /> }
                                }).collect_view())
                            }}
                        </div>
                    </div>
                }
            })}
        </div>
    }
}
