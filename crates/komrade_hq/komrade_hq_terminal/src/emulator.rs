//! The terminal emulator: bytes in, a grid out.
//!
//! It is `alacritty_terminal`, and this is the one module that names it, so another emulator is another version of
//! this file. What it does with a process, a file and a thread is not used: only its grid and its parser are.
//!
//! It keeps no lines that scrolled off the screen. What it talks to is tmux, which draws on the whole screen and keeps
//! the history of each pane itself: a history here would start at the attach, and mix the panes, the windows and
//! the status line that were drawn since. So a wheel goes to tmux, which scrolls through its own.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::{Cell as TermCell, Flags};
use alacritty_terminal::term::{ClipboardType, Config, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{self, Color, NamedColor, Processor, Timeout};

use crate::colour::{Palette, Rgb};
use crate::modes::{Modes, MouseEncoding, MouseReports};
use crate::mouse::{Half, Pointed};
use crate::size::Size;
use crate::state::KeysAt;
use crate::view::{
    Cell, Cursor, CursorShape, Place, Row, Screen, Selected, Style, Underline, UnderlineShape,
    Width,
};

/// One terminal.
pub(crate) struct Emulator {
    term: Term<Heard>,
    parser: Processor<Update>,
    heard: Heard,
    palette: Palette,
    size: Size,
    title: Option<String>,
    /// The rows as they were last drawn.
    rows: Vec<Arc<Row>>,
    /// How often they were drawn.
    #[cfg(test)]
    pub draws: usize,
}

/// What a program wants of the terminal, next to what it draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// It asked something, and these bytes are the answer.
    Answer(Vec<u8>),
    /// It put this text on the clipboard.
    Copy(String),
}

/// What a selection is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectBy {
    Character,
    Word,
    Row,
}

/// What the emulator says while it reads.
#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<Event>>>);

impl EventListener for Heard {
    fn send_event(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}

/// An update that the program wants to be seen whole: what it writes is held until its end, or for a while at most.
/// The emulator would ask the clock for that while, so it is only noted here.
#[derive(Default)]
struct Update {
    at_most: Option<Duration>,
    /// How many began, so that one after another is not taken for the same.
    begun: u64,
}

impl Timeout for Update {
    fn set_timeout(&mut self, duration: Duration) {
        self.at_most = Some(duration);
        self.begun += 1;
    }

    fn clear_timeout(&mut self) {
        self.at_most = None;
    }

    fn pending_timeout(&self) -> bool {
        self.at_most.is_some()
    }
}

/// An update whose end did not come yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeldUpdate {
    pub number: u64,
    /// How long it is held at most, from when it began.
    pub at_most: Duration,
}

/// A size as the emulator asks for it.
struct Cells(Size);

impl Dimensions for Cells {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.0.rows())
    }

    fn columns(&self) -> usize {
        usize::from(self.0.columns())
    }
}

