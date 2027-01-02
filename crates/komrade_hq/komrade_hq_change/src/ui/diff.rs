//! The code: the diff of the file I am at, or of every file one after the other, in one column or in two.
//!
//! A line is never wrapped: the code scrolls sideways, and the numbers of the lines stay where they are.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, CursorStyle, Div, HighlightStyle, Hsla, IntoElement, IsZero,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollEvent, SharedString,
    Stateful, StyledText, TextLayout, UniformList, UniformListDecoration, UniformListScrollHandle,
    Window, combine_highlights, div, pattern_slash, prelude::*, px, relative, uniform_list,
};
use komrade_hq_shell::{ChangeRef, Clock};
use komrade_hq_theme::bits::{kbd, nothing};
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::{Layout, LineKind};

use super::answer::{InTheGap, UnderItsLine};
use super::code::{Painted, PaintedCell, PaintedLine};
use super::files::lines_of_both_sides;
use super::ring;
use super::stamps::{NextToTheCode, OnFile, bar, frame, letter, said, under_the_parts};
use super::{Run, Streams, head};
use crate::all_files::{AllFiles, AllFilesRow, HEAD_ROWS, Part, Place};
use crate::gap::{Drawn, DrawnRows};
use crate::selection::{self, CodePoint, Gesture, Press, Selection, Side, is_a_drag};
use crate::stamps::{OnLine, StampView};
use crate::state::{ChangeCommand, RingOn};
use crate::tabs::{Spaced, Tabs, columns_of};
use crate::view::{ChangePart, Code, DiffView, FileHead, FilesView, Gutter, InSight};
use crate::words;

/// The height of a line of code of the mockup, at its size.
const LINE_HEIGHT: f32 = 20.;

/// The room on each side of the numbers of a column of them: the sign of a line stands right after them.
const NUMBER_LEFT: f32 = 10.;
const NUMBER_RIGHT: f32 = 2.;

/// The width of the column that says whether a line is added or removed.
pub(super) const SIGN_WIDTH: f32 = 12.;

/// How much of the room of a line what is said of its stamps takes at most, unless the code leaves more.
const MOST_SAID: f32 = 0.5;

/// The width of the edge of a line that is new since my last look.
const UNSEEN_EDGE: f32 = 2.;

/// How wide a stripe is on the side of a row that has no line, and how far it is from the next.
const STRIPE_WIDTH: f32 = 6.;
const STRIPE_INTERVAL: f32 = 6.;

/// How high a line of the code of `files` is, at the zoom I chose.
pub(super) fn line_height(files: &FilesView) -> Pixels {
    px(LINE_HEIGHT * files.options.zoom.factor())
}

/// What the rows of the code are drawn with: the look, how high a line is and how wide a column of the font of the
/// code, at the zoom I chose, how far the code is scrolled sideways, and what I selected of it.
pub(super) struct Drawing {
    pub(super) theme: Theme,
    pub(super) line: Pixels,
    pub(super) column: Pixels,
    /// How wide the code was in the last frame, with its numbers. Zero before the first one.
    pub(super) width: Pixels,
    pub(super) sideways: Pixels,
    pub(super) selection: Option<Selection>,
    /// The changes of a workspace of several repositories, and how the stream of each stands.
    pub(super) parts: Arc<[ChangePart]>,
    pub(super) streams: Streams,
    clock: Clock,
    /// What the mouse does to the selection.
    pub(super) mouse: Rc<Mouse>,
    /// What I wrote on the code, and the change that I am at.
    pub(super) stamps: Arc<[StampView]>,
    /// What is open under one of them, and the rows with room for it.
    pub(super) open: Option<UnderItsLine>,
    pub(super) rows: DrawnRows,
    pub(super) change: Option<ChangeRef>,
    /// Whether I did nothing among the files yet: then the first scroll is to be said.
    i_did_nothing: bool,
}

/// What the mouse does to the selection, between two frames.
#[derive(Default)]
pub(super) struct Mouse {
    /// Where the selection was last told the mouse is, so that a move within one column tells it nothing.
    dragged_to: Cell<Option<CodePoint>>,
    /// Where its button went down, until it moved so far from there that this is a drag.
    pressed_at: Cell<Option<Point<Pixels>>>,
    /// How many rings it opened.
    rings: Cell<u64>,
}

impl Mouse {
    /// What tells the ring that opens now from any other.
    pub(super) fn next_ring(&self) -> u64 {
        self.rings.set(self.rings.get() + 1);
        self.rings.get()
    }

    /// Whether it drags at `position`, with its button down.
    fn drags(&self, position: Point<Pixels>) -> bool {
        let Some(pressed_at) = self.pressed_at.get() else {
            return true;
        };
        let moved = position - pressed_at;
        let drags = is_a_drag(f32::from(moved.x), f32::from(moved.y));
        if drags {
            self.pressed_at.set(None);
        }
        drags
    }
}

impl Drawing {
    /// What the rows of `files` are drawn with, in `theme`, when a column of the font of the code is `column` wide,
    /// and the code was `width` wide in the last frame.
    pub(super) fn of(
        files: &FilesView,
        streams: &Streams,
        clock: Clock,
        (column, width): (Pixels, Pixels),
        theme: &Theme,
        mouse: &Rc<Mouse>,
        (open, rows): (Option<UnderItsLine>, DrawnRows),
    ) -> Self {
        Self {
            theme: theme.clone(),
            line: line_height(files),
            column,
            width,
            sideways: column * files.sideways as f32,
            selection: files.selection,
            parts: Arc::clone(&files.parts),
            streams: streams.clone(),
            clock,
            mouse: Rc::clone(mouse),
            stamps: Arc::clone(&files.stamps),
            open,
            rows,
            change: files.change.clone(),
            i_did_nothing: files.i_did_nothing,
        }
    }

    /// Whether the selection follows the mouse, as of this frame.
    fn dragging(&self) -> bool {
        self.selection
            .is_some_and(|selection| selection.gesture() == Gesture::Dragging)
    }

    fn code_size(&self) -> Pixels {
        self.theme.code_size * (self.line / px(LINE_HEIGHT))
    }

    /// Whether a line that is `columns` letters wide on `on` leaves what is said of its stamps as much room
    /// as that ever has to share.
    fn leaves_room(&self, columns: usize, on: Side) -> bool {
        let width = match on {
            Side::Unified => self.width,
            Side::Old | Side::New => self.width / 2.,
        };
        self.column * columns as f32 <= width * (1. - MOST_SAID)
    }

