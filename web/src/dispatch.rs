use crate::bridge;
use crate::model::{Action, ActionType};

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    PlayVideo(String),
    OpenDetails(String),
    Native,
}

/// Dispatch table per spec R5:
/// `url` -> play in <video>/hls.js; `details` -> open the detail overlay;
/// `exec`/`dbus`/`moonlight` -> hand to the native bridge.
pub fn classify(action: &Action) -> Intent {
    match action.action_type {
        ActionType::Url => Intent::PlayVideo(action.value.clone()),
        ActionType::Details => Intent::OpenDetails(action.value.clone()),
        ActionType::Exec | ActionType::Dbus | ActionType::Moonlight => Intent::Native,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DispatchOutcome {
    Play(String),
    Details(String),
    Launched,
}

/// Resolve a selection: play video in-app, open the detail overlay,
/// or hand a native action to the shell bridge.
pub async fn dispatch(action: &Action) -> Result<DispatchOutcome, String> {
    match classify(action) {
        Intent::PlayVideo(url) => Ok(DispatchOutcome::Play(url)),
        Intent::OpenDetails(id) => Ok(DispatchOutcome::Details(id)),
        Intent::Native => {
            bridge::launch_unheld(action).await?;
            Ok(DispatchOutcome::Launched)
        }
    }
}
