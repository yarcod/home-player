pub mod cec;
pub mod forward;
#[cfg(target_os = "linux")]
pub mod gamepad;

pub use forward::{js_call, InputSink};
pub use home_player_shell_core::input::InputEvent;