    /// How wide a column of numbers of `digits` digits is.
    fn number_width(&self, digits: u32) -> Pixels {
        number_width(self.column, digits)
    }
}

/// How wide a column of numbers of `digits` digits is, when one of the font is `column` wide.
pub(super) fn number_width(column: Pixels, digits: u32) -> Pixels {
    column * digits as f32 + px(NUMBER_LEFT + NUMBER_RIGHT)
}

/// What a scroll of the code does sideways: it scrolls the code by whole columns of its font, and keeps what is
/// less than a column for the next one.
fn sideways(
    column: Pixels,
    left_over: &Rc<Cell<f32>>,
    i_did_nothing: bool,
    run: &Run,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    let left_over = Rc::clone(left_over);
    let run = Rc::clone(run);
    move |event, window, cx| {
        if i_did_nothing {
            run(ChangeCommand::Scrolled, window, cx);
        }
        let delta = event.delta.pixel_delta(window.line_height());
        let across = if delta.x.is_zero() && event.modifiers.shift {
            delta.y
        } else {
            delta.x
        };
        if across.is_zero() || column.is_zero() {
            return;
        }
        // A swipe to the left brings what is to the right of the code in sight.
        let columns = left_over.get() - across / column;
        let whole = columns.trunc();
        left_over.set(columns - whole);
        if whole != 0. {
            // A scroll is nowhere near `i32::MAX` columns.
            run(ChangeCommand::Sideways { by: whole as i32 }, window, cx);
        }
    }
}

/// The code of one file: its head, and its lines, or why it shows none.
pub(super) fn diff(
    scroll: &UniformListScrollHandle,
    diff: &DiffView,
    painted: Option<&Painted>,
    drawing: &Rc<Drawing>,
    left_over: &Rc<Cell<f32>>,
    words: Option<NextToTheCode>,
    run: &Run,
) -> impl IntoElement + use<> {
    let theme = &drawing.theme;
    let body = if diff.head.fold.is_collapsed() {
        let (line, under) = words::collapsed(&diff.head);
        let run = Rc::clone(run);
        nothing(line, under, theme)
            .id("expand")
            .cursor_pointer()
            .on_click(move |_, window, cx| run(ChangeCommand::ToggleFold, window, cx))
            .into_any_element()
    } else if diff.head.binary || diff.hunks.is_empty() {
        let (line, under) = words::no_lines(&diff.head);
        nothing(line, under, theme).into_any_element()
    } else {
        let code = painted.map(|it| code(scroll, it, diff, words, drawing, run));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(code)
            .on_mouse_down(
                MouseButton::Left,
                below_the_code(scroll, diff.lines().count(), drawing, run),
            )
            .into_any_element()
    };
    let head = file_head(&diff.head, Stand::IAmHere, drawing, run).flex_none();
    let with_its_head = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(head)
        .child(body);
    under_the_head(with_its_head, drawing, left_over, run)
}

/// The code under the head of its change, which scrolls sideways and ends a drag of the selection.
fn under_the_head(
    body: impl IntoElement,
    drawing: &Rc<Drawing>,
    left_over: &Rc<Cell<f32>>,
    run: &Run,
) -> Stateful<Div> {
    div()
        .id("code")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .on_scroll(sideways(
            drawing.column,
            left_over,
            drawing.i_did_nothing,
            run,
        ))
        .on_mouse_up(MouseButton::Left, release(drawing, run))
        .on_mouse_up(MouseButton::Right, ring::let_go(run))
        .child(body)
}

/// The code of every file, one after the other, each under its head: its rows are drawn as they come in sight, and
/// a file is laid out and painted when one of its rows does.
pub(super) fn all_files(
    scroll: &UniformListScrollHandle,
    all: &AllFiles,
    sight: &Rc<RefCell<Sight>>,
    drawing: &Rc<Drawing>,
    left_over: &Rc<Cell<f32>>,
    words: Option<NextToTheCode>,
    run: &Run,
) -> impl IntoElement + use<> {
    let theme = &drawing.theme;
    let rows = {
        let all = all.clone();
        let sight = Rc::clone(sight);
        let drawing = Rc::clone(drawing);
        let run = Rc::clone(run);
        move |range: Range<usize>, _: &mut Window, _: &mut App| {
            let mut sight = sight.borrow_mut();
            range
                .map(|at| match drawing.rows.shows(at) {
                    Drawn::Code(row) => whole_row(&all, row, &mut sight, &drawing, &run),
                    Drawn::GapUnder(row) => in_the_gap(row, &drawing, &run),
                })
                .collect::<Vec<AnyElement>>()
        }
    };
    let count = drawing.rows.count(all.rows());
    let list = to_its_axis(uniform_list("every-file", count, rows)).track_scroll(scroll);
    let list = with_the_answer(list, drawing, run);
    let list = match words {
        Some(words) => list.with_decoration(words),
        None => list,
    };
    let list = list
        .with_decoration(Sticky {
            all: all.clone(),
            sight: Rc::clone(sight),
            drawing: Rc::clone(drawing),
            run: Rc::clone(run),
        })
        .flex_1()
        .min_h_0()
        .font_family(theme.mono.clone())
        .text_size(drawing.code_size())
        .line_height(drawing.line);
    let below = below_the_code(scroll, all.rows(), drawing, run);
    let list = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(list)
        .on_mouse_down(MouseButton::Left, below);
    under_the_head(list, drawing, left_over, run)
}

/// What a press below the last of the `rows` rows of the code does: it ends what I selected.
fn below_the_code(
    scroll: &UniformListScrollHandle,
    rows: usize,
    drawing: &Drawing,
    run: &Run,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let handle = scroll.0.borrow().base_handle.clone();
    let end = drawing.line * drawing.rows.count(rows) as f32;
    let has_a_selection = drawing.selection.is_some();
    let run = Rc::clone(run);
    move |event, window, cx| {
        let down = event.position.y - handle.bounds().top() - handle.offset().y;
        if has_a_selection && !event.first_mouse && down >= end {
            run(ChangeCommand::EndSelection, window, cx);
        }
    }
}

