pub mod desktop;
pub mod inject;
pub mod os_launcher;

// Re-export the canonical cross-plan bridge contract from core.
pub use home_player_shell_core::bridge::{Action, Bridge, BridgeError, OsLauncher, CAPABILITIES};

pub use desktop::{select_bridge, DesktopBridge};
