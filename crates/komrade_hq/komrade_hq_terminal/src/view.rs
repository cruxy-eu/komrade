//! What the window shows of a terminal, as plain values.

use std::ops::Range;
use std::sync::Arc;

use komrade_hq_shell::Zoom;
use komrade_kernel::SessionId;

use crate::colour::Rgb;
use crate::keys::OptionKey;
use crate::size::Size;

/// What the window shows of the terminals: each one that is in sight.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalsView {
    pub in_sight: Vec<ShownTerminal>,
}

impl TerminalsView {
    /// The terminal of `session`, when that is in sight.
    pub fn of(&self, session: &SessionId) -> Option<&ShownTerminal> {
        self.in_sight.iter().find(|it| it.session == *session)
    }

    /// The one that I am at.
    pub fn mine(&self) -> Option<&ShownTerminal> {
        self.in_sight.iter().find(|it| it.is_mine)
    }
}

/// The terminal of a session that is in sight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownTerminal {
    pub session: SessionId,
    /// Whether I am at it: what I type goes there.
    pub is_mine: bool,
    pub stand: Stand,
    /// How many cells there is room for, as the state was last told. The view tells it when that is not so any more.
    pub room: Option<Size>,
    /// What the session calls its window, when it says so. tmux does with `set-titles on`.
    pub title: Option<String>,
    /// How large its text is drawn. It is one size for every terminal of the window.
    pub zoom: Zoom,
    /// What the option key does: whether a key with it is the state's, or macOS makes its text.
    pub option_key: OptionKey,
    /// What was last on it. It stays while the stream is not live, so it may be old.
    pub screen: Screen,
}

/// How the stream of a terminal stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    /// It is being opened, and what I type goes nowhere yet.
    Connecting,
    Live,
    /// It is over, and is opened again only when I say so.
    Ended(End),
    /// It broke off, and the app is opening it again.
    Lost {
        reason: String,
    },
}

/// Why a terminal is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Its session is gone.
    SessionEnded,
    /// This terminal was detached from the session, which runs on.
    Detached,
    /// The session could not be shown.
    NotShown { reason: String },
}

/// The grid of a terminal: what each cell of it looks like, whatever the program wrote to get there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub size: Size,
    /// The colour of a cell that has none of its own, and of the room around the cells.
    pub background: Rgb,
    /// The rows from the top, as many as `size` says. A row that an input did not change is the same `Arc` as before,
    /// so a view can keep what it made of it.
    pub rows: Vec<Arc<Row>>,
    /// Where the cursor is, also while the program hides it: at the first cell of the character it is on. What I am
    /// making with an input method is shown there.
    pub cursor_at: Place,
    /// How the cursor looks, unless the program hides it.
    pub cursor: Option<Cursor>,
    pub selected: Option<Selected>,
}

impl Screen {
    /// The columns of `row` that are selected.
    pub fn selected_in(&self, row: usize) -> Option<Range<usize>> {
        let Selected { from, to } = self.selected?;
        if !(from.row..=to.row).contains(&row) {
            return None;
        }
        let start = if row == from.row { from.column } else { 0 };
        let end = if row == to.row {
            to.column + 1
        } else {
            usize::from(self.size.columns())
        };
        Some(start..end)
    }
}

/// One row of cells, as many as the terminal has columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
}

impl Row {
    /// What it says, without the blanks at its end.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for cell in &self.cells {
            if cell.width != Width::RestOfWide {
                text.push(cell.character);
                text.extend(&cell.marks);
            }
        }
        text.truncate(text.trim_end().len());
        text
    }
}

/// One cell. Its colours are the ones to draw: reversed, faint and hidden text is worked out already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// What it shows, a space for an empty cell.
    pub character: char,
    /// What is drawn over that character, such as an accent.
    pub marks: Vec<char>,
    pub width: Width,
    pub foreground: Rgb,
    pub background: Rgb,
    pub style: Style,
}

/// How many cells a character takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    Narrow,
    /// This cell and the one after it.
    Wide,
    /// The cell after a wide character. It shows nothing itself.
    RestOfWide,
}

/// How the character of a cell is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
    pub underline: Option<Underline>,
}

/// The line under a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Underline {
    pub shape: UnderlineShape,
    pub colour: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnderlineShape {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// How the cursor looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub shape: CursorShape,
    pub colour: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// A filled cell.
    Block,
    /// The border of a cell: the keys are elsewhere, or the program asked for it.
    Hollow,
    Underline,
    Beam,
}

/// A cell, by its row and its column from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub row: usize,
    pub column: usize,
}

/// What I selected: from one cell up to and with another, along the rows as text runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selected {
    pub from: Place,
    pub to: Place,
}
