use crate::model::{Item, ItemType, Row};

/// More than this and the first ones are forgotten before they come round again.
/// How long the carousel holds after the last input. Only recent input counts: a
/// pointer left resting on the hero, which fills most of the screen, isn't anyone
/// looking at this slide, and would stop the carousel for good.
pub const HOLD_AFTER_INPUT_MS: u64 = 6_000;

pub const MAX_SLIDES: usize = 6;

/// How many times an untouched carousel goes round before it rests on a slide.
/// Each frame of its motion costs the TV a repaint of every frosted panel, and the
/// kiosk sits on the home screen for days.
pub const SETTLE_ROUNDS: usize = 2;

/// Whether the carousel has turned `idle_turns` times with nobody touching it for
/// long enough to rest. Any input starts it again.
pub fn carousel_settled(idle_turns: usize, slide_count: usize) -> bool {
    slide_count > 1 && idle_turns >= SETTLE_ROUNDS * slide_count
}

/// How far in from each side a resting pointer turns the slide, in rem. The
/// scroll zones on the rows are wider, but a hero has things to point at.
pub const EDGE_ZONE_REM: f64 = 15.0;

fn is_installed_game(item: &Item) -> bool {
    item.logo_url.is_some()
        && item.metadata.get("has_backdrop").and_then(|v| v.as_bool()).unwrap_or(false)
        && item.metadata.get("state").and_then(|v| v.as_str()) == Some("installed")
}

/// A game with only a portrait cover to show: no backdrop, so a landscape card
/// must fit the whole cover rather than crop it.
pub fn is_box_art_only(item: &Item) -> bool {
    item.item_type == ItemType::Game
        && item.poster_url.is_some()
        && !item.metadata.get("has_backdrop").and_then(|v| v.as_bool()).unwrap_or(false)
}

fn is_binge(item: &Item) -> bool {
    item.metadata.get("binge").and_then(|v| v.as_bool()).unwrap_or(false)
}

fn in_progress(item: &Item) -> bool {
    matches!(item.progress, Some(p) if p > 0.0 && p < 1.0)
}

/// The items of the rows `pick` accepts, filtered by `keep`.
fn gather(
    rows: &[Row],
    pick: impl Fn(&str) -> bool,
    keep: impl Fn(&Item) -> bool,
) -> Vec<Item> {
    rows.iter()
        .filter(|r| pick(&r.id))
        .flat_map(|r| r.items.iter())
        .filter(|i| keep(i))
        .cloned()
        .collect()
}

/// How far back a game still counts as new, or as recently played.
pub const RECENT_DAYS: f64 = 30.0;

