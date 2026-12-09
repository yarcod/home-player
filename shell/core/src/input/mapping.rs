/// Directional event vocabulary. as_str() values are the EXACT strings the
/// web UI's window.__HOMEPLAYER_INPUT__ contract expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    Info,
    /// Straight to the homescreen, from anywhere.
    Home,
    /// The remote's voice key: start listening, or finish.
    Voice,
}

impl Dir {
    pub fn as_str(&self) -> &'static str {
        match self {
            Dir::Up => "up",
            Dir::Down => "down",
            Dir::Left => "left",
            Dir::Right => "right",
            Dir::Select => "select",
            Dir::Back => "back",
            Dir::Info => "info",
            Dir::Home => "home",
            Dir::Voice => "voice",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Gamepad,
    Cec,
    Key,
}

impl Source {
    pub fn as_str(&self) -> &'static str {
        match self {
            Source::Gamepad => "gamepad",
            Source::Cec => "cec",
            Source::Key => "key",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEvent {
    pub dir: Dir,
    pub source: Source,
}

impl InputEvent {
    pub fn to_json(&self) -> String {
        // Hand-built to guarantee the exact {dir, source} key order/shape.
        format!(
            r#"{{"dir":"{}","source":"{}"}}"#,
            self.dir.as_str(),
            self.source.as_str()
        )
    }
}

// --- evdev codes (linux/input-event-codes.h) ---
// The kernel names face buttons by position, not by label.
pub const BTN_SOUTH: u16 = 0x130; // bottom face button
pub const BTN_EAST: u16 = 0x131; // right face button
pub const BTN_NORTH: u16 = 0x133; // top face button -> info (open detail overlay)
pub const BTN_MODE: u16 = 0x13c; // Guide / PS / Home -> home
pub const KEY_UP: u16 = 103;
pub const KEY_DOWN: u16 = 108;
pub const KEY_LEFT: u16 = 105;
pub const KEY_RIGHT: u16 = 106;
pub const KEY_ENTER: u16 = 28;
pub const KEY_ESC: u16 = 1;

/// Which face button confirms and which goes back, so the meaning on screen
/// matches the letter printed on the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadLayout {
    /// A on the right confirms, B at the bottom goes back: the household's
    /// 8BitDo SN30 Pro+ pads, which report positionally in X-input mode.
    Nintendo,
    /// A at the bottom confirms, B on the right goes back.
    Xbox,
}

impl GamepadLayout {
    /// `HOMEPLAYER_GAMEPAD_LAYOUT`: "xbox" or "nintendo". Unset, empty or
    /// anything else is Nintendo, the pads this box is used with.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("xbox") => GamepadLayout::Xbox,
            _ => GamepadLayout::Nintendo,
        }
    }

    fn confirm(self) -> u16 {
        match self {
            GamepadLayout::Nintendo => BTN_EAST,
            GamepadLayout::Xbox => BTN_SOUTH,
        }
    }

    fn back(self) -> u16 {
        match self {
            GamepadLayout::Nintendo => BTN_SOUTH,
            GamepadLayout::Xbox => BTN_EAST,
        }
    }
}

/// Map a gamepad key code plus current D-pad hat axis values to a Dir.
/// `dpad_x`/`dpad_y` are ABS_HAT0X / ABS_HAT0Y (-1, 0, +1); when nonzero
/// they take precedence (hat motion). Otherwise `code` is a key press, and
/// `layout` decides which face button confirms and which goes back.
pub fn map_gamepad(layout: GamepadLayout, code: u16, dpad_x: i32, dpad_y: i32) -> Option<Dir> {
    if dpad_y < 0 {
        return Some(Dir::Up);
    }
    if dpad_y > 0 {
        return Some(Dir::Down);
    }
    if dpad_x < 0 {
        return Some(Dir::Left);
    }
    if dpad_x > 0 {
        return Some(Dir::Right);
    }
    match code {
        c if c == layout.confirm() => Some(Dir::Select),
        c if c == layout.back() => Some(Dir::Back),
        KEY_ENTER => Some(Dir::Select),
        KEY_ESC => Some(Dir::Back),
        BTN_NORTH => Some(Dir::Info),
        BTN_MODE => Some(Dir::Home),
        KEY_UP => Some(Dir::Up),
        KEY_DOWN => Some(Dir::Down),
        KEY_LEFT => Some(Dir::Left),
        KEY_RIGHT => Some(Dir::Right),
        _ => None,
    }
}

