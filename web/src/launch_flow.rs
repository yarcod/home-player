use crate::model::LaunchSession;

/// What the caller should do with an incoming `launch_session` WS message,
/// given which item (if any) is the currently active launch.
///
/// Spec (GPU orchestration launch wiring, defect fixes):
/// - A message for any item other than the active one is a stale/redelivered
///   message from a previous launch and must be dropped entirely (`Ignore`).
/// - A `ready` message carrying an action for the active item means the VM
///   is up: dispatch it via the bridge exactly once (`Dispatch`).
/// - A `failed` message for the active item is terminal: show it to the user,
///   but the caller must also clear the active item afterwards so that any
///   later stray message for it is ignored (`ShowTerminal`).
/// - Anything else for the active item (progress steps, `pending_confirmation`,
///   or `ready` without an action) is shown as-is (`Show`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMsgAction {
    Ignore,
    Show,
    ShowTerminal,
    Dispatch,
}

/// Pure classifier for `on_launch` WS messages. See `LaunchMsgAction` for the
/// full behavior contract.
pub fn classify_launch_msg(active: Option<&str>, session: &LaunchSession) -> LaunchMsgAction {
    match active {
        Some(id) if id == session.item_id => {
            if session.phase == "ready" && session.action.is_some() {
                LaunchMsgAction::Dispatch
            } else if session.phase == "failed" {
                LaunchMsgAction::ShowTerminal
            } else {
                LaunchMsgAction::Show
            }
        }
        _ => LaunchMsgAction::Ignore,
    }
}
