#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    /// Opens the detail overlay for the focused item (spec R7). Does not move focus.
    Info,
    /// Media transport, not navigation. It lives in this vocabulary so a
    /// remote's play/pause key can reach the app down the channel the shell
    /// already uses, rather than needing a second one.
    PlayPause,
    /// Straight back to the homescreen from wherever you are: every layer
    /// closed, Home section, focus at its start. Unlike Back it never unwinds
    /// one step at a time, and pressing it again changes nothing.
    Home,
    /// The remote's ≡ key: a menu of what can be done with the focused thing,
    /// as a right click would give on a desktop.
    Menu,
    /// The remote's voice key went down: open search and listen.
    Voice,
    /// The voice key came back up: stop listening and search what was said.
    VoiceEnd,
}

impl Direction {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            "left" => Some(Direction::Left),
            "right" => Some(Direction::Right),
            "select" => Some(Direction::Select),
            "back" => Some(Direction::Back),
            "info" => Some(Direction::Info),
            "play_pause" => Some(Direction::PlayPause),
            "home" => Some(Direction::Home),
            "menu" => Some(Direction::Menu),
            "voice" => Some(Direction::Voice),
            "voice-end" => Some(Direction::VoiceEnd),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub row: usize,
    pub col: usize,
    pub on_hero: bool,
}

#[derive(Debug, Clone)]
pub struct Grid {
    row_lengths: Vec<usize>,
}

impl Grid {
    pub fn new(row_lengths: Vec<usize>) -> Self {
        Self { row_lengths }
    }

    /// The per-row item counts this grid was built from.
    pub fn rows(&self) -> Vec<usize> {
        self.row_lengths.clone()
    }

    fn last_col(&self, row: usize) -> usize {
        self.row_lengths.get(row).copied().unwrap_or(0).saturating_sub(1)
    }

    fn row_count(&self) -> usize {
        self.row_lengths.len()
    }
}

/// Highest index the hero's controls can hold: Play (0), More info (1).
pub const HERO_LAST_BUTTON: usize = 1;

/// Pure focus transition. Hero is the topmost target (on_hero=true).
/// Select/Back/Info/PlayPause/Home/Menu/Voice do not move focus (the App layer acts on them).
pub fn move_focus(grid: &Grid, focus: Focus, dir: Direction) -> Focus {
    match dir {
        Direction::Select
        | Direction::Back
        | Direction::Info
        | Direction::PlayPause
        | Direction::Home
        | Direction::Menu
        | Direction::Voice
        | Direction::VoiceEnd => focus,
        // On the hero these change slide, which the App layer handles.
        Direction::Left => {
            if focus.on_hero {
                focus
            } else {
                Focus { col: focus.col.saturating_sub(1), ..focus }
            }
        }
        Direction::Right => {
            if focus.on_hero {
                focus
            } else {
                let max = grid.last_col(focus.row);
                Focus { col: (focus.col + 1).min(max), ..focus }
            }
        }
        Direction::Up => {
            if focus.on_hero {
                // More info sits above Play, as Left and Right are taken.
                Focus { col: HERO_LAST_BUTTON, ..focus }
            } else if focus.row == 0 {
                // Reset the column: it indexes row items on the way in and
                // hero buttons on the way out, and column 7 of a long row is
                // not a button the hero has.
                Focus { on_hero: true, col: 0, row: 0 }
            } else {
                let new_row = focus.row - 1;
                Focus { row: new_row, col: focus.col.min(grid.last_col(new_row)), on_hero: false }
            }
        }
        Direction::Down => {
            if focus.on_hero && focus.col > 0 {
                return Focus { col: 0, ..focus };
            }
            if grid.row_count() == 0 {
                return focus;
            }
            if focus.on_hero {
                Focus { row: 0, col: 0, on_hero: false }
            } else {
                let new_row = (focus.row + 1).min(grid.row_count() - 1);
                Focus { row: new_row, col: focus.col.min(grid.last_col(new_row)), on_hero: false }
            }
        }
    }
}
