//! The code: the diff of the file I am at, in one column or in two.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Hsla, IntoElement, SharedString, StyledText, Window,
    div, pattern_slash, prelude::*, px, uniform_list,
};
use komrade_hq_state::{Command, DiffStyle, DiffView, Layout, LineKind};

use super::bits::nothing;
use super::files::lines;
use crate::code::{Painted, PaintedCell, PaintedLine};
use crate::theme::Theme;
use crate::window::HqWindow;
use crate::words;

/// The height of a line of code of the mockup.
const LINE_HEIGHT: f32 = 20.;

/// The width of the column of line numbers of one side.
const NUMBER_WIDTH: f32 = 44.;

/// The width of the column that says whether a line is added or removed.
const SIGN_WIDTH: f32 = 18.;

/// The width of the edge of a line that is new since my last look.
const UNSEEN_EDGE: f32 = 2.;

/// How wide a stripe is on the side of a row that has no line, and how far it is from the next.
const STRIPE_WIDTH: f32 = 6.;
const STRIPE_INTERVAL: f32 = 6.;

pub(crate) fn diff(
    window: &HqWindow,
    diff: Option<&DiffView>,
    painted: Option<&Painted>,
    theme: &Theme,
    cx: &mut Context<HqWindow>,
) -> impl IntoElement {
    let part = div().flex_1().min_w_0().flex().flex_col();
    let (Some(diff), Some(painted)) = (diff, painted) else {
        return part.child(nothing("No files", "This change has no file.", theme));
    };
    let body = if diff.binary {
        nothing(
            "No text",
            "This file is no text, so it has no lines to show.",
            theme,
        )
        .into_any_element()
    } else if diff.hunks.is_empty() {
        nothing("No lines", "No line of this file changed.", theme).into_any_element()
    } else {
        code(window, painted, diff.layout, theme)
    };
    part.child(head(diff, theme, cx)).child(body)
}

/// The head of the code: the path of the file, what it gains and loses, and the two layouts.
fn head(diff: &DiffView, theme: &Theme, cx: &mut Context<HqWindow>) -> impl IntoElement {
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
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(px(12.5))
                .child(diff.path.clone()),
        )
        .child(lines(diff.added, diff.removed, theme).text_size(theme.small_size))
        .children(words::file_status(&diff.status).map(|status| {
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(status)
        }))
        .child(
            div()
                .ml_auto()
                .flex()
                .flex_none()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.line_2)
                .overflow_hidden()
                .child(
                    segment("Unified", diff.layout == Layout::Unified, theme)
                        .id("lay-out-unified")
                        .cursor_pointer()
                        .on_click(lay_out(DiffStyle::Unified, cx)),
                )
                .child(
                    segment("Split", diff.layout == Layout::Split, theme)
                        .id("lay-out-split")
                        .cursor_pointer()
                        .on_click(lay_out(DiffStyle::Split, cx)),
                ),
        )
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
fn lay_out(
    style: DiffStyle,
    cx: &mut Context<HqWindow>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |window: &mut HqWindow, _, gpui_window, cx| {
        window.command(Command::LayOut { style }, gpui_window, cx);
    })
}

/// The lines of the diff. Only the ones in sight are drawn.
fn code(window: &HqWindow, painted: &Painted, layout: Layout, theme: &Theme) -> AnyElement {
    let lines = painted.lines();
    let drawn_in = Rc::new(theme.clone());
    uniform_list("code", lines.len(), move |range, _, _| {
        range
            .map(|at| match layout {
                Layout::Unified => in_one_column(&lines[at], &drawn_in),
                Layout::Split => in_two_columns(&lines[at], &drawn_in),
            })
            .collect()
    })
    .track_scroll(window.code())
    .flex_1()
    .min_h_0()
    .font_family(theme.mono.clone())
    .text_size(theme.code_size)
    .line_height(px(LINE_HEIGHT))
    .into_any_element()
}

fn line() -> Div {
    div().relative().h(px(LINE_HEIGHT)).w_full().flex()
}

fn in_one_column(line: &PaintedLine, theme: &Theme) -> Div {
    match line {
        PaintedLine::Hunk { both, .. } => self::line()
            .bg(theme.accent_soft)
            .child(number(None, theme))
            .child(number(None, theme))
            .child(sign(None, theme))
            .child(header(both, theme)),
        PaintedLine::Code { old, new } => {
            // In one column a row with both sides is a line that did not change, and its text is on either.
            let shown = new.as_ref().or(old.as_ref());
            self::line()
                .map(|this| match shown {
                    Some(cell) => tinted(this, cell, theme),
                    None => this,
                })
                .child(number(old.as_ref(), theme))
                .child(number(new.as_ref(), theme))
                .child(sign(shown, theme))
                .children(shown.map(|cell| text(cell, theme)))
        }
    }
}

fn in_two_columns(line: &PaintedLine, theme: &Theme) -> Div {
    let side = || div().relative().h_full().flex_1().min_w_0().flex();
    let (old, new) = match line {
        PaintedLine::Hunk { old, new, .. } => {
            let of = |words: &SharedString| {
                side()
                    .bg(theme.accent_soft)
                    .child(number(None, theme))
                    .child(sign(None, theme))
                    .child(header(words, theme))
            };
            (of(old), of(new))
        }
        PaintedLine::Code { old, new } => {
            let of = |cell: &Option<PaintedCell>| match cell {
                Some(cell) => tinted(side(), cell, theme)
                    .child(number(Some(cell), theme))
                    .child(sign(Some(cell), theme))
                    .child(text(cell, theme)),
                None => side().bg(pattern_slash(
                    theme.empty_line,
                    STRIPE_WIDTH,
                    STRIPE_INTERVAL,
                )),
            };
            (of(old), of(new))
        }
    };
    self::line()
        .child(old)
        .child(new.border_l_1().border_color(theme.line))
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

/// The column of line numbers of one side, with the number of `cell` when there is one.
fn number(cell: Option<&PaintedCell>, theme: &Theme) -> Div {
    div()
        .w(px(NUMBER_WIDTH))
        .flex_none()
        .flex()
        .justify_end()
        .pr(px(10.))
        .text_color(theme.faint)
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

fn text(cell: &PaintedCell, theme: &Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(theme.text_2)
        .child(StyledText::new(cell.text.clone()).with_highlights(cell.colours.iter().cloned()))
}

fn header(words: &SharedString, theme: &Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(theme.muted)
        .child(words.clone())
}