/// When a game was last played or added, whichever is later, in seconds since the
/// epoch; None for one with neither.
fn game_recency(item: &Item) -> Option<f64> {
    let stamp = |key: &str| item.metadata.get(key).and_then(|v| v.as_f64());
    match (stamp("last_played"), stamp("added_at")) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// The art for the wall behind a slide. A cover alone would be stretched across the
/// whole screen, so a box-art-only game leaves the wall bare and shows the cover
/// in the hero instead.
pub fn wall_art(item: &Item, base: &str) -> Option<String> {
    if is_box_art_only(item) {
        return None;
    }
    item.image_url.as_ref().map(|u| crate::config::resolve_image_url(base, u))
}

/// The carousel's slides for rows already narrowed to a section.
///
/// Something to carry on with comes first, then the new, then games, taking turns
/// so that a long Continue Watching can't fill the carousel with one kind of thing.
/// Only titles with art qualify, since the art is the whole of a slide, and a series
/// appears once however many of its episodes qualify.
pub fn select_slides(rows: &[Row]) -> Vec<Item> {
    select_slides_at(rows, js_sys::Date::now() / 1000.0)
}

/// `select_slides` at a given time, in seconds since the epoch.
pub fn select_slides_at(rows: &[Row], now_secs: f64) -> Vec<Item> {
    let has_art = |i: &Item| i.image_url.is_some();
    let carry_on: Vec<Item> = {
        let binge = gather(rows, |id| id == "up-next", is_binge);
        let resume = gather(rows, |id| id == "continue-watching", in_progress);
        let next = gather(rows, |id| id == "up-next", |i| !is_binge(i));
        binge.into_iter().chain(resume).chain(next).collect()
    };
    let recent = {
        let is_recent = |id: &str| id.starts_with("recently-added");
        let with_logo = gather(rows, is_recent, |i| i.logo_url.is_some());
        let without = gather(rows, is_recent, |i| i.logo_url.is_none());
        with_logo.into_iter().chain(without).collect::<Vec<_>>()
    };
    let recent_games = {
        let cutoff = now_secs - RECENT_DAYS * 86_400.0;
        let mut found: Vec<(f64, Item)> = gather(
            rows,
            |id| id == "games",
            |i| i.metadata.get("state").and_then(|v| v.as_str()) == Some("installed"),
        )
        .into_iter()
        .filter_map(|i| game_recency(&i).filter(|t| *t >= cutoff).map(|t| (t, i)))
        .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.into_iter().map(|(_, i)| i).collect::<Vec<_>>()
    };
    let games = gather(rows, |id| id == "games", is_installed_game);
    let favorites = gather(rows, |id| id == "favorites", |_| true);

    let mut lists: Vec<_> = [carry_on, recent, recent_games, games, favorites]
        .into_iter()
        .map(|list| list.into_iter().filter(has_art))
        .collect();
    let mut slides: Vec<Item> = Vec::new();
    loop {
        let mut any = false;
        for list in lists.iter_mut() {
            // The next one in this list that isn't already a slide.
            let next = list.find(|i| !slides.iter().any(|s| s.title == i.title));
            if let Some(item) = next {
                any = true;
                slides.push(item);
                if slides.len() == MAX_SLIDES {
                    return slides;
                }
            }
        }
        if !any {
            return slides;
        }
    }
}

/// Which way a pointer at `x` turns the slide: -1, 1, or 0 for not at all. The left
/// zone starts at `left`, where the side rail ends.
pub fn pointer_edge(x: f64, width: f64, left: f64) -> i32 {
    let zone = EDGE_ZONE_REM * width / 192.0;
    if x >= left && x < left + zone {
        -1
    } else if x > width - zone {
        1
    } else {
        0
    }
}

/// `by` slides on from `current`, going round at either end.
pub fn step_slide(current: usize, by: i32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    (current as i64 + by as i64).rem_euclid(count as i64) as usize
}

/// "1 h 12 min", for time left and running times.
pub fn clock(minutes: f64) -> String {
    let m = minutes.round() as i64;
    match (m / 60, m % 60) {
        (0, m) => crate::i18n::t::common_duration_minutes(m),
        (h, 0) => crate::i18n::t::common_duration_hours(h),
        (h, m) => crate::i18n::t::common_duration_hm(h, m),
    }
}

/// One entry on the line of facts under a title.
#[derive(Debug, Clone, PartialEq)]
pub enum Fact {
    Plain(String),
    Certificate(String),
    Rating(String),
}

/// A rating on the app's one scale, 0 to 100, as people read it on a card.
pub fn rating_label(rating: f64) -> String {
    crate::i18n::format_number(rating / 10.0, 1)
}

fn time_left(item: &Item) -> Option<String> {
    // A series' progress is how much of it has been seen, not of any one sitting.
    if item.item_type == ItemType::Series {
        return None;
    }
    let progress = item.progress.filter(|p| *p > 0.0 && *p < 1.0)?;
    let runtime = item.metadata.get("runtime_minutes")?.as_f64()?;
    Some(crate::i18n::t::home_time_left(clock(runtime * (1.0 - progress))))
}

/// The facts for `item`: how long is left if it's underway, otherwise what it is.
pub fn hero_facts(item: &Item) -> Vec<Fact> {
    let m = &item.metadata;
    let left = time_left(item);
    let mut facts = Vec::new();
    if let Some(left) = &left {
        facts.push(Fact::Plain(left.clone()));
    }
    if let Some(year) = m.get("year").and_then(|v| v.as_i64()) {
        facts.push(Fact::Plain(year.to_string()));
    }
    if let (None, Some(runtime)) = (&left, m.get("runtime_minutes").and_then(|v| v.as_f64())) {
        facts.push(Fact::Plain(clock(runtime)));
    }
    if let Some(certificate) = m.get("certificate").and_then(|v| v.as_str()) {
        facts.push(Fact::Certificate(certificate.to_string()));
    }
    if let Some(rating) = m.get("rating").and_then(|v| v.as_f64()) {
        facts.push(Fact::Rating(rating_label(rating)));
    }
    if let Some(source) = item.source() {
        let mut letters = source.chars();
        if let Some(first) = letters.next() {
            facts.push(Fact::Plain(first.to_uppercase().chain(letters).collect()));
        }
    }
    if left.is_none() {
        let genres = m.get("genres").and_then(|v| v.as_array());
        for genre in genres.into_iter().flatten().filter_map(|v| v.as_str()).take(3) {
            facts.push(Fact::Plain(crate::i18n::genre(genre)));
        }
    }
    facts
}
