//! Sleep, restart and shut down, for the power menu.

use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Suspend,
    Reboot,
    Poweroff,
}

impl PowerAction {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "suspend" => Some(PowerAction::Suspend),
            "reboot" => Some(PowerAction::Reboot),
            "poweroff" => Some(PowerAction::Poweroff),
            _ => None,
        }
    }

    /// The systemctl verb. logind lets the user at the seat do all three.
    pub fn verb(self) -> &'static str {
        match self {
            PowerAction::Suspend => "suspend",
            PowerAction::Reboot => "reboot",
            PowerAction::Poweroff => "poweroff",
        }
    }
}

pub fn run(action: PowerAction) -> Result<(), String> {
    Command::new("systemctl")
        .arg(action.verb())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("systemctl {}: {e}", action.verb()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_actions_parse() {
        for (s, a) in [
            ("suspend", PowerAction::Suspend),
            ("reboot", PowerAction::Reboot),
            ("poweroff", PowerAction::Poweroff),
        ] {
            assert_eq!(PowerAction::parse(s), Some(a));
            assert_eq!(a.verb(), s);
        }
    }

    #[test]
    fn nothing_else_reaches_systemctl() {
        assert_eq!(PowerAction::parse("halt"), None);
        assert_eq!(PowerAction::parse("suspend; rm -rf /"), None);
        assert_eq!(PowerAction::parse(""), None);
    }
}
