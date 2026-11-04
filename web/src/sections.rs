//! What each entry on the side rail leads to.
//!
//! Home and Apps are views of the one set of rows the backend sends, so the focus
//! grid, the hero and the page can never disagree about what they hold. Movies, TV
//! and Games open their whole list, Settings has its own screen, and Desktop leaves
//! the app altogether.

use crate::model::Row;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Home,
    Movies,
    Tv,
    Games,
    Apps,
    HomeAssistant,
    Settings,
    Desktop,
}

pub const SECTIONS: [Section; 8] = [
    Section::Home,
    Section::Movies,
    Section::Tv,
    Section::Games,
    Section::Apps,
    Section::HomeAssistant,
    Section::Settings,
    Section::Desktop,
];

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Home => "Home",
            Section::Movies => "Movies",
            Section::Tv => "TV",
            Section::Games => "Games",
            Section::Apps => "Apps",
            Section::HomeAssistant => "Home Assistant",
            Section::Settings => "Settings",
            Section::Desktop => "Desktop",
        }
    }

    /// The list this opens, if it opens one. The inner `None` is the game catalogue.
    pub fn list_kind(self) -> Option<Option<&'static str>> {
        match self {
            Section::Movies => Some(Some("movie")),
            Section::Tv => Some(Some("series")),
            Section::Games => Some(None),
            _ => None,
        }
    }

    /// The entry a list of `kind` belongs under, so the rail shows where you are
    /// however you got there.
    pub fn of_list(kind: Option<&str>) -> Section {
        match kind {
            Some("movie") => Section::Movies,
            Some(_) => Section::Tv,
            None => Section::Games,
        }
    }

    /// What an empty section says, rather than showing a blank page.
    pub fn empty_message(self) -> &'static str {
        match self {
            Section::Apps => "No apps yet. Add the ones you want under apps in the config.",
            _ => "Nothing to show yet. Check that Jellyfin is reachable.",
        }
    }
}

/// The rows `section` shows, in the backend's order. Empty rows are dropped, as a
/// heading over nothing can't be focused or explained.
pub fn section_rows(rows: &[Row], section: Section) -> Vec<Row> {
    let keep = |row: &&Row| match section {
        Section::Home => row.id != "apps",
        Section::Apps => row.id == "apps",
        _ => false,
    };
    rows.iter().filter(keep).filter(|r| !r.items.is_empty()).cloned().collect()
}
