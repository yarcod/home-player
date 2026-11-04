use home_player_web::components::system_overlay::{is_overlay_view, SystemOverlay};
use home_player_web::App;
use leptos::*;

fn main() {
    console_error_panic_hook::set_once();
    // The shell's overlay window loads this same page to be its menus.
    if is_overlay_view() {
        mount_to_body(SystemOverlay);
    } else {
        mount_to_body(App);
    }
}