impl fmt::Debug for Emulator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Emulator")
            .field("size", &self.size)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl Emulator {
    pub fn new(size: Size, palette: Palette) -> Self {
        let heard = Heard::default();
        let config = Config {
            scrolling_history: 0,
            ..Config::default()
        };
        let mut emulator = Self {
            term: Term::new(config, &Cells(size), heard.clone()),
            parser: Processor::new(),
            heard,
            palette,
            size,
            title: None,
            rows: Vec::new(),
            #[cfg(test)]
            draws: 0,
        };
        emulator.draw();
        emulator
    }

    /// Reads what the program wrote. However much it is, the rows are drawn once, after all of it.
    pub fn read(&mut self, bytes: &[u8]) -> Vec<Wanted> {
        self.change(|it| it.parser.advance(&mut it.term, bytes));
        self.all_wanted()
    }

    /// Shows an update whose end did not come in time.
    pub fn stop_waiting(&mut self) -> Vec<Wanted> {
        self.change(|it| it.parser.stop_sync(&mut it.term));
        self.all_wanted()
    }

    /// The update that is held back now.
    pub fn held(&self) -> Option<HeldUpdate> {
        let update = self.parser.sync_timeout();
        update.at_most.map(|at_most| HeldUpdate {
            number: update.begun,
            at_most,
        })
    }

    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.change(|it| {
                it.size = size;
                it.term.resize(Cells(size));
            });
        }
    }

    /// Makes `change` and draws what it changed. What I selected moves along when its rows do, and is let go of once
    /// one of them says something else: a copy would hold text that I never selected.
    fn change(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.selected_rows();
        change(self);
        self.draw();
        if before.is_some() && self.selected_rows() != before {
            self.select_nothing();
        }
    }

    /// What the rows say that the selection covers, as they were last drawn.
    fn selected_rows(&self) -> Option<Vec<String>> {
        let Selected { from, to } = self.selected()?;
        let rows = &self.rows[from.row..=to.row];
        Some(rows.iter().map(|row| row.text()).collect())
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn modes(&self) -> Modes {
        let mode = *self.term.mode();
        let mouse = [
            (TermMode::MOUSE_MOTION, MouseReports::Moves),
            (TermMode::MOUSE_DRAG, MouseReports::Drags),
            (TermMode::MOUSE_REPORT_CLICK, MouseReports::Buttons),
        ];
        Modes {
            application_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            wheel_is_arrows: mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL),
            mouse: mouse
                .into_iter()
                .find(|(asked, _)| mode.contains(*asked))
                .map(|(_, reports)| reports),
            mouse_encoding: if mode.contains(TermMode::SGR_MOUSE) {
                MouseEncoding::Sgr
            } else if mode.contains(TermMode::UTF8_MOUSE) {
                MouseEncoding::Utf8
            } else {
                MouseEncoding::Bytes
            },
        }
    }

    /// The cell nearest to `place`.
    pub fn nearest(&self, place: Place) -> Place {
        Place {
            row: place.row.min(usize::from(self.size.rows()) - 1),
            column: place.column.min(self.last_column()),
        }
    }

    fn last_column(&self) -> usize {
        usize::from(self.size.columns()) - 1
    }

    fn point(&self, at: Pointed) -> (Point, Side) {
        let place = self.nearest(at.place);
        // Beyond the end of a row is after its last cell.
        let side = match at.half {
            Half::Left if place.column == at.place.column => Side::Left,
            Half::Left | Half::Right => Side::Right,
        };
        (
            Point::new(Line(place.row as i32), Column(place.column)),
            side,
        )
    }

    pub fn select(&mut self, by: SelectBy, at: Pointed) {
        let kind = match by {
            SelectBy::Character => SelectionType::Simple,
            SelectBy::Word => SelectionType::Semantic,
            SelectBy::Row => SelectionType::Lines,
        };
        let (point, side) = self.point(at);
        self.term.selection = Some(Selection::new(kind, point, side));
    }

    /// Runs the selection on to `at`.
    pub fn select_to(&mut self, at: Pointed) {
        let (point, side) = self.point(at);
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
    }

    pub fn select_all(&mut self) {
        let first = Pointed {
            place: Place { row: 0, column: 0 },
            half: Half::Left,
        };
        let last = Pointed {
            place: Place {
                row: usize::MAX,
                column: usize::MAX,
            },
            half: Half::Right,
        };
        self.select(SelectBy::Character, first);
        self.select_to(last);
    }

    pub fn select_nothing(&mut self) {
        self.term.selection = None;
    }

    /// The first and the last cell of the selection, with the whole of a wide character that it has half of.
    fn selected_points(&self) -> Option<(Point, Point)> {
        let range = self.term.selection.as_ref()?.to_range(&self.term)?;
        let SelectionRange {
            mut start, mut end, ..
        } = range;
        // From after the last cell of a row to before the first one of the next there is nothing.
        if start > end {
            return None;
        }
        if self.flags(start).contains(Flags::WIDE_CHAR_SPACER) {
            start.column = Column(start.column.0.saturating_sub(1));
        }
        if self.flags(end).contains(Flags::WIDE_CHAR) {
            end.column = Column((end.column.0 + 1).min(self.last_column()));
        }
        Some((start, end))
    }

    fn flags(&self, at: Point) -> Flags {
        self.term.grid()[at.line][at.column].flags
    }

    fn selected(&self) -> Option<Selected> {
        let (start, end) = self.selected_points()?;
        let place = |point: Point| Place {
            row: usize::try_from(point.line.0).unwrap_or(0),
            column: point.column.0,
        };
        Some(Selected {
            from: place(start),
            to: place(end),
        })
    }

    /// Whether some of the screen is selected.
    pub fn has_selection(&self) -> bool {
        self.selected().is_some()
    }

    /// What is selected, with no line break after its last row.
    pub fn selected_text(&self) -> Option<String> {
        let (start, mut end) = self.selected_points()?;
        // The blank at the end of a row, where a wide character did not fit any more. The emulator reads the row above
        // for it, and there may be none.
        if self.flags(end).contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            if start == end {
                return None;
            }
            end.column = Column(end.column.0.saturating_sub(1));
        }
        let text = self.term.bounds_to_string(start, end);
        let text = text.trim_end_matches('\n');
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// What is on it now. Its cursor is hollow while the keys are elsewhere.
    pub fn screen(&self, keys: KeysAt) -> Screen {
        Screen {
            size: self.size,
            background: self.colour(Color::Named(NamedColor::Background)),
            rows: self.rows.clone(),
            cursor_at: self.cursor_at(),
            cursor: self.cursor(keys),
            selected: self.selected(),
        }
    }

    fn cursor(&self, keys: KeysAt) -> Option<Cursor> {
        if !self.term.mode().contains(TermMode::SHOW_CURSOR) {
            return None;
        }
        let shape = match self.term.cursor_style().shape {
            ansi::CursorShape::Hidden => return None,
            _ if keys == KeysAt::Elsewhere => CursorShape::Hollow,
            ansi::CursorShape::Block => CursorShape::Block,
            ansi::CursorShape::HollowBlock => CursorShape::Hollow,
            ansi::CursorShape::Underline => CursorShape::Underline,
            ansi::CursorShape::Beam => CursorShape::Beam,
        };
        Some(Cursor {
            shape,
            colour: self.colour(Color::Named(NamedColor::Cursor)),
        })
    }

    fn cursor_at(&self) -> Place {
        let Point { line, column } = self.term.grid().cursor.point;
        let in_a_wide_one = self.term.grid()[line][column]
            .flags
            .contains(Flags::WIDE_CHAR_SPACER);
        Place {
            row: usize::try_from(line.0).unwrap_or(0),
            column: column.0.saturating_sub(usize::from(in_a_wide_one)),
        }
    }

    /// What the program asked for in what was read.
    fn all_wanted(&mut self) -> Vec<Wanted> {
        let events = self.heard.0.take();
        events
            .into_iter()
            .filter_map(|event| self.wanted(event))
            .collect()
    }

    fn wanted(&mut self, event: Event) -> Option<Wanted> {
        match event {
            Event::PtyWrite(answer) => Some(Wanted::Answer(answer.into_bytes())),
            Event::ColorRequest(index, answer) => {
                let Rgb { red, green, blue } = self.asked_colour(index)?;
                let colour = ansi::Rgb {
                    r: red,
                    g: green,
                    b: blue,
                };
                Some(Wanted::Answer(answer(colour).into_bytes()))
            }
            // An empty one would clear my clipboard, and the primary selection of X11 is not the clipboard.
            Event::ClipboardStore(ClipboardType::Clipboard, text) if !text.is_empty() => {
                Some(Wanted::Copy(text))
            }
            Event::ClipboardStore(..) => None,
            Event::Title(title) => {
                self.title = Some(title);
                None
            }
            Event::ResetTitle => {
                self.title = None;
                None
            }
            // The clipboard is not read out to a program, and the size of a cell in pixels is the view's.
            Event::ClipboardLoad(..) | Event::TextAreaSizeRequest(_) => None,
            // Nothing of these is shown, and the last three are of a process that the emulator would run itself.
            Event::Bell
            | Event::MouseCursorDirty
            | Event::CursorBlinkingChange
            | Event::Wakeup
            | Event::Exit
            | Event::ChildExit(_) => None,
        }
    }

    /// Draws the rows that changed since the last time.
    fn draw(&mut self) {
        #[cfg(test)]
        {
            self.draws += 1;
        }
        let rows = usize::from(self.size.rows());
        let changed: Vec<usize> = match self.term.damage() {
            TermDamage::Partial(lines) if self.rows.len() == rows => {
                lines.map(|line| line.line).collect()
            }
            TermDamage::Partial(_) | TermDamage::Full => (0..rows).collect(),
        };
        self.term.reset_damage();
        self.rows.truncate(rows);
        for at in changed {
            let row = self.row(at);
            match self.rows.get_mut(at) {
                // The row of the cursor counts as changed each time.
                Some(drawn) if **drawn == row => {}
                Some(drawn) => *drawn = Arc::new(row),
                None => self.rows.push(Arc::new(row)),
            }
        }
    }

    fn row(&self, at: usize) -> Row {
        let row = &self.term.grid()[Line(at as i32)];
        Row {
            cells: row.into_iter().map(|cell| self.cell(cell)).collect(),
        }
    }

    fn cell(&self, cell: &TermCell) -> Cell {
        let flags = cell.flags;
        let mut foreground = self.colour(cell.fg);
        let mut background = self.colour(cell.bg);
        if flags.contains(Flags::DIM) {
            foreground = foreground.dimmed();
        }
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut foreground, &mut background);
        }
        let hidden = flags.contains(Flags::HIDDEN);
        if hidden {
            foreground = background;
        }
        let underline = [
            (Flags::UNDERLINE, UnderlineShape::Single),
            (Flags::DOUBLE_UNDERLINE, UnderlineShape::Double),
            (Flags::UNDERCURL, UnderlineShape::Curly),
            (Flags::DOTTED_UNDERLINE, UnderlineShape::Dotted),
            (Flags::DASHED_UNDERLINE, UnderlineShape::Dashed),
        ]
        .into_iter()
        .find(|(flag, _)| flags.contains(*flag))
        .map(|(_, shape)| Underline {
            shape,
            colour: cell
                .underline_color()
                .filter(|_| !hidden)
                .map_or(foreground, |colour| self.colour(colour)),
        });
        Cell {
            // The emulator keeps a tab where one was written, for a copy.
            character: if cell.c == '\t' { ' ' } else { cell.c },
            marks: cell.zerowidth().unwrap_or_default().to_vec(),
            width: if flags.contains(Flags::WIDE_CHAR) {
                Width::Wide
            } else if flags.contains(Flags::WIDE_CHAR_SPACER) {
                Width::RestOfWide
            } else {
                Width::Narrow
            },
            foreground,
            background,
            style: Style {
                bold: flags.contains(Flags::BOLD),
                italic: flags.contains(Flags::ITALIC),
                struck: flags.contains(Flags::STRIKEOUT),
                underline,
            },
        }
    }

    fn colour(&self, colour: Color) -> Rgb {
        match colour {
            Color::Spec(ansi::Rgb { r, g, b }) => Rgb {
                red: r,
                green: g,
                blue: b,
            },
            Color::Indexed(index) => self.numbered(index),
            Color::Named(name) => self.named(name),
        }
    }

    /// The colour that the program set at `index`, over the one of the palette.
    fn set(&self, index: usize) -> Option<Rgb> {
        self.term.colors()[index].map(|ansi::Rgb { r, g, b }| Rgb {
            red: r,
            green: g,
            blue: b,
        })
    }

    fn numbered(&self, index: u8) -> Rgb {
        self.set(usize::from(index))
            .unwrap_or_else(|| self.palette.numbered(index))
    }

    fn named(&self, name: NamedColor) -> Rgb {
        let of_the_palette = match name {
            NamedColor::Foreground | NamedColor::BrightForeground => self.palette.foreground,
            NamedColor::DimForeground => self.palette.foreground.dimmed(),
            NamedColor::Background => self.palette.background,
            NamedColor::Cursor => self.palette.cursor,
            NamedColor::DimBlack => self.numbered(0).dimmed(),
            NamedColor::DimRed => self.numbered(1).dimmed(),
            NamedColor::DimGreen => self.numbered(2).dimmed(),
            NamedColor::DimYellow => self.numbered(3).dimmed(),
            NamedColor::DimBlue => self.numbered(4).dimmed(),
            NamedColor::DimMagenta => self.numbered(5).dimmed(),
            NamedColor::DimCyan => self.numbered(6).dimmed(),
            NamedColor::DimWhite => self.numbered(7).dimmed(),
            // The sixteen that a program names have their numbers, 0 to 15.
            numbered => return self.numbered(numbered as u8),
        };
        self.set(name as usize).unwrap_or(of_the_palette)
    }

    /// The colour that a program asked for by its number: 256 to 258 are the foreground, the background and the
    /// cursor.
    fn asked_colour(&self, index: usize) -> Option<Rgb> {
        if let Ok(index) = u8::try_from(index) {
            return Some(self.numbered(index));
        }
        [
            NamedColor::Foreground,
            NamedColor::Background,
            NamedColor::Cursor,
        ]
        .into_iter()
        .find(|name| *name as usize == index)
        .map(|name| self.named(name))
    }
}