/// One row of every file.
fn whole_row(
    all: &AllFiles,
    row: usize,
    sight: &mut Sight,
    drawing: &Drawing,
    run: &Run,
) -> AnyElement {
    // A row with no code follows the mouse too, so that a selection runs over it.
    let no_code = |this: Div| follows_the_mouse(this, row, Vec::new(), drawing, run);
    let (file, part) = match all.row(row) {
        Some(AllFilesRow::File { file, part }) => (file, part),
        Some(AllFilesRow::Change { change }) => {
            return no_code(head_of_a_change(change, drawing)).into_any_element();
        }
        Some(AllFilesRow::NoFiles { change }) => {
            return no_code(why_no_files(change, drawing)).into_any_element();
        }
        Some(AllFilesRow::Gap) | None => return no_code(line(drawing)).into_any_element(),
    };
    let Some(head) = all.head(file) else {
        return no_code(line(drawing)).into_any_element();
    };
    match part {
        // Its first row draws all of it, over its other ones.
        Part::Head => {
            let is_first = all.first_row(file) == Some(row);
            let head = is_first.then(|| {
                let stand = stand_with(all, file);
                let head = file_head(&head, stand, drawing, run);
                head.absolute().top_0().left_0()
            });
            no_code(line(drawing).relative().children(head)).into_any_element()
        }
        Part::Line(at) => match sight.painted(all, file, &drawing.theme).lines().get(at) {
            Some(painted) => {
                let stamps = OnFile::of(
                    &drawing.stamps,
                    all.change_of(file),
                    &head.path_in_repository,
                );
                match all.layout() {
                    Layout::Unified => {
                        in_one_column(painted, row, head.gutter, &stamps, drawing, run)
                    }
                    Layout::Split => {
                        in_two_columns(painted, row, head.gutter, &stamps, drawing, run)
                    }
                }
                .into_any_element()
            }
            None => no_code(line(drawing)).into_any_element(),
        },
        Part::Note => note(&head, drawing, run)
            .on_mouse_move(dragged(row, Vec::new(), drawing, run))
            .into_any_element(),
    }
}

/// The head of the change `change` of several, where its files start.
fn head_of_a_change(change: usize, drawing: &Drawing) -> Div {
    let theme = &drawing.theme;
    line(drawing)
        .items_center()
        .px(px(16.))
        .font_family(theme.sans.clone())
        .text_size(theme.text_size)
        .text_color(theme.text)
        .children(
            drawing
                .parts
                .get(change)
                .map(|part| head::named(&part.head, drawing.clock, theme)),
        )
}

/// Why the change `change` of several has no files to show.
fn why_no_files(change: usize, drawing: &Drawing) -> Div {
    let theme = &drawing.theme;
    let part = drawing.parts.get(change);
    let (line, under) = part
        .and_then(|part| {
            let stream = drawing.streams.of(&part.head.change);
            Some(words::no_files_of(part.no_files?, stream))
        })
        .unwrap_or(words::NO_FILE);
    self::line(drawing)
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .font_family(theme.sans.clone())
        .text_size(theme.small_size)
        .child(div().flex_none().text_color(theme.text_2).child(line))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.muted)
                .child(under),
        )
}

/// The head of one file: its path, what it gains and loses, and what became of it. A click shows
/// its lines or hides them.
fn file_head(head: &FileHead, stand: Stand, drawing: &Drawing, run: &Run) -> Stateful<Div> {
    let theme = &drawing.theme;
    let quiet = |words: String| {
        div()
            .flex_none()
            .font_family(theme.sans.clone())
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(words)
    };
    let path = head.path.clone();
    let run_for_viewed = Rc::clone(run);
    let run = Rc::clone(run);
    let zoomed = |points: f32| drawing.line * (points / LINE_HEIGHT);
    let (colour, mark) = match stand {
        Stand::IAmHere => {
            let mark = div()
                .absolute()
                .left(px(12.))
                .top(zoomed(20.))
                .size(zoomed(4.));
            (theme.text, Some(mark.rounded_full().bg(theme.text_2)))
        }
        Stand::Another => (theme.text_2, None),
    };
    div()
        .id(SharedString::from(format!("head:{}", head.path)))
        .relative()
        .w_full()
        .h(drawing.line * HEAD_ROWS as f32)
        .flex()
        .cursor_pointer()
        .items_center()
        .gap(px(12.))
        .px(px(24.))
        // There is more room above the words than under them: they are of the lines below.
        .pt(zoomed(4.))
        // The lines go by under it while it stays at the top.
        .bg(theme.bg)
        .text_color(colour)
        .font_family(theme.mono.clone())
        .text_size(zoomed(12.5))
        .on_click(move |_, window, cx| {
            run(
                ChangeCommand::ToggleFoldOf { path: path.clone() },
                window,
                cx,
            )
        })
        .children(mark)
        .child(
            // Its folders give way before its name does.
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .child(head.path_in_repository.to_string()),
        )
        // A file that is no text has no lines to count.
        .children((!head.binary).then(|| {
            let counts = lines_of_both_sides(head.added, head.removed, theme);
            counts.text_size(zoomed(12.5))
        }))
        .children(words::file_status(&head.status).map(quiet))
        .children(words::remarks(head).into_iter().map(quiet))
        .children(head.nth.map(words::nth_new).map(quiet))
        .child(viewed_button(head, stand, drawing, run_for_viewed))
}

/// The button of a file that I viewed, or did not view yet. It hides no line, as a click next to it does.
fn viewed_button(head: &FileHead, stand: Stand, drawing: &Drawing, run: Run) -> Stateful<Div> {
    let theme = &drawing.theme;
    let path = head.path.clone();
    let is_viewed = head.stands.is_viewed;
    let selector = format!("viewed:{path}");
    let square = div()
        .size(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(match is_viewed {
            true => theme.accent,
            false => theme.line,
        })
        .children(is_viewed.then(|| Icon::Tick.in_colour(theme.accent_text).size(px(10.))));
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .ml_auto()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .font_family(theme.sans.clone())
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            run(
                ChangeCommand::ToggleViewedOf { path: path.clone() },
                window,
                cx,
            )
        })
        .child(square)
        .child("Viewed")
        .children(match stand {
            Stand::IAmHere => Some(kbd("V", theme)),
            Stand::Another => None,
        })
}

/// Whether I am at a file.
#[derive(Clone, Copy)]
enum Stand {
    IAmHere,
    Another,
}

/// How I stand with the listed file `file` of `all`.
fn stand_with(all: &AllFiles, file: usize) -> Stand {
    match all.at() == Some(file) {
        true => Stand::IAmHere,
        false => Stand::Another,
    }
}