// --- libcec user-control codes (cec_user_control_code) ---
pub const CEC_UP: u8 = 0x01;
pub const CEC_DOWN: u8 = 0x02;
pub const CEC_LEFT: u8 = 0x03;
pub const CEC_RIGHT: u8 = 0x04;
pub const CEC_SELECT: u8 = 0x00;
pub const CEC_EXIT: u8 = 0x0D;
pub const CEC_DISPLAY_INFORMATION: u8 = 0x35; // -> info (open detail overlay)
pub const CEC_ROOT_MENU: u8 = 0x09; // a TV remote's Home / Menu -> home

/// Map a libcec user-control keycode to a Dir.
pub fn map_cec(keycode: u8) -> Option<Dir> {
    match keycode {
        CEC_UP => Some(Dir::Up),
        CEC_DOWN => Some(Dir::Down),
        CEC_LEFT => Some(Dir::Left),
        CEC_RIGHT => Some(Dir::Right),
        CEC_SELECT => Some(Dir::Select),
        CEC_EXIT => Some(Dir::Back),
        CEC_DISPLAY_INFORMATION => Some(Dir::Info),
        CEC_ROOT_MENU => Some(Dir::Home),
        _ => None,
    }
}

// --- remote keys (linux/input-event-codes.h) ---
pub const KEY_MUTE: u16 = 113;
pub const KEY_VOLUMEDOWN: u16 = 114;
pub const KEY_VOLUMEUP: u16 = 115;
pub const KEY_POWER: u16 = 116;
/// The keyboard Menu key, which is what the remote's ≡ key sends.
pub const KEY_COMPOSE: u16 = 127;
pub const KEY_MENU: u16 = 139;
/// AC Home, the house key on an air mouse / TV-box remote.
pub const KEY_HOMEPAGE: u16 = 172;

/// The remote's voice key (KEY_VOICECOMMAND, scan 0xc00cf): one press and one
/// release, no autorepeat.
pub const KEY_VOICE: u16 = 582;

/// The right mouse button, which is what the remote's shared Back/Home key sends.
pub const BTN_RIGHT: u16 = 273;

/// The keys of a keyboard-like remote the shell reads straight from evdev.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKey {
    /// Back to the homescreen, bringing the kiosk forward if it was not.
    Home,
    /// The power menu.
    Power,
    /// The game overlay, when something other than the kiosk is in front.
    Menu,
    /// The receiver's volume, over the network.
    VolumeUp,
    VolumeDown,
    Mute,
    /// A right click, which only means something over an Android app: Android
    /// takes it as a tap, so the shared Back/Home key would otherwise never
    /// leave the app.
    RightClick,
    /// Dictation: the web UI listens, or an Android app is typed into.
    Voice,
}

impl RemoteKey {
    /// Whether holding the key down should keep acting. Only volume does:
    /// opening a menu repeatedly, or going home repeatedly, is never wanted.
    pub fn repeats(self) -> bool {
        matches!(self, RemoteKey::VolumeUp | RemoteKey::VolumeDown)
    }
}

