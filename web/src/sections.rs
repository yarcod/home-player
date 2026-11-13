//! What each entry on the side rail leads to.
//!
//! Home and Apps are views of the one set of rows the backend sends, so the focus
//! grid, the hero and the page can never disagree about what they hold. Movies, TV
//! and Games open their whole list, Settings has its own screen, and Desktop leaves
//! the app altogether.

use crate::i18n::t;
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
    /// The name in the current language. Read it inside a closure to follow a change.
    pub fn label(self) -> String {
        match self {
            Section::Home => t::home_section_home(),
            Section::Movies => t::home_section_movies(),
            Section::Tv => t::home_section_tv(),
            Section::Games => t::home_section_games(),
            Section::Apps => t::home_section_apps(),
            Section::HomeAssistant => t::home_section_home_assistant(),
            Section::Settings => t::home_section_settings(),
            Section::Desktop => t::home_section_desktop(),
        }
    }

    /// A name that is the same in every language, for test ids.
    pub fn slug(self) -> &'static str {
        match self {
            Section::Home => "home",
            Section::Movies => "movies",
            Section::Tv => "tv",
            Section::Games => "games",
            Section::Apps => "apps",
            Section::HomeAssistant => "home-assistant",
            Section::Settings => "settings",
            Section::Desktop => "desktop",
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
    pub fn empty_message(self) -> String {
        match self {
            Section::Apps => t::home_empty_apps(),
            _ => t::home_empty_default(),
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