/// What stands where the lines of a file would be among every file, when it shows none. A click on a collapsed
/// one shows its lines.
fn note(head: &FileHead, drawing: &Drawing, run: &Run) -> Stateful<Div> {
    let theme = &drawing.theme;
    let (line, under) = words::no_lines(head);
    let numbers: Pixels = [head.gutter.old, head.gutter.new]
        .into_iter()
        .flatten()
        .map(|digits| drawing.number_width(digits))
        .sum();
    let note = self::line(drawing)
        .id(SharedString::from(format!("note:{}", head.path)))
        .items_center()
        .gap(px(8.))
        .pl(numbers + px(SIGN_WIDTH))
        .font_family(theme.sans.clone())
        .text_size(theme.small_size)
        .child(div().flex_none().text_color(theme.text_2).child(line))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.muted)
                .child(under),
        );
    if head.fold.is_collapsed() {
        let path = head.path.clone();
        let run = Rc::clone(run);
        note.cursor_pointer().on_click(move |_, window, cx| {
            run(
                ChangeCommand::ToggleFoldOf { path: path.clone() },
                window,
                cx,
            )
        })
    } else {
        note
    }
}

/// What every file holds between two frames: the files it painted, and how the code stands with where I am.
#[derive(Default)]
pub(super) struct Sight {
    /// The one whose files are painted: one that lays its files out otherwise is painted anew.
    of: Option<AllFiles>,
    /// The files that are painted, by where they are among the listed files, the one painted last at the end.
    painted: Vec<(usize, Painted)>,
    /// The key of the jump that the code made last.
    jumped: Option<u64>,
    /// Where the code was put last, while I did not scroll since.
    settled: Option<Settled>,
    /// What the code last said is in view, so that it says so once.
    said: Option<Place>,
    /// The changes that the code last said are whole in sight, once it said so of the rows it has now.
    said_whole: Option<Vec<usize>>,
}

/// Where the code has to scroll to for what it shows now.
pub(super) enum ScrollTo {
    /// The row that was asked for goes to the top.
    Row(usize),
    /// What I look at is so far down now.
    Offset(Pixels),
}

/// How the code stands since it was put somewhere: until I scroll, what is at its top does not say where I am.
#[derive(Clone, Copy)]
struct Settled {
    put: Put,
    /// How far the first frame after it was scrolled. With none, no frame was drawn since.
    at: Option<Pixels>,
}

/// What put the code where it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Put {
    /// The state asked for a jump, to the head of a file.
    ByAJump,
    /// Other rows came or went, and what I looked at stays.
    ToStay,
}

impl Settled {
    fn by(put: Put) -> Self {
        Self { put, at: None }
    }
}

/// How many painted files every file keeps: the ones in sight and some around them.
const PAINTED_FILES: usize = 32;

impl Sight {
    /// Takes in the diff of every file that the view shows, of lines that are `line` high, while the code is scrolled to `offset`,
    /// and says where it has to scroll: to where the state asks it to jump, or, when other rows came or went, to where
    /// what I look at is now.
    pub(super) fn show(
        &mut self,
        files: &FilesView,
        all: &AllFiles,
        in_sight: InSight,
        line: f32,
    ) -> Option<ScrollTo> {
        if !self.of.as_ref().is_some_and(|of| of.lays_out_as(all)) {
            self.painted.clear();
        }
        let before = self.of.replace(all.clone());
        let jump = all.jump();
        if self.jumped != Some(jump.key) {
            self.jumped = Some(jump.key);
            self.settled = Some(Settled::by(Put::ByAJump));
            self.said = all.place();
            self.said_whole = None;
            return Some(ScrollTo::Row(jump.row));
        }
        let before = before.filter(|before| !all.has_the_rows_of(before))?;
        self.said = all.place();
        self.said_whole = None;
        let offset = px(-in_sight.scrolled);
        let drawn = Code::AllFiles(before);
        let is_at_the_jump = match self.settled {
            Some(Settled {
                put: Put::ByAJump,
                at,
            }) => match at {
                // The code did not scroll there yet, so what is in sight is not what I look at.
                None => true,
                Some(at) => at == offset && !files.opens_or_closes_in_sight(&drawn, in_sight, line),
            },
            _ => false,
        };
        if is_at_the_jump {
            self.settled = Some(Settled::by(Put::ByAJump));
            return Some(ScrollTo::Row(jump.row));
        }
        self.settled = Some(Settled::by(Put::ToStay));
        let scrolled = files.scrolled_from(&drawn, in_sight, line);
        Some(ScrollTo::Offset(px(-scrolled)))
    }

    /// Lets go of every file, as the code shows another thing.
    pub(super) fn leave(&mut self) {
        *self = Self::default();
    }

    /// The file at `file` of `all`, painted: once, for as long as it is among the files painted last.
    fn painted(&mut self, all: &AllFiles, file: usize, theme: &Theme) -> &Painted {
        let found = self.painted.iter().position(|(of, _)| *of == file);
        let painted = match found {
            Some(at) => self.painted.remove(at),
            None => {
                let diff = all.lay_out(file).map(|mut diff| {
                    // A file that is collapsed has no lines to paint, and is painted as it is shown.
                    if diff.head.fold.is_collapsed() {
                        diff.hunks.clear();
                    }
                    diff
                });
                let painted = diff.map_or_else(Painted::none, |diff| Painted::of(&diff, theme));
                if self.painted.len() >= PAINTED_FILES {
                    self.painted.remove(0);
                }
                (file, painted)
            }
        };
        self.painted.push(painted);
        &self.painted.last().expect("the file was just painted").1
    }

    /// What is in view while the code shows `rows`, scrolled to `offset`, when I scrolled there myself and it is
    /// something else than the code said last.
    fn in_view(&mut self, all: &AllFiles, rows: Range<usize>, offset: Pixels) -> Option<Place> {
        if let Some(settled) = &mut self.settled {
            if *settled.at.get_or_insert(offset) == offset {
                return None;
            }
            self.settled = None;
        }
        let place = all.in_view(rows)?;
        (self.said.replace(place) != Some(place)).then_some(place)
    }

    /// The changes that are whole in sight while the code shows `rows`, when they are others than the code said last.
    fn whole_in_sight(&mut self, all: &AllFiles, rows: Range<usize>) -> Option<Vec<usize>> {
        let changes = all.whole_in(rows);
        let is_said = self.said_whole.as_ref() == Some(&changes);
        (!is_said).then(|| self.said_whole.insert(changes).clone())
    }
}

/// What is drawn over the top of every file: the head of the file whose lines are at the top, so that it stays in
/// sight while I scroll through them. It is also where the code says what is in view as I scroll.
struct Sticky {
    all: AllFiles,
    sight: Rc<RefCell<Sight>>,
    drawing: Rc<Drawing>,
    run: Run,
}

