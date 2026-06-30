#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod input;

fn main() {
    // home-player-shell-core is wired here in Task 8a; reference the crate to
    // keep the workspace dependency active during scaffolding.
    let _profiles_path = home_player_shell_core::bridge::profiles::default_profiles_path();

    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running home-player-shell");
}
