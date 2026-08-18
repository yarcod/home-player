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

/// Pure focus transition. Hero is the topmost target (on_hero=true).
/// Select/Back/Info do not move focus (the App layer acts on them).
pub fn move_focus(grid: &Grid, focus: Focus, dir: Direction) -> Focus {
    match dir {
        Direction::Select | Direction::Back | Direction::Info => focus,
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
                focus
            } else if focus.row == 0 {
                Focus { on_hero: true, ..focus }
            } else {
                let new_row = focus.row - 1;
                Focus { row: new_row, col: focus.col.min(grid.last_col(new_row)), on_hero: false }
            }
        }
        Direction::Down => {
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
