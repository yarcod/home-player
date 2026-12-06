use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionType {
    Url,
    Exec,
    Dbus,
    Moonlight,
    Details,
}

impl ActionType {
    pub fn as_value(&self) -> &'static str {
        match self {
            ActionType::Url => "url",
            ActionType::Exec => "exec",
            ActionType::Dbus => "dbus",
            ActionType::Moonlight => "moonlight",
            ActionType::Details => "details",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Action {
    #[serde(rename = "type")]
    pub action_type: ActionType,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemType {
    Episode,
    Movie,
    Game,
    App,
    Upcoming,
    Series,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub enum CardStyle {
    #[serde(rename = "poster")]
    Poster,
    #[serde(rename = "landscape")]
    Landscape,
    #[serde(rename = "landscape-inset")]
    LandscapeInset,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(rename = "type")]
    pub item_type: ItemType,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub poster_url: Option<String>,
    #[serde(default)]
    pub logo_url: Option<String>,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub metadata: serde_json::Value,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Row {
    pub id: String,
    pub title: String,
    /// Names `title` in the translations; absent for rows the user named.
    #[serde(default)]
    pub title_key: Option<String>,
    pub card_style: CardStyle,
    pub priority: i32,
    #[serde(default)]
    pub items: Vec<Item>,
}

/// The `/ws` message is a lightweight REFETCH SIGNAL only (spec R6): `{type:"rows_updated"}`.
/// It carries NO row payload; receivers re-fetch `GET /rows` with their own capability header.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct RowsUpdated {
    #[serde(rename = "type")]
    pub msg_type: String,
}

/// Live progress of a game launch, pushed over `/ws` as `{type:"launch_session",...}`.
/// `reason` and `action` may arrive explicitly `null` or be absent entirely; `blocked_by` defaults to empty
/// even though our backend always sends it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LaunchSession {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub item_id: String,
    pub phase: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub blocked_by: Vec<String>,
    #[serde(default)]
    pub action: Option<Action>,
    /// The GPU share the claim is for (`Q-8C`, …).
    #[serde(default)]
    pub profile: Option<String>,
    /// When the backend lets go of a claim kept after Back, in epoch seconds.
    /// Only the vm's current owner carries one.
    #[serde(default)]
    pub release_at: Option<f64>,
}

/// The trailing card on the games row that opens the owned catalogue.
///
/// It is a real `Item` rather than an extra element in the row's markup so
/// that focus, arrow navigation, click and Select all treat it like any other
/// card. Modelling it as decoration is what made it unreachable by keyboard:
/// the focus grid is built from `row.items`, so anything outside that list has
/// no coordinate to land on.
pub const BROWSE_ITEM_ID: &str = "browse:library";

/// Prefix of the sentinels that open the whole list of movies or of series.

/// Prefix of the sentinel that opens the requests overflow. The backend
/// appends `:{row_id}` so movies and series each get their own.
pub const REQUESTS_OVERFLOW_PREFIX: &str = "requests:overflow";

impl Item {
    pub fn browse_entry() -> Item {
        Item {
            id: BROWSE_ITEM_ID.to_string(),
            title: crate::i18n::t::browse_entry_title(),
            subtitle: Some(crate::i18n::t::browse_entry_subtitle()),
            item_type: ItemType::Game,
            image_url: None,
            poster_url: None,
            logo_url: None,
            progress: None,
            metadata: serde_json::Value::Null,
            action: Action {
                action_type: ActionType::Details,
                value: BROWSE_ITEM_ID.to_string(),
            },
        }
    }

    pub fn is_browse_entry(&self) -> bool {
        self.id == BROWSE_ITEM_ID
    }

    /// The Jellyfin id of the series this opens or belongs to.
    pub fn series_id(&self) -> Option<&str> {
        match self.item_type {
            ItemType::Series => self.id.strip_prefix("jellyfin:series:"),
            _ => self.metadata_str("series_id"),
        }
    }

    pub fn is_requests_overflow(&self) -> bool {
        self.id.starts_with(REQUESTS_OVERFLOW_PREFIX)
    }

    /// Which media the overflow covers, from the row it was appended to.
    pub fn overflow_media(&self) -> &str {
        match self.metadata.get("row_id").and_then(|v| v.as_str()) {
            Some("upcoming-episodes") => "series",
            _ => "movie",
        }
    }
}

/// One install job as game-sync reports it. Only the identity and state are
/// guaranteed; everything else is absent until the installer says otherwise,
/// and `percent` stays None when progress output could not be parsed.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct InstallJob {
    pub job_id: String,
    pub game_id: String,
    pub state: String,
    #[serde(default)]
    pub percent: Option<f64>,
    #[serde(default)]
    pub bytes_done: Option<u64>,
    #[serde(default)]
    pub bytes_total: Option<u64>,
    #[serde(default)]
    pub eta: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    /// Steam does its own downloading, and has no unattended way to stop one.
    #[serde(default = "default_cancellable")]
    pub cancellable: bool,
}

fn default_cancellable() -> bool {
    true
}

impl InstallJob {
    /// Whether this job still has work ahead of it.
    pub fn is_running(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "downloading" | "verifying")
    }
}

