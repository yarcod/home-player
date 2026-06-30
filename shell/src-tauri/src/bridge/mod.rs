pub mod desktop;
pub mod gpu_picker;
pub mod inject;
pub mod os_launcher;

// Re-export the canonical cross-plan bridge contract from core.
pub use home_player_shell_core::bridge::{
    Action, Bridge, BridgeError, OsLauncher, ProfileStore, CAPABILITIES,
};

// Re-export the profiles module so `crate::bridge::profiles::is_valid_profile` works.
pub use home_player_shell_core::bridge::profiles;

pub use desktop::{select_bridge, DesktopBridge};

/// Opens a native picker and returns the chosen GPU profile id, or None if cancelled.
/// Behind a trait so command logic is testable without a real dialog.
pub trait GpuPicker: Send + Sync {
    fn pick(&self, game_id: &str, current: Option<&str>) -> Option<String>;
}