impl UniformListDecoration for Sticky {
    fn compute(
        &self,
        visible_range: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        line: Pixels,
        _: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let drawn = self.drawing.rows;
        let scrolled = f32::from(-scroll_offset.y);
        let visible_range = drawn.of_the_code(visible_range);
        let scrolled_code = drawn.without_the_gap(scrolled, f32::from(line)).code;
        let top = visible_range.start;
        let of = |change: usize| self.all.changes().get(change).cloned();
        let mut sight = self.sight.borrow_mut();
        let in_view = sight.in_view(&self.all, visible_range.clone(), px(-scrolled_code));
        let in_view = in_view.and_then(|place| {
            Some(match place {
                Place::File(file) => ChangeCommand::InView {
                    path: self.all.head(file)?.path,
                },
                Place::NoFiles(change) => ChangeCommand::ChangeInView {
                    change: of(change)?,
                },
            })
        });
        let whole_in_sight = sight.whole_in_sight(&self.all, visible_range);
        let whole_in_sight = whole_in_sight.map(|changes| ChangeCommand::WholeInSight {
            changes: changes.into_iter().filter_map(of).collect(),
        });
        for command in in_view.into_iter().chain(whole_in_sight) {
            let run = Rc::clone(&self.run);
            window.defer(cx, move |window, cx| run(command, window, cx));
        }
        let stuck = self.all.stuck_head(drawn, scrolled, f32::from(line));
        let stuck = stuck.and_then(|stuck| {
            let head = self.all.head(stuck.file)?;
            let stand = stand_with(&self.all, stuck.file);
            // It lies over the head in the rows, or over a note: a click is for this one alone. What is around the code
            // does not hear of the mouse then, so this ends a drag of the selection too.
            let head = file_head(&head, stand, &self.drawing, &self.run)
                .debug_selector(|| "stuck".to_owned())
                .block_mouse_except_scroll()
                .on_mouse_move(dragged(top, Vec::new(), &self.drawing, &self.run))
                .on_mouse_up(MouseButton::Left, release(&self.drawing, &self.run));
            Some((px(stuck.top), div().id("stuck").w_full().child(head)))
        });
        // A decoration is placed where the rows are, as they are scrolled: the head is put back at the top of
        // what is in sight.
        let (y, head) = stuck.unzip();
        div()
            .w(bounds.size.width)
            .pt(y.unwrap_or_default())
            .children(head)
            .into_any_element()
    }
}

/// The lines of the diff of one file. Only the ones in sight are drawn.
fn code(
    scroll: &UniformListScrollHandle,
    painted: &Painted,
    diff: &DiffView,
    words: Option<NextToTheCode>,
    drawing: &Rc<Drawing>,
    run: &Run,
) -> AnyElement {
    let (layout, gutter) = (diff.layout, diff.head.gutter);
    let path = diff.head.path_in_repository.clone();
    let lines = painted.lines();
    let drawn_with = Rc::clone(drawing);
    let run_in_a_row = Rc::clone(run);
    let count = drawing.rows.count(lines.len());
    let list = uniform_list("code", count, move |range, _, _| {
        let stamps = OnFile::of(&drawn_with.stamps, drawn_with.change.as_ref(), &path);
        range
            .map(|at| match (drawn_with.rows.shows(at), layout) {
                (Drawn::GapUnder(row), _) => in_the_gap(row, &drawn_with, &run_in_a_row),
                (Drawn::Code(at), Layout::Unified) => {
                    in_one_column(&lines[at], at, gutter, &stamps, &drawn_with, &run_in_a_row)
                        .into_any_element()
                }
                (Drawn::Code(at), Layout::Split) => {
                    in_two_columns(&lines[at], at, gutter, &stamps, &drawn_with, &run_in_a_row)
                        .into_any_element()
                }
            })
            .collect()
    });
    let list = to_its_axis(list).track_scroll(scroll);
    let list = with_the_answer(list, drawing, run);
    let list = match words {
        Some(words) => list.with_decoration(words),
        None => list,
    };
    list.flex_1()
        .min_h_0()
        .font_family(drawing.theme.mono.clone())
        .text_size(drawing.code_size())
        .line_height(drawing.line)
        .into_any_element()
}

/// A list that scrolls up and down by what is up and down of a gesture alone: what is across of it scrolls the
/// code sideways, and never up and down.
fn to_its_axis(mut list: UniformList) -> UniformList {
    list.style().restrict_scroll_to_axis = Some(true);
    list
}

/// `list`, the rows of the code, with the open answer in the room that they have for it.
fn with_the_answer(list: UniformList, drawing: &Rc<Drawing>, run: &Run) -> UniformList {
    match &drawing.open {
        Some(open) => list.with_decoration(InTheGap {
            open: open.clone(),
            drawing: Rc::clone(drawing),
            run: Rc::clone(run),
        }),
        None => list,
    }
}

/// A row of the room under the row `row` of the code. The answer is drawn over it, and a selection runs over both.
fn in_the_gap(row: usize, drawing: &Drawing, run: &Run) -> AnyElement {
    line(drawing)
        .on_mouse_move(dragged_under(row, drawing, run))
        .into_any_element()
}

fn line(drawing: &Drawing) -> Div {
    div().relative().h(drawing.line).w_full().flex()
}

/// A row in one column, the row `row` of the code: the numbers of the sides that the file has, the sign, and the
/// code.
fn in_one_column(
    line: &PaintedLine,
    row: usize,
    gutter: Gutter,
    stamps: &OnFile<'_>,
    drawing: &Drawing,
    run: &Run,
) -> Div {
    let theme = &drawing.theme;
    match line {
        PaintedLine::Hunk { both, .. } => follows_the_mouse(
            self::line(drawing)
                .bg(theme.accent_soft)
                .children(gutter.old.map(|digits| number(None, None, digits, drawing)))
                .children(gutter.new.map(|digits| number(None, None, digits, drawing)))
                .child(sign(None, theme))
                .child(header(both, drawing))
                .map(|this| opens_whole(this, row, run)),
            row,
            Vec::new(),
            drawing,
            run,
        ),
        PaintedLine::Code { old, new } => {
            // In one column a row with both sides is a line that did not change, and its text is on either.
            let shown = new.as_ref().or(old.as_ref());
            let stamps = stamps.on_both(old.as_ref(), new.as_ref());
            let text = shown.map(|cell| text(cell, row, Side::Unified, &stamps, drawing, run));
            let (code, texts) = match text {
                Some((code, layout)) => (Some(code), vec![layout]),
                None => (None, Vec::new()),
            };
            // The letter of a stamp is where there is no number, when there is such a place.
            let letter = letter(&stamps, drawing, run);
            let is_on_the_new_side = match (gutter.old, gutter.new) {
                (None, _) => true,
                (_, None) => false,
                (Some(_), Some(_)) => old.is_some() && new.is_none(),
            };
            let (old_letter, new_letter) = match is_on_the_new_side {
                true => (None, letter),
                false => (letter, None),
            };
            let of_the_old = gutter.old;
            let of_the_old =
                of_the_old.map(|digits| number(old.as_ref(), old_letter, digits, drawing));
            let of_the_new = gutter.new;
            let of_the_new =
                of_the_new.map(|digits| number(new.as_ref(), new_letter, digits, drawing));
            let numbers = numbers(row, Side::Unified, drawing, run)
                .children(of_the_old)
                .children(of_the_new)
                .child(sign(shown, theme));
            let row_of_code = self::line(drawing)
                .map(|this| match shown {
                    Some(cell) => tinted(this, cell, theme),
                    None => this,
                })
                .children(bar(&stamps, theme))
                .child(numbers)
                .children(code)
                .children(frame(row, Side::Unified, drawing));
            follows_the_mouse(row_of_code, row, texts, drawing, run)
        }
    }
}