/// How far an incoming film or series has got, from Radarr's or Sonarr's queue.
///
/// `state` is one of `downloading`, `queued`, `stalled`, `importing` or
/// `blocked` (finished, but waiting for a person to import it by hand).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Download {
    pub state: String,
    #[serde(default)]
    pub percent: Option<f64>,
    #[serde(default)]
    pub seconds_left: Option<u64>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Every download in flight, pushed over `/ws` as `{type:"downloads",items:{…}}`
/// whenever any of it changes. Keyed by title identity, see [`Item::identity`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DownloadsMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub items: std::collections::HashMap<String, Download>,
}

/// Live install progress, pushed over `/ws` as `{type:"install_job",...}`.
/// Deliberately the same shape family as [`LaunchSession`] so the app handles
/// "a long operation is progressing" one way rather than two.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct InstallJobMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub item_id: String,
    #[serde(flatten)]
    pub job: InstallJob,
}

impl Item {
    fn metadata_str(&self, key: &str) -> Option<&str> {
        self.metadata.get(key)?.as_str()
    }

    /// The key the backend merges incoming titles on, and keys download
    /// progress by: TVDB first (a series), then TMDB.
    pub fn identity(&self) -> Option<String> {
        let id = |k: &str| self.metadata.get(k).filter(|v| !v.is_null()).map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        });
        id("tvdb_id").map(|v| format!("tvdb:{v}")).or_else(|| id("tmdb_id").map(|v| format!("tmdb:{v}")))
    }

    /// Download progress as of when the rows were fetched.
    pub fn download(&self) -> Option<Download> {
        serde_json::from_value(self.metadata.get("download")?.clone()).ok()
    }

    /// game-sync's install state: `installed`, `not_installed`, `installing`, …
    pub fn install_state(&self) -> Option<&str> {
        self.metadata_str("state")
    }

    /// The id to report once this arrival's send-off has played.
    ///
    /// `Some` only when the backend both tagged the item for celebration and
    /// gave it a key: a tag without a key could never be retired, so the card
    /// stays quiet rather than replaying the same goodbye on every load.
    pub fn arrival_key(&self) -> Option<&str> {
        if self.metadata_str("arrival")? != "celebrate" {
            return None;
        }
        self.metadata_str("arrival_key")
    }

    /// Which store the game came from, for the browse screen's filters.
    pub fn source(&self) -> Option<&str> {
        self.metadata_str("source")
    }

    /// The install currently running for this game, if any.
    pub fn install_job(&self) -> Option<InstallJob> {
        serde_json::from_value(self.metadata.get("install")?.clone()).ok()
    }

    /// Whether to offer an Install action. A job already in flight disqualifies
    /// the game, so pressing Install twice cannot queue a duplicate.
    pub fn is_installable(&self) -> bool {
        // Only these stores have an installer to run; the rest are copied in by hand.
        matches!(self.source(), Some("steam" | "epic"))
            && self.install_state() == Some("not_installed")
            && self.install_job().map(|j| j.is_running()) != Some(true)
    }

    /// A copy of this item carrying `job` as its install state.
    ///
    /// `GET /games` only reports jobs that are still running, so a terminal
    /// one reaches the client over the WebSocket instead. Grafting it on here
    /// keeps every component reading install state from one place.
    pub fn with_install_job(&self, job: &InstallJob) -> Item {
        let mut next = self.clone();
        if let Some(map) = next.metadata.as_object_mut() {
            if let Ok(value) = serde_json::to_value(job) {
                map.insert("install".to_string(), value);
            }
        }
        next
    }
}

/// The receiver's volume, pushed over `/ws` as `{type:"receiver_volume",...}`
/// after each volume press. `level` is Home Assistant's 0-1.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
pub struct ReceiverVolume {
    pub level: f64,
    pub muted: bool,
    /// The safe limit on the same 0-1 scale, when one is set.
    #[serde(default)]
    pub limit: Option<f64>,
    /// A step up was refused because it would pass the limit.
    #[serde(default)]
    pub at_limit: bool,
}
