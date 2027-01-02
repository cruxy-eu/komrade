//! The grid of a terminal, painted row by row in the room of its pane.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, ContentMask, Hitbox, HitboxBehavior, Hsla, IntoElement, Pixels, Point,
    SharedString, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, outline, point,
    prelude::*, px, size,
};
use komrade_hq_theme::Theme;

use super::metrics::{Metrics, plain};
use super::mouse;
use super::row::PaintedRow;
use super::typing::Typing;
use super::{Kept, Run, TerminalPane, drawn};
use crate::colour::Rgb;
use crate::state::TerminalInput;
use crate::view::{Cursor, CursorShape, Place, Row, Screen, ShownTerminal, Width};

/// The room around the cells in the mockup. It zooms with them.
pub(super) const ROOM_AT_THE_SIDES: f32 = 24.;
const ROOM_ABOVE_AND_BELOW: f32 = 20.;

/// The cursor of the mockup: how high it is, and how far it is below the line that the text stands on.
const CURSOR: f32 = 15.;
const CURSOR_BELOW: f32 = 2.;

/// What the grid takes from the theme. What is in its cells has the colours of the state.
#[derive(Clone)]
struct Look {
    family: SharedString,
    selected: Hsla,
    hollow: Hsla,
}

/// Where the cells are in this frame.
struct Laid {
    metrics: Metrics,
    /// The top left of the first cell.
    origin: Point<Pixels>,
    hitbox: Hitbox,
}

impl TerminalPane {
    pub(super) fn grid(
        &self,
        shown: &ShownTerminal,
        Kept { rows, pointer }: Kept,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let look = Look {
            family: theme.mono.clone(),
            selected: theme.selected_code,
            hollow: theme.muted,
        };
        let (family, symbols) = (look.family.clone(), self.symbols.clone());
        let zoom = shown.zoom;
        let (session, is_mine, told) = (shown.session.clone(), shown.is_mine, shown.room);
        let resized_session = session.clone();
        let resized = Rc::clone(run);
        let screen = shown.screen.clone();
        let composing = Rc::clone(&self.composing);
        let focus = self.focus.clone();
        let run = Rc::clone(run);
        canvas(
            move |bounds, window, cx| {
                let metrics = Metrics::of(&family, symbols.as_ref(), zoom, window)?;
                let room = point(
                    px(ROOM_AT_THE_SIDES * metrics.factor),
                    px(ROOM_ABOVE_AND_BELOW * metrics.factor),
                );
                let size = metrics.cells_in(
                    bounds.size.width - room.x * 2.,
                    bounds.size.height - room.y * 2.,
                );
                if let Some(size) = size
                    && told != Some(size)
                {
                    // The state hears of it once this frame is drawn: whoever holds it draws it now.
                    window.defer(cx, move |window, cx| {
                        let session = resized_session;
                        resized(TerminalInput::Resized { session, size }, window, cx);
                    });
                }
                Some(Laid {
                    origin: bounds.origin + room,
                    hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    metrics,
                })
            },
            move |bounds, laid, window, cx| {
                let Some(Laid {
                    metrics,
                    origin,
                    hitbox,
                }) = laid
                else {
                    return;
                };
                let mut rows = rows.borrow_mut();
                shape(&mut rows, &screen, &metrics, window);
                let composing_now = composing.borrow().text().map(str::to_owned);
                let composing_now = composing_now.filter(|_| is_mine);
                let mask = ContentMask { bounds };
                window.with_content_mask(Some(mask), |window| {
                    let frame = Frame {
                        screen: &screen,
                        metrics: &metrics,
                        origin,
                        look: &look,
                    };
                    frame.rows(&rows, window, cx);
                    match (&composing_now, screen.cursor) {
                        // A program that draws a cursor of its own hides this one, and its place counts all the same.
                        (Some(text), _) => frame.composing(text, bounds, window, cx),
                        (None, Some(cursor)) => frame.cursor(cursor, window, cx),
                        (None, None) => {}
                    }
                });
                if is_mine {
                    let typing = Typing {
                        composing,
                        cursor: Rc::new(Cell::new(metrics.cells(origin, screen.cursor_at, 1))),
                        run: Rc::clone(&run),
                    };
                    window.handle_input(&focus, typing, cx);
                }
                let listener = mouse::Listener {
                    session,
                    pointer,
                    hitbox,
                    origin,
                    metrics,
                    focus,
                    run,
                };
                listener.listen(window);
            },
        )
        .size_full()
    }
}

/// Shapes the rows of `screen` that are not in `rows` yet.
fn shape(rows: &mut Vec<PaintedRow>, screen: &Screen, metrics: &Metrics, window: &Window) {
    rows.truncate(screen.rows.len());
    for (at, row) in screen.rows.iter().enumerate() {
        match rows.get_mut(at) {
            Some(shaped) if shaped.is_of(row, metrics) => {}
            Some(shaped) => *shaped = PaintedRow::of(row, screen.background, metrics, window),
            None => rows.push(PaintedRow::of(row, screen.background, metrics, window)),
        }
    }
}