/// A row in two columns, the row `row` of the code, the old side next to the new one. A file that the change made
/// has no old side, and one that it removed no new side: the side it has takes the row.
fn in_two_columns(
    line: &PaintedLine,
    row: usize,
    gutter: Gutter,
    stamps: &OnFile<'_>,
    drawing: &Drawing,
    run: &Run,
) -> Div {
    let theme = &drawing.theme;
    let texts = RefCell::new(Vec::new());
    let side = || div().relative().h_full().flex_1().min_w_0().flex();
    let (old, new) = match line {
        PaintedLine::Hunk { old, new, .. } => {
            let of = |words: &SharedString, digits: u32| {
                side()
                    .bg(theme.accent_soft)
                    .child(number(None, None, digits, drawing))
                    .child(sign(None, theme))
                    .child(header(words, drawing))
            };
            (
                gutter.old.map(|digits| of(old, digits)),
                gutter.new.map(|digits| of(new, digits)),
            )
        }
        PaintedLine::Code { old, new } => {
            let of = |cell: &Option<PaintedCell>, digits: u32, on: Side| match cell {
                Some(cell) => {
                    let stamps = stamps.on(cell, on);
                    let (code, layout) = text(cell, row, on, &stamps, drawing, run);
                    texts.borrow_mut().push(layout);
                    let letter = letter(&stamps, drawing, run);
                    let numbers = numbers(row, on, drawing, run)
                        .child(number(Some(cell), letter, digits, drawing))
                        .child(sign(Some(cell), theme));
                    tinted(side(), cell, theme)
                        .children(bar(&stamps, theme))
                        .child(numbers)
                        .child(code)
                        .children(frame(row, on, drawing))
                }
                None => side().bg(pattern_slash(
                    theme.empty_line,
                    STRIPE_WIDTH,
                    STRIPE_INTERVAL,
                )),
            };
            (
                gutter.old.map(|digits| of(old, digits, Side::Old)),
                gutter.new.map(|digits| of(new, digits, Side::New)),
            )
        }
    };
    let new = new.map(|new| match old {
        Some(_) => new.border_l_1().border_color(theme.line),
        None => new,
    });
    let row_of_code = self::line(drawing).children(old).children(new);
    let row_of_code = match line {
        PaintedLine::Hunk { .. } => opens_whole(row_of_code, row, run),
        PaintedLine::Code { .. } => row_of_code,
    };
    follows_the_mouse(row_of_code, row, texts.into_inner(), drawing, run)
}

/// A line or a side of one with the tint of what the change does to it, and the edge of a line that is new since
/// my last look.
fn tinted(this: Div, cell: &PaintedCell, theme: &Theme) -> Div {
    let this = match cell.kind {
        LineKind::Added => this.bg(theme.added_line),
        LineKind::Removed => this.bg(theme.removed_line),
        LineKind::Context => this,
    };
    this.children(cell.unseen.then(|| {
        div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(UNSEEN_EDGE))
            .bg(theme.yellow)
    }))
}

/// The numbers and the sign of the row `row` on `on`, up to its code. A press on them is one at the start of its line.
fn numbers(row: usize, on: Side, drawing: &Drawing, run: &Run) -> Div {
    let at = CodePoint {
        row,
        side: on,
        column: 0,
    };
    let numbers = div()
        .debug_selector(move || format!("numbers:{row}"))
        .flex_none()
        .flex();
    let presses = pressed(drawing, run, move |_| at);
    let opens = ring::opens(&drawing.mouse, &drawing.theme, run, move |_| {
        RingOn::Code(at)
    });
    let numbers = numbers.on_mouse_down(MouseButton::Right, opens);
    numbers.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        // There is no word to select.
        let press = match event.click_count {
            2.. => Press::Line,
            _ => Press::Place,
        };
        presses(event, press, window, cx);
    })
}

/// A column of line numbers of one side, as wide as `digits` digits, with the number of `cell` when there is one, or with
/// `letter`, that of a stamp.
fn number(
    cell: Option<&PaintedCell>,
    letter: Option<AnyElement>,
    digits: u32,
    drawing: &Drawing,
) -> Div {
    let number = match letter {
        Some(_) => None,
        None => cell.map(|cell| cell.number.to_string()),
    };
    div()
        .w(drawing.number_width(digits))
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .pl(px(NUMBER_LEFT))
        .pr(px(NUMBER_RIGHT))
        .text_color(drawing.theme.faint)
        .children(number)
        .children(letter)
}

/// The column that says what the change does to the line of `cell`.
fn sign(cell: Option<&PaintedCell>, theme: &Theme) -> Div {
    let said: Option<(&'static str, Hsla)> = match cell.map(|cell| cell.kind) {
        Some(LineKind::Added) => Some(("+", theme.green)),
        Some(LineKind::Removed) => Some(("−", theme.red)),
        Some(LineKind::Context) | None => None,
    };
    div()
        .w(px(SIGN_WIDTH))
        .flex_none()
        .flex()
        .justify_center()
        .children(said.map(|(sign, colour)| div().text_color(colour).child(sign)))
}

