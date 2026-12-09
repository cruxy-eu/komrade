//! The code: the diff of the file I am at, or of every file one after the other, in one column or in two.
//!
//! A line is never wrapped: the code scrolls sideways, and the numbers of the lines stay where they are.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Div, Hsla, IntoElement, IsZero, Pixels, Point,
    ScrollEvent, SharedString, Stateful, StyledText, UniformList, UniformListDecoration,
    UniformListScrollHandle, Window, div, pattern_slash, prelude::*, px, uniform_list,
};
use komrade_hq_theme::bits::nothing;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::{Layout, LineKind};

use super::Run;
use super::code::{Painted, PaintedCell, PaintedLine};
use super::files::lines;
use crate::files::DiffStyle;
use crate::state::ChangeCommand;
use crate::view::{Code, DiffView, FileHead, FilesView, Fold, Gutter};
use crate::whole::{Jump, Part, WholeDiff, WholeRow};
use crate::words;

/// The height of a line of code of the mockup, at its size.
const LINE_HEIGHT: f32 = 20.;

/// The room on each side of the numbers of a column of them: the sign of a line stands right after them.
const NUMBER_LEFT: f32 = 6.;
const NUMBER_RIGHT: f32 = 2.;

/// The width of the column that says whether a line is added or removed.
const SIGN_WIDTH: f32 = 12.;

/// The width of the edge of a line that is new since my last look.
const UNSEEN_EDGE: f32 = 2.;

/// How wide a stripe is on the side of a row that has no line, and how far it is from the next.
const STRIPE_WIDTH: f32 = 6.;
const STRIPE_INTERVAL: f32 = 6.;

/// What the rows of the code are drawn with: the look, how high a line is and how wide a column of the font of the
/// code, at the zoom I chose, and how far the code is scrolled sideways.
pub(super) struct Drawing {
    pub(super) theme: Theme,
    pub(super) line: Pixels,
    pub(super) column: Pixels,
    pub(super) sideways: Pixels,
}

impl Drawing {
    /// What the rows of `files` are drawn with, in `theme`, when a column of the font of the code is `column` wide.
    pub(super) fn of(files: &FilesView, column: Pixels, theme: &Theme) -> Self {
        let zoom = files.options.zoom.factor();
        Self {
            theme: theme.clone(),
            line: px(LINE_HEIGHT * zoom),
            column,
            sideways: column * files.sideways as f32,
        }
    }

    fn code_size(&self) -> Pixels {
        self.theme.code_size * (self.line / px(LINE_HEIGHT))
    }

    /// How wide a column of numbers of `digits` digits is.
    fn number_width(&self, digits: u32) -> Pixels {
        self.column * digits as f32 + px(NUMBER_LEFT + NUMBER_RIGHT)
    }
}

