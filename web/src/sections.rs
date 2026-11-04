//! What each entry on the side rail shows.
//!
//! Every section is a view of the one set of rows the backend sends, so the focus
//! grid, the hero and the page can never disagree about what a section holds.

use crate::model::{CardStyle, Item, ItemType, Row};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Home,
    Movies,
    Tv,
    Games,
    Apps,
}

pub const SECTIONS: [Section; 5] =
    [Section::Home, Section::Movies, Section::Tv, Section::Games, Section::Apps];

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Movies => "Movies",
            Section::Tv => "TV",
            Section::Games => "Games",
            Section::Apps => "Apps",
        }
    }

    /// What an empty section says, rather than showing a blank page.
    pub fn empty_message(self) -> &'static str {
        match self {
            Section::Home => "Nothing to show yet. Check that Jellyfin is reachable.",
            Section::Movies => "No movies found. Check that Jellyfin is reachable.",
            Section::Tv => "No series found. Check that Jellyfin is reachable.",
            Section::Games => "No games found. Turn on the gaming PC to refresh the library.",
            Section::Apps => "No apps yet. Add the ones you want under apps in the config.",
        }
    }
}

fn filtered(row: &Row, keep: ItemType) -> Row {
    let mut row = row.clone();
    row.items.retain(|i| i.item_type == keep);
    row
}

/// Put the card for the whole list first in `row`, where one press of Down finds it.
fn with_entry(mut rows: Vec<Row>, row_id: &str, kind: &str) -> Vec<Row> {
    let entry = Item::library_entry(kind);
    match rows.iter_mut().find(|r| r.id == row_id) {
        Some(row) => row.items.insert(0, entry),
        None => rows.push(Row {
            id: format!("library-{kind}"),
            title: entry.title.clone(),
            card_style: CardStyle::Poster,
            priority: 0,
            items: vec![entry],
        }),
    }
    rows
}

/// The rows `section` shows, in the backend's order. Empty rows are dropped, as a
/// heading over nothing can't be focused or explained.
pub fn section_rows(rows: &[Row], section: Section) -> Vec<Row> {
    let picked: Vec<Row> = match section {
        Section::Home => rows.iter().filter(|r| r.id != "apps").cloned().collect(),
        Section::Apps => rows.iter().filter(|r| r.id == "apps").cloned().collect(),
        Section::Games => rows
            .iter()
            .filter(|r| r.id == "games")
            .cloned()
            .map(|mut row| {
                // Trailing on Home, where the games come first; here it's the way in.
                if let Some(at) = row.items.iter().position(Item::is_browse_entry) {
                    let entry = row.items.remove(at);
                    row.items.insert(0, entry);
                }
                row
            })
            .collect(),
        Section::Movies => {
            let rows = rows
                .iter()
                .filter_map(|r| match r.id.as_str() {
                    "continue-watching" => Some(filtered(r, ItemType::Movie)),
                    "recently-added-movies" | "upcoming-movies" => Some(r.clone()),
                    id if id.starts_with("genre:") => Some(filtered(r, ItemType::Movie)),
                    _ => None,
                })
                .collect();
            with_entry(rows, "recently-added-movies", "movie")
        }
        Section::Tv => {
            let rows = rows
                .iter()
                .filter_map(|r| match r.id.as_str() {
                    "continue-watching" => Some(filtered(r, ItemType::Episode)),
                    "up-next" | "recently-added-episodes" | "upcoming-episodes" => Some(r.clone()),
                    id if id.starts_with("genre:") => Some(filtered(r, ItemType::Series)),
                    _ => None,
                })
                .collect();
            with_entry(rows, "recently-added-episodes", "series")
        }
    };
    picked.into_iter().filter(|r| !r.items.is_empty()).collect()
}