/// What a row shows of the code, scrolled sideways as far as the code is: it is cut where the code ends, and
/// never wrapped.
fn scrolled(drawing: &Drawing, inner: impl IntoElement) -> Div {
    div().flex_1().min_w_0().overflow_hidden().child(
        div()
            .flex_none()
            .ml(-drawing.sideways)
            .whitespace_nowrap()
            .child(inner),
    )
}

/// The code of `cell`, the line of `row` on `on`, with what I selected of it, and where its characters are drawn.
/// Pressing the mouse on it selects. What `stamps` say is under it and at its end.
fn text(
    cell: &PaintedCell,
    row: usize,
    on: Side,
    stamps: &[OnLine<'_>],
    drawing: &Drawing,
    run: &Run,
) -> (Div, LaidOutLine) {
    let selected = drawing
        .selection
        .and_then(|selection| selection.columns_on(row, on, cell.text.chars().count()))
        .filter(|columns| !columns.is_empty())
        .map(|columns| {
            let style = HighlightStyle {
                background_color: Some(drawing.theme.selected_code),
                ..HighlightStyle::default()
            };
            (selection::bytes(&cell.text, columns), style)
        });
    let marks = under_the_parts(stamps, &cell.text, &drawing.theme);
    let mut styles = cell.colours.clone();
    for over in selected.into_iter().chain(marks) {
        styles = combine_highlights(styles, [over]).collect();
    }
    let Spaced { text, tabs } = Spaced::of(&cell.text);
    let drawn = match text {
        Cow::Borrowed(_) => cell.text.clone(),
        Cow::Owned(text) => text.into(),
    };
    let styles = styles.into_iter().map(|(at, it)| (tabs.drawn(at), it));
    let styled = StyledText::new(drawn).with_highlights(styles);
    let laid_out = LaidOutLine {
        side: on,
        layout: styled.layout().clone(),
        text: cell.text.clone(),
        tabs,
    };
    let of_the_line = laid_out.clone();
    let presses = pressed(drawing, run, move |position| CodePoint {
        row,
        side: on,
        column: of_the_line.column_at(position),
    });
    let of_the_line = laid_out.clone();
    let opens = ring::opens(&drawing.mouse, &drawing.theme, run, move |position| {
        RingOn::Code(CodePoint {
            row,
            side: on,
            column: of_the_line.character_at(position),
        })
    });
    let code = div().flex_none().child(styled);
    let said = said(stamps, &cell.text, drawing, run);
    let is_at_the_start = drawing.sideways.is_zero();
    // What is said comes after the code. Where the code is too long for the window it stays in sight at the edge, until I
    // scroll to the end of the code.
    let row = div().flex_1().min_w_0().flex().items_center();
    let row = match is_at_the_start && !said.is_empty() {
        true => {
            let said = said.into_iter().map(|it| it.flex_initial().min_w_0());
            let said = div()
                .overflow_hidden()
                .whitespace_nowrap()
                .flex()
                .children(said);
            match drawing.leaves_room(columns_of(&cell.text), on) {
                true => row.child(code).child(said.flex_initial().min_w_0()),
                false => row
                    .child(scrolled(drawing, code).flex_initial())
                    .child(said.flex_none().max_w(relative(MOST_SAID))),
            }
        }
        false => {
            let shown = div().flex().items_center().child(code).children(said);
            row.child(scrolled(drawing, shown))
        }
    };
    let code = row
        .text_color(drawing.theme.text_2)
        .cursor(CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Right, opens)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let press = match event.click_count {
                0 | 1 => Press::Place,
                2 => Press::Word,
                _ => Press::Line,
            };
            presses(event, press, window, cx);
        });
    (code, laid_out)
}

/// What a press on the code does, `at` saying where a position in the window is in it. One that brings the window to the
/// front does nothing here, and with shift it runs the selection on to there.
fn pressed(
    drawing: &Drawing,
    run: &Run,
    at: impl Fn(Point<Pixels>) -> CodePoint + 'static,
) -> impl Fn(&MouseDownEvent, Press, &mut Window, &mut App) + 'static {
    let mouse = Rc::clone(&drawing.mouse);
    let run = Rc::clone(run);
    move |event, press, window, cx| {
        if event.first_mouse {
            return;
        }
        let press = match event.modifiers.shift {
            true => Press::Extend,
            false => press,
        };
        let at = at(event.position);
        mouse.dragged_to.set(Some(at));
        mouse.pressed_at.set(Some(event.position));
        run(ChangeCommand::Press { at, press }, window, cx);
    }
}

/// A line of code as it was drawn: which side it is on, its text, and where gpui laid its characters out.
#[derive(Clone)]
struct LaidOutLine {
    side: Side,
    layout: TextLayout,
    text: SharedString,
    /// Where its tabs are drawn.
    tabs: Tabs,
}

impl LaidOutLine {
    /// The column of the line nearest to `position`, in the window: its start left of it, and its end right of it.
    fn column_at(&self, position: Point<Pixels>) -> usize {
        let Some(line) = self.layout.line_layout_for_index(0) else {
            return 0;
        };
        let origin = self.layout.bounds().origin;
        let byte = line
            .closest_index_for_position(position - origin, self.layout.line_height())
            .unwrap_or_else(|byte| byte);
        selection::column(&self.text, self.tabs.nearest_to(byte))
    }

    /// The character of the line that is at `position`, and the end of the line right of it.
    fn character_at(&self, position: Point<Pixels>) -> usize {
        let Some(line) = self.layout.line_layout_for_index(0) else {
            return 0;
        };
        let origin = self.layout.bounds().origin;
        let byte = line
            .index_for_position(position - origin, self.layout.line_height())
            .unwrap_or_else(|byte| byte);
        selection::column(&self.text, self.tabs.character_at(byte))
    }
}

/// `this`, the row `row` of the code, which tells the selection that follows the mouse where the mouse is, as its
/// lines `texts` place it: on a row with no line on the side of the selection, at the start of the row.
fn follows_the_mouse(
    this: Div,
    row: usize,
    texts: Vec<LaidOutLine>,
    drawing: &Drawing,
    run: &Run,
) -> Div {
    this.on_mouse_move(dragged(row, texts, drawing, run))
}

/// What a move of the mouse over the row `row` does: with its button down it drags the selection there, and with
/// its button up it ends a drag whose button was let go of elsewhere.
fn dragged(
    row: usize,
    texts: Vec<LaidOutLine>,
    drawing: &Drawing,
    run: &Run,
) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
    let column = move |side, at| {
        let mut texts = texts.iter();
        let text = texts.find(|text| text.side == side);
        text.map_or(0, |text| text.column_at(at))
    };
    drags_to(row, column, drawing, run)
}

