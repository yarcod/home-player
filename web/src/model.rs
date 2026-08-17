use serde::Deserialize;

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
}