/// What a scroll of the code does sideways: it scrolls the code by whole columns of its font, and keeps what is
/// less than a column for the next one.
fn sideways(
    column: Pixels,
    left_over: &Rc<Cell<f32>>,
    run: &Run,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    let left_over = Rc::clone(left_over);
    let run = Rc::clone(run);
    move |event, window, cx| {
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
    files: &FilesView,
    diff: Option<&DiffView>,
    painted: Option<&Painted>,
    drawing: &Rc<Drawing>,
    left_over: &Rc<Cell<f32>>,
    run: &Run,
) -> impl IntoElement + use<> {
    let theme = &drawing.theme;
    let part = div().flex_1().min_w_0().flex().flex_col();
    let (Some(diff), Some(painted)) = (diff, painted) else {
        return part.child(toolbar(files, None, theme, run)).child(nothing(
            "No files",
            "This change has no file.",
            theme,
        ));
    };
    let body = if diff.head.fold == Fold::Collapsed {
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
        code(scroll, painted, diff.layout, diff.head.gutter, drawing)
    };
    part.child(toolbar(files, Some(&diff.head), theme, run))
        .child(
            div()
                .id("code")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .on_scroll(sideways(drawing.column, left_over, run))
                .child(body),
        )
}

/// The code of every file, one after the other, each under its head: its rows are drawn as they come in sight, and
/// a file is laid out and painted when one of its rows does.
pub(super) fn whole(
    scroll: &UniformListScrollHandle,
    files: &FilesView,
    whole: &WholeDiff,
    sight: &Rc<RefCell<Sight>>,
    drawing: &Rc<Drawing>,
    left_over: &Rc<Cell<f32>>,
    run: &Run,
) -> impl IntoElement + use<> {
    let theme = &drawing.theme;
    let rows = {
        let whole = whole.clone();
        let sight = Rc::clone(sight);
        let drawing = Rc::clone(drawing);
        let run = Rc::clone(run);
        move |range: Range<usize>, _: &mut Window, _: &mut App| {
            let mut sight = sight.borrow_mut();
            range
                .map(|row| whole_row(&whole, row, &mut sight, &drawing, &run))
                .collect::<Vec<AnyElement>>()
        }
    };
    let list = to_its_axis(uniform_list("every-file", whole.rows(), rows))
        .track_scroll(scroll)
        .with_decoration(Sticky {
            whole: whole.clone(),
            sight: Rc::clone(sight),
            drawing: Rc::clone(drawing),
            run: Rc::clone(run),
        })
        .flex_1()
        .min_h_0()
        .font_family(theme.mono.clone())
        .text_size(drawing.code_size())
        .line_height(drawing.line);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(toolbar(files, None, theme, run))
        .child(
            div()
                .id("code")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .on_scroll(sideways(drawing.column, left_over, run))
                .child(list),
        )
}

/// One row of every file.
fn whole_row(
    whole: &WholeDiff,
    row: usize,
    sight: &mut Sight,
    drawing: &Drawing,
    run: &Run,
) -> AnyElement {
    let Some(WholeRow { file, part }) = whole.row(row) else {
        return line(drawing).into_any_element();
    };
    let Some(head) = whole.head(file) else {
        return line(drawing).into_any_element();
    };
    match part {
        Part::Head => file_head(&head, drawing, run).into_any_element(),
        Part::Line(at) => match sight.painted(whole, file, &drawing.theme).lines().get(at) {
            Some(painted) => match whole.layout() {
                Layout::Unified => in_one_column(painted, head.gutter, drawing),
                Layout::Split => in_two_columns(painted, head.gutter, drawing),
            }
            .into_any_element(),
            None => line(drawing).into_any_element(),
        },
        Part::Note => note(&head, drawing, run).into_any_element(),
        Part::Gap => line(drawing).into_any_element(),
    }
}

/// The head of one file among every file: its path, what it gains and loses, and what became of it. A click shows
/// its lines or hides them.
fn file_head(head: &FileHead, drawing: &Drawing, run: &Run) -> Stateful<Div> {
    let theme = &drawing.theme;
    let quiet = |words: String| {
        div()
            .flex_none()
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(words)
    };
    let chevron = match head.fold {
        Fold::Expanded => Icon::ChevronDown,
        Fold::Collapsed => Icon::Chevron,
    };
    let path = head.path.clone();
    let run = Rc::clone(run);
    line(drawing)
        .id(SharedString::from(format!("head:{}", head.path)))
        .cursor_pointer()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .bg(theme.panel)
        .border_y_1()
        .border_color(theme.line)
        .font_family(theme.sans.clone())
        .on_click(move |_, window, cx| {
            run(
                ChangeCommand::ToggleFoldOf { path: path.clone() },
                window,
                cx,
            )
        })
        .child(chevron.in_colour(theme.muted))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(px(12.5))
                .child(head.path.to_string()),
        )
        .child(lines(head.added, head.removed, theme).text_size(theme.small_size))
        .children(words::file_status(&head.status).map(quiet))
        .children(words::remarks(head).into_iter().map(quiet))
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
    if head.fold == Fold::Collapsed {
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
    /// The whole diff whose files are painted: a whole diff that lays its files out otherwise is painted anew.
    of: Option<WholeDiff>,
    /// The files that are painted, by where they are among the listed files, the one painted last at the end.
    painted: Vec<(usize, Painted)>,
    /// The jump that the code made last.
    jumped: Option<Jump>,
    /// How far the code was scrolled in the first frame after the last jump, while I did not scroll since.
    settled: Option<Settled>,
    /// The file that the code last said is in view, so that it says so once.
    said: Option<usize>,
}

/// How the code stands after a jump.
#[derive(Clone, Copy)]
enum Settled {
    /// The jump was asked for, and no frame was drawn since.
    Asked,
    /// The first frame after it was scrolled this far, and I did not scroll since.
    At(Pixels),
}

/// How many painted files every file keeps: the ones in sight and some around them.
const PAINTED_FILES: usize = 32;

impl Sight {
    /// Takes in the whole diff that the view shows, and says whether the code has to jump.
    pub(super) fn show(&mut self, whole: &WholeDiff) -> Option<Jump> {
        if !self.of.as_ref().is_some_and(|of| of.lays_out_as(whole)) {
            self.painted.clear();
        }
        self.of = Some(whole.clone());
        if self.jumped == Some(whole.jump()) {
            return None;
        }
        self.jumped = Some(whole.jump());
        self.settled = Some(Settled::Asked);
        self.said = Some(whole.at());
        Some(whole.jump())
    }

    /// Lets go of every file, as the code shows another thing.
    pub(super) fn leave(&mut self) {
        *self = Self::default();
    }

    /// The file at `file` of `whole`, painted: once, for as long as it is among the files painted last.
    fn painted(&mut self, whole: &WholeDiff, file: usize, theme: &Theme) -> &Painted {
        let found = self.painted.iter().position(|(of, _)| *of == file);
        let painted = match found {
            Some(at) => self.painted.remove(at),
            None => {
                let diff = whole.lay_out(file).map(|mut diff| {
                    // A file that is collapsed has no lines to paint, and is painted as it is shown.
                    if diff.head.fold == Fold::Collapsed {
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

    /// The file in view when the code shows `top` at its top, scrolled to `offset`, when I scrolled there myself
    /// and it is another one than the code said last.
    fn in_view(&mut self, whole: &WholeDiff, top: usize, offset: Pixels) -> Option<usize> {
        match self.settled {
            Some(Settled::Asked) => {
                self.settled = Some(Settled::At(offset));
                return None;
            }
            Some(Settled::At(settled)) if settled == offset => return None,
            Some(Settled::At(_)) | None => self.settled = None,
        }
        let file = whole.row(top)?.file;
        if self.said == Some(file) {
            return None;
        }
        self.said = Some(file);
        Some(file)
    }
}

/// What is drawn over the top of every file: the head of the file whose lines are at the top, so that it stays in
/// sight while I scroll through them. It is also where the code says which file is in view as I scroll.
struct Sticky {
    whole: WholeDiff,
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
        _: Pixels,
        _: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let top = visible_range.start;
        let in_view = self
            .sight
            .borrow_mut()
            .in_view(&self.whole, top, scroll_offset.y);
        if let Some(path) = in_view
            .and_then(|file| self.whole.head(file))
            .map(|head| head.path)
        {
            let run = Rc::clone(&self.run);
            window.defer(cx, move |window, cx| {
                run(ChangeCommand::InView { path }, window, cx)
            });
        }
        let stuck = self
            .whole
            .row(top)
            .filter(|row| matches!(row.part, Part::Line(_) | Part::Note));
        // A decoration is placed where the rows are, as they are scrolled: the head is put back at the top of
        // what is in sight.
        div()
            .w(bounds.size.width)
            .pt(-scroll_offset.y)
            .children(
                stuck
                    .and_then(|row| self.whole.head(row.file))
                    .map(|head| file_head(&head, &self.drawing, &self.run)),
            )
            .into_any_element()
    }
}

/// The head of the code: the path of the file I am at with what it gains and loses, or how many files every file
/// is, and the two layouts.
fn toolbar(
    files: &FilesView,
    head: Option<&FileHead>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let quiet = |words: String| {
        div()
            .min_w_0()
            .truncate()
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(words)
    };
    let what = match head {
        Some(head) => div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.mono.clone())
                    .text_size(px(12.5))
                    .child(head.path.to_string()),
            )
            .child(lines(head.added, head.removed, theme).text_size(theme.small_size))
            .children(words::file_status(&head.status).map(quiet))
            .children(words::remarks(head).into_iter().map(quiet)),
        None => div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .child(div().text_size(px(12.5)).child(words::files(files.count)))
            .child(lines(files.added, files.removed, theme).text_size(theme.small_size)),
    };
    let layout = match &files.code {
        Code::File(diff) => Some(diff.layout),
        Code::Whole(whole) => Some(whole.layout()),
        Code::NoFile => None,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .py(px(7.))
        .border_b_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .child(what)
        .children(layout.map(|layout| {
            div()
                .ml_auto()
                .flex()
                .flex_none()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.line_2)
                .overflow_hidden()
                .child(
                    segment("Unified", layout == Layout::Unified, theme)
                        .id("lay-out-unified")
                        .cursor_pointer()
                        .on_click(lay_out(DiffStyle::Unified, run)),
                )
                .child(
                    segment("Split", layout == Layout::Split, theme)
                        .id("lay-out-split")
                        .cursor_pointer()
                        .on_click(lay_out(DiffStyle::Split, run)),
                )
        }))
}

/// One of the choices that stand side by side: it is `on` while it is the one in effect.
fn segment(label: &'static str, on: bool, theme: &Theme) -> Div {
    let segment = div().px(px(9.)).py(px(3.)).text_size(theme.small_size);
    let segment = if on {
        segment.bg(theme.select).text_color(theme.text)
    } else {
        segment.text_color(theme.muted)
    };
    segment.child(label)
}

/// What a click on the layout `style` does.
fn lay_out(style: DiffStyle, run: &Run) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let run = Rc::clone(run);
    move |_, window, cx| run(ChangeCommand::LayOut { style }, window, cx)
}

/// The lines of the diff of one file. Only the ones in sight are drawn.
fn code(
    scroll: &UniformListScrollHandle,
    painted: &Painted,
    layout: Layout,
    gutter: Gutter,
    drawing: &Rc<Drawing>,
) -> AnyElement {
    let lines = painted.lines();
    let drawn_with = Rc::clone(drawing);
    to_its_axis(uniform_list("code", lines.len(), move |range, _, _| {
        range
            .map(|at| match layout {
                Layout::Unified => in_one_column(&lines[at], gutter, &drawn_with),
                Layout::Split => in_two_columns(&lines[at], gutter, &drawn_with),
            })
            .collect()
    }))
    .track_scroll(scroll)
    .flex_1()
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

fn line(drawing: &Drawing) -> Div {
    div().relative().h(drawing.line).w_full().flex()
}

/// A row in one column: the numbers of the sides that the file has, the sign, and the code.
fn in_one_column(line: &PaintedLine, gutter: Gutter, drawing: &Drawing) -> Div {
    let theme = &drawing.theme;
    match line {
        PaintedLine::Hunk { both, .. } => self::line(drawing)
            .bg(theme.accent_soft)
            .children(gutter.old.map(|digits| number(None, digits, drawing)))
            .children(gutter.new.map(|digits| number(None, digits, drawing)))
            .child(sign(None, theme))
            .child(header(both, drawing)),
        PaintedLine::Code { old, new } => {
            // In one column a row with both sides is a line that did not change, and its text is on either.
            let shown = new.as_ref().or(old.as_ref());
            self::line(drawing)
                .map(|this| match shown {
                    Some(cell) => tinted(this, cell, theme),
                    None => this,
                })
                .children(
                    gutter
                        .old
                        .map(|digits| number(old.as_ref(), digits, drawing)),
                )
                .children(
                    gutter
                        .new
                        .map(|digits| number(new.as_ref(), digits, drawing)),
                )
                .child(sign(shown, theme))
                .children(shown.map(|cell| text(cell, drawing)))
        }
    }
}

/// A row in two columns, the old side next to the new one. A file that the change made has no old side, and one
/// that it removed no new side: the side it has takes the row.
fn in_two_columns(line: &PaintedLine, gutter: Gutter, drawing: &Drawing) -> Div {
    let theme = &drawing.theme;
    let side = || div().relative().h_full().flex_1().min_w_0().flex();
    let (old, new) = match line {
        PaintedLine::Hunk { old, new, .. } => {
            let of = |words: &SharedString, digits: u32| {
                side()
                    .bg(theme.accent_soft)
                    .child(number(None, digits, drawing))
                    .child(sign(None, theme))
                    .child(header(words, drawing))
            };
            (
                gutter.old.map(|digits| of(old, digits)),
                gutter.new.map(|digits| of(new, digits)),
            )
        }
        PaintedLine::Code { old, new } => {
            let of = |cell: &Option<PaintedCell>, digits: u32| match cell {
                Some(cell) => tinted(side(), cell, theme)
                    .child(number(Some(cell), digits, drawing))
                    .child(sign(Some(cell), theme))
                    .child(text(cell, drawing)),
                None => side().bg(pattern_slash(
                    theme.empty_line,
                    STRIPE_WIDTH,
                    STRIPE_INTERVAL,
                )),
            };
            (
                gutter.old.map(|digits| of(old, digits)),
                gutter.new.map(|digits| of(new, digits)),
            )
        }
    };
    let new = new.map(|new| match old {
        Some(_) => new.border_l_1().border_color(theme.line),
        None => new,
    });
    self::line(drawing).children(old).children(new)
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

/// A column of line numbers of one side, as wide as `digits` digits, with the number of `cell` when there is one.
fn number(cell: Option<&PaintedCell>, digits: u32, drawing: &Drawing) -> Div {
    div()
        .w(drawing.number_width(digits))
        .flex_none()
        .flex()
        .justify_end()
        .pl(px(NUMBER_LEFT))
        .pr(px(NUMBER_RIGHT))
        .text_color(drawing.theme.faint)
        .children(cell.map(|cell| cell.number.to_string()))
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

fn text(cell: &PaintedCell, drawing: &Drawing) -> Div {
    scrolled(
        drawing,
        div().text_color(drawing.theme.text_2).child(
            StyledText::new(cell.text.clone()).with_highlights(cell.colours.iter().cloned()),
        ),
    )
}

fn header(words: &SharedString, drawing: &Drawing) -> Div {
    scrolled(
        drawing,
        div().text_color(drawing.theme.muted).child(words.clone()),
    )
}