/// The same over the room under the row `row`: that is the end of its line, so a drag from above has all of it and one
/// from below has nothing of it.
pub(super) fn dragged_under(
    row: usize,
    drawing: &Drawing,
    run: &Run,
) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
    drags_to(row, |_, _| usize::MAX, drawing, run)
}

fn drags_to(
    row: usize,
    column: impl Fn(Side, Point<Pixels>) -> usize + 'static,
    drawing: &Drawing,
    run: &Run,
) -> impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static {
    let selection = drawing.selection;
    let dragging = drawing.dragging();
    let mouse = Rc::clone(&drawing.mouse);
    let run = Rc::clone(run);
    move |event, window, cx| {
        let Some(selection) = selection.filter(|_| dragging) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            run(ChangeCommand::Release, window, cx);
            return;
        }
        if !mouse.drags(event.position) {
            return;
        }
        let side = selection.side();
        let column = column(side, event.position);
        let to = CodePoint { row, side, column };
        if mouse.dragged_to.get() != Some(to) {
            mouse.dragged_to.set(Some(to));
            run(ChangeCommand::Drag { to }, window, cx);
        }
    }
}

/// What letting go of the mouse over the code does: it ends the drag of the selection.
pub(super) fn release(
    drawing: &Drawing,
    run: &Run,
) -> impl Fn(&gpui::MouseUpEvent, &mut Window, &mut App) + 'static {
    let dragging = drawing.dragging();
    let run = Rc::clone(run);
    move |_, window, cx| {
        if dragging {
            run(ChangeCommand::Release, window, cx);
        }
    }
}

/// `this`, the header of a hunk at `row` of the code: a click on it shows the whole of its file, or its diff again.
fn opens_whole(this: Div, row: usize, run: &Run) -> Div {
    let run = Rc::clone(run);
    this.child(
        div()
            .id(("hunk", row))
            .debug_selector(move || format!("hunk:{row}"))
            .absolute()
            .inset_0()
            .cursor_pointer()
            .on_click(move |_, window, cx| run(ChangeCommand::ToggleWholeAt { row }, window, cx)),
    )
}

fn header(words: &SharedString, drawing: &Drawing) -> Div {
    scrolled(
        drawing,
        div().text_color(drawing.theme.muted).child(words.clone()),
    )
}

#[cfg(test)]
mod tests {
    use komrade_hq_shell::{FilePath, RowId, SelectedBy};
    use komrade_review_api::{FileAtHead, FileText};

    use super::*;
    use crate::fixtures;
    use crate::options::{ChangeOptions, DiffScope};
    use crate::state::{ChangeEvent, ChangeInput, ChangeState, Subject};
    use crate::view::{ChangeView, Extent};

    /// How high a line is, in points.
    const LINE: f32 = 20.;

    /// Three files of which each has one changed line.
    fn three_short_files() -> ChangeState {
        let patch = |path: &str| {
            format!(
                "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -20 +20 @@\n-old\n+line 20\n"
            )
        };
        let change = ChangeRef {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: "feature/notes".to_owned(),
        };
        let mut state = ChangeState::with_options(ChangeOptions {
            scope: DiffScope::AllFiles,
            ..ChangeOptions::default()
        });
        state.handle(ChangeInput::Show {
            subject: Subject::one(RowId::new("worktree:/work/notes"), change.clone()),
            by: SelectedBy::Me,
        });
        let patches = ["a.txt", "b.txt", "c.txt"].map(patch).concat();
        state.handle(ChangeInput::Content {
            change,
            message: Box::new(fixtures::snapshot(&patches)),
        });
        state
    }

    fn files(state: &ChangeState) -> &FilesView {
        match state.view() {
            ChangeView::Files(files) => files,
            other => panic!("the files, and not {other:?}"),
        }
    }

    /// Draws a frame of `state` in code of 30 lines that is scrolled down by `scrolled`: how far it is scrolled now, and
    /// where the code says that I came to.
    fn frame(sight: &mut Sight, state: &ChangeState, scrolled: f32) -> (f32, Option<Place>) {
        let files = files(state);
        let all = files.code.all_files().expect("every file");
        let height = 30. * LINE;
        let in_sight = InSight { scrolled, height };
        let scrolled = match sight.show(files, all, in_sight, LINE) {
            Some(ScrollTo::Row(row)) => row as f32 * LINE,
            Some(ScrollTo::Offset(y)) => -f32::from(y),
            None => scrolled,
        };
        // The code does not scroll past its end.
        let scrolled = scrolled.clamp(0., (all.rows() as f32 * LINE - height).max(0.));
        let top = (scrolled / LINE) as usize;
        let rows = top..(top + 30).min(all.rows());
        (scrolled, sight.in_view(all, rows, px(-scrolled)))
    }

    #[test]
    fn a_file_that_i_open_whole_is_where_i_am_until_i_scroll() {
        let mut state = three_short_files();
        let mut sight = Sight::default();
        let path = FilePath::new("b.txt");
        state.handle(ChangeInput::Command(ChangeCommand::SelectFile {
            path: path.clone(),
        }));
        assert_eq!(frame(&mut sight, &state, 0.), (0., None), "all is in sight");

        let asked = state.handle(ChangeInput::Command(ChangeCommand::ToggleWhole));
        let [ChangeEvent::WholeFileAsked { change, head, .. }] = &asked[..] else {
            panic!("the text is asked for, and not {asked:?}");
        };
        let lines: String = (1..=40).map(|number| format!("line {number}\n")).collect();
        state.handle(ChangeInput::FileRead {
            change: change.clone(),
            head: head.clone(),
            path,
            read: Ok(FileAtHead::Text {
                text: FileText::new(lines),
            }),
        });
        // The first file is at the top, and what I see of it stays there.
        assert_eq!(frame(&mut sight, &state, 0.), (0., None));
        assert_eq!(frame(&mut sight, &state, 0.), (0., None));

        state.handle(ChangeInput::Command(ChangeCommand::ToggleWhole));
        let head = files(&state).code.head().expect("a file");
        assert_eq!(head.path, FilePath::new("b.txt"));
        assert_eq!(head.extent, Extent::Changes);
        assert_eq!(frame(&mut sight, &state, 0.), (0., None));

        let all = files(&state).code.all_files().expect("every file");
        let third = all.first_row(2).expect("the third file");
        let came_to = sight.in_view(all, third..all.rows(), px(-(third as f32) * LINE));
        assert_eq!(came_to, Some(Place::File(2)), "I scrolled there");
    }
}