/// Only these keys: everything else such a remote sends reaches the web UI
/// as ordinary key and mouse events while the kiosk has focus, and reading it
/// here too would deliver it twice. These are the ones that must work while
/// the kiosk is not in front, or that must not reach the desktop at all.
pub fn map_remote_key(code: u16) -> Option<RemoteKey> {
    match code {
        KEY_HOMEPAGE => Some(RemoteKey::Home),
        KEY_POWER => Some(RemoteKey::Power),
        KEY_COMPOSE | KEY_MENU => Some(RemoteKey::Menu),
        KEY_VOLUMEUP => Some(RemoteKey::VolumeUp),
        KEY_VOLUMEDOWN => Some(RemoteKey::VolumeDown),
        KEY_MUTE => Some(RemoteKey::Mute),
        BTN_RIGHT => Some(RemoteKey::RightClick),
        KEY_VOICE => Some(RemoteKey::Voice),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_strings_are_exact_contract() {
        assert_eq!(Dir::Up.as_str(), "up");
        assert_eq!(Dir::Down.as_str(), "down");
        assert_eq!(Dir::Left.as_str(), "left");
        assert_eq!(Dir::Right.as_str(), "right");
        assert_eq!(Dir::Select.as_str(), "select");
        assert_eq!(Dir::Back.as_str(), "back");
        assert_eq!(Dir::Info.as_str(), "info");
        assert_eq!(Dir::Home.as_str(), "home");
    }

    #[test]
    fn dir_voice_string() {
        assert_eq!(Dir::Voice.as_str(), "voice");
    }

    #[test]
    fn voice_key_maps() {
        assert_eq!(map_remote_key(KEY_VOICE), Some(RemoteKey::Voice));
        assert_eq!(KEY_VOICE, 582);
        assert!(!RemoteKey::Voice.repeats());
    }

    #[test]
    fn source_strings_are_exact_contract() {
        assert_eq!(Source::Gamepad.as_str(), "gamepad");
        assert_eq!(Source::Cec.as_str(), "cec");
        assert_eq!(Source::Key.as_str(), "key");
    }

    #[test]
    fn event_json_matches_shared_shape() {
        let e = InputEvent { dir: Dir::Left, source: Source::Cec };
        assert_eq!(e.to_json(), r#"{"dir":"left","source":"cec"}"#);
    }

    #[test]
    fn gamepad_dpad_hat_takes_precedence() {
        assert_eq!(map_gamepad(GamepadLayout::Xbox, 0, 0, -1), Some(Dir::Up));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, 0, 0, 1), Some(Dir::Down));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, 0, -1, 0), Some(Dir::Left));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, 0, 1, 0), Some(Dir::Right));
    }

    #[test]
    fn xbox_layout_confirms_with_the_bottom_button() {
        let x = GamepadLayout::Xbox;
        assert_eq!(map_gamepad(x, BTN_SOUTH, 0, 0), Some(Dir::Select));
        assert_eq!(map_gamepad(x, BTN_EAST, 0, 0), Some(Dir::Back));
        assert_eq!(map_gamepad(x, BTN_NORTH, 0, 0), Some(Dir::Info));
    }

    #[test]
    fn nintendo_layout_confirms_with_a_on_the_right() {
        // An 8BitDo SN30 Pro+ in X-input mode: A (right) is BTN_EAST,
        // B (bottom) is BTN_SOUTH. The labels decide, not the position.
        let n = GamepadLayout::Nintendo;
        assert_eq!(map_gamepad(n, BTN_EAST, 0, 0), Some(Dir::Select));
        assert_eq!(map_gamepad(n, BTN_SOUTH, 0, 0), Some(Dir::Back));
        assert_eq!(map_gamepad(n, BTN_NORTH, 0, 0), Some(Dir::Info));
        assert_eq!(map_gamepad(n, BTN_MODE, 0, 0), Some(Dir::Home));
        // A keyboard's Enter and Esc mean the same whatever the pads are.
        assert_eq!(map_gamepad(n, KEY_ENTER, 0, 0), Some(Dir::Select));
        assert_eq!(map_gamepad(n, KEY_ESC, 0, 0), Some(Dir::Back));
    }

    #[test]
    fn layout_setting() {
        assert_eq!(GamepadLayout::from_setting(None), GamepadLayout::Nintendo);
        assert_eq!(GamepadLayout::from_setting(Some("nintendo")), GamepadLayout::Nintendo);
        assert_eq!(GamepadLayout::from_setting(Some("xbox")), GamepadLayout::Xbox);
        assert_eq!(GamepadLayout::from_setting(Some(" XBOX ")), GamepadLayout::Xbox);
        assert_eq!(GamepadLayout::from_setting(Some("")), GamepadLayout::Nintendo);
        assert_eq!(GamepadLayout::from_setting(Some("sega")), GamepadLayout::Nintendo);
    }

    #[test]
    fn gamepad_arrow_keys() {
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_UP, 0, 0), Some(Dir::Up));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_DOWN, 0, 0), Some(Dir::Down));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_LEFT, 0, 0), Some(Dir::Left));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_RIGHT, 0, 0), Some(Dir::Right));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_ENTER, 0, 0), Some(Dir::Select));
        assert_eq!(map_gamepad(GamepadLayout::Xbox, KEY_ESC, 0, 0), Some(Dir::Back));
    }

    #[test]
    fn gamepad_unknown_code_is_none() {
        assert_eq!(map_gamepad(GamepadLayout::Xbox, 9999, 0, 0), None);
    }

    #[test]
    fn cec_codes_map_to_dirs() {
        assert_eq!(map_cec(CEC_UP), Some(Dir::Up));
        assert_eq!(map_cec(CEC_DOWN), Some(Dir::Down));
        assert_eq!(map_cec(CEC_LEFT), Some(Dir::Left));
        assert_eq!(map_cec(CEC_RIGHT), Some(Dir::Right));
        assert_eq!(map_cec(CEC_SELECT), Some(Dir::Select));
        assert_eq!(map_cec(CEC_EXIT), Some(Dir::Back));
        assert_eq!(map_cec(CEC_DISPLAY_INFORMATION), Some(Dir::Info));
    }

    #[test]
    fn cec_unknown_code_is_none() {
        assert_eq!(map_cec(0xFF), None);
    }

    #[test]
    fn gamepad_guide_button_is_home() {
        assert_eq!(map_gamepad(GamepadLayout::Xbox, BTN_MODE, 0, 0), Some(Dir::Home));
    }

    #[test]
    fn cec_root_menu_is_home() {
        assert_eq!(map_cec(CEC_ROOT_MENU), Some(Dir::Home));
    }

    #[test]
    fn remote_keys() {
        assert_eq!(map_remote_key(KEY_HOMEPAGE), Some(RemoteKey::Home));
        assert_eq!(map_remote_key(KEY_POWER), Some(RemoteKey::Power));
        assert_eq!(map_remote_key(KEY_COMPOSE), Some(RemoteKey::Menu));
        assert_eq!(map_remote_key(KEY_MENU), Some(RemoteKey::Menu));
        assert_eq!(map_remote_key(KEY_VOLUMEUP), Some(RemoteKey::VolumeUp));
        assert_eq!(map_remote_key(KEY_VOLUMEDOWN), Some(RemoteKey::VolumeDown));
        assert_eq!(map_remote_key(KEY_MUTE), Some(RemoteKey::Mute));
    }

    #[test]
    fn only_volume_repeats() {
        assert!(RemoteKey::VolumeUp.repeats());
        assert!(RemoteKey::VolumeDown.repeats());
        assert!(!RemoteKey::Mute.repeats());
        assert!(!RemoteKey::Power.repeats());
        assert!(!RemoteKey::Menu.repeats());
        assert!(!RemoteKey::Home.repeats());
    }

    #[test]
    fn remote_reader_leaves_other_keys_to_the_webview() {
        // Read past the webview, these would arrive twice while it has focus.
        assert_eq!(map_remote_key(KEY_UP), None);
        assert_eq!(map_remote_key(KEY_ENTER), None);
        assert_eq!(map_remote_key(KEY_ESC), None);
    }
}
