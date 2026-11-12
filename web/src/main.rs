use home_player_web::components::system_overlay::{is_overlay_view, SystemOverlay};
use home_player_web::components::volume_bar::LiveVolumeBar;
use home_player_web::App;
use leptos::*;

fn main() {
    console_error_panic_hook::set_once();
    home_player_web::i18n::init(&home_player_web::config::backend_base_url());
    // The shell's overlay window loads this same page to be its menus.
    if is_overlay_view() {
        mount_to_body(SystemOverlay);
    } else {
        mount_to_body(App);
    }
    // Both windows show the receiver's volume: the homescreen when it is in
    // front, the overlay over anything else.
    mount_to_body(LiveVolumeBar);
}