/// The colour of a character on a filled cursor: the one behind it elsewhere, unless the `cursor` has that colour too.
fn on_the_cursor(cursor: Rgb, behind: Rgb, background: Rgb) -> Rgb {
    if behind == cursor { background } else { behind }
}

/// What is painted in one frame, and where.
struct Frame<'a> {
    screen: &'a Screen,
    metrics: &'a Metrics,
    origin: Point<Pixels>,
    look: &'a Look,
}

impl Frame<'_> {
    fn rows(&self, rows: &[PaintedRow], window: &mut Window, cx: &mut App) {
        let top = |at| self.origin + point(px(0.), self.metrics.y(at));
        for (at, row) in rows.iter().enumerate() {
            row.paint_behind(top(at), window);
            if let Some(columns) = self.screen.selected_in(at) {
                let place = Place {
                    row: at,
                    column: columns.start,
                };
                let selected = self.metrics.cells(self.origin, place, columns.len());
                window.paint_quad(fill(selected, self.look.selected));
            }
        }
        for (at, row) in rows.iter().enumerate() {
            row.paint(top(at), window, cx);
        }
    }

    fn cursor(&self, cursor: Cursor, window: &mut Window, cx: &mut App) {
        let Cursor { shape, colour } = cursor;
        let at = self.screen.cursor_at;
        let Some(cell) = self
            .screen
            .rows
            .get(at.row)
            .and_then(|row| row.cells.get(at.column))
        else {
            return;
        };
        let metrics = self.metrics;
        let columns = if cell.width == Width::Wide { 2 } else { 1 };
        let room = metrics.cells(self.origin, at, columns);
        let bottom = room.top() + metrics.baseline + px(CURSOR_BELOW * metrics.factor);
        let height = px(CURSOR * metrics.factor);
        let block = Bounds::new(
            point(room.left(), bottom - height),
            size(room.size.width, height),
        );
        let line = metrics.snapped(px(2. * metrics.factor));
        match shape {
            CursorShape::Block => {
                window.paint_quad(fill(block, drawn(colour)));
                // The character under it is written again.
                let mut row = Row {
                    cells: self.screen.rows[at.row].cells.clone(),
                };
                for (column, cell) in row.cells.iter_mut().enumerate() {
                    if !(at.column..at.column + columns).contains(&column) {
                        cell.character = ' ';
                        cell.marks.clear();
                    }
                    cell.style.underline = None;
                    cell.style.struck = false;
                    cell.foreground =
                        on_the_cursor(colour, cell.background, self.screen.background);
                }
                let row = PaintedRow::of(&Arc::new(row), self.screen.background, metrics, window);
                let top = self.origin + point(px(0.), metrics.y(at.row));
                window.with_content_mask(Some(ContentMask { bounds: block }), |window| {
                    row.paint(top, window, cx);
                });
            }
            CursorShape::Hollow => {
                window.paint_quad(outline(block, self.look.hollow, Default::default()));
            }
            CursorShape::Underline => {
                let under = Bounds::from_corners(
                    point(block.left(), block.bottom() - line),
                    block.bottom_right(),
                );
                window.paint_quad(fill(under, drawn(colour)));
            }
            CursorShape::Beam => {
                let beam = Bounds::new(block.origin, size(line, height));
                window.paint_quad(fill(beam, drawn(colour)));
            }
        }
    }

    /// The text that I am making, over the cells from the cursor on. At the end of a row it goes to the left.
    fn composing(&self, text: &str, pane: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let metrics = self.metrics;
        let colour = self
            .screen
            .cursor
            .map_or(self.look.hollow, |cursor| drawn(cursor.colour));
        let run = TextRun {
            len: text.len(),
            font: plain(&metrics.family),
            color: colour,
            background_color: None,
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(colour),
                wavy: false,
            }),
            strikethrough: None,
        };
        // An input method makes no line break, and gpui shapes none.
        let text = SharedString::from(text.replace('\n', " "));
        let line = window
            .text_system()
            .shape_line(text, metrics.text, &[run], None);
        let cell = metrics.cells(self.origin, self.screen.cursor_at, 1);
        let last = pane.right() - px(ROOM_AT_THE_SIDES * metrics.factor) - line.width();
        let origin = point(cell.left().min(last).max(self.origin.x), cell.top());
        let behind = Bounds::new(origin, size(line.width(), metrics.row));
        window.paint_quad(fill(behind, drawn(self.screen.background)));
        // Text that cannot be painted is not seen until the session has it.
        let _ = line.paint(origin, metrics.row, TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_seen_on_a_cursor_of_the_colour_behind_it() {
        let grey = |part| Rgb {
            red: part,
            green: part,
            blue: part,
        };
        let (cursor, screen) = (grey(230), grey(10));
        assert_eq!(on_the_cursor(cursor, screen, screen), screen);
        assert_eq!(on_the_cursor(cursor, grey(90), screen), grey(90));
        assert_eq!(on_the_cursor(cursor, cursor, screen), screen);
    }
}
