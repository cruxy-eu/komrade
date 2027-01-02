//! The lines that a question is about, as komrade read them: over each piece its file, next to each line its number.
//!
//! A line is never wrapped. All pieces are scrolled sideways as one, so their numbers and their files stand beside and over
//! what moves.

use std::cell::{Ref, RefCell};
use std::rc::Rc;

use gpui::{Div, FontWeight, ScrollHandle, SharedString, StyledText, div, point, prelude::*, px};
use komrade_hq_code::{Colours, colours_of};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{kbd, once};
use komrade_hq_theme::fade::fades_where_it_goes_on;
use komrade_questions_api::{CodeLines, CodePiece, CodeShown};

use super::Run;
use crate::code::{CodeIs, CodeShows, Sideways, rest_of_the_code};
use crate::state::{QuestionsCommand, RowView};
use crate::words;

/// How high a line is, the file over a piece, and what is between two pieces.
const LINE: f32 = 19.;
const FILE: f32 = 26.;
const BETWEEN: f32 = 12.;

/// The room around all of it, and between a number and its line.
const ROOM: f32 = 12.;

/// How far a key scrolls it.
const STEP: f32 = 64.;

/// What the view holds of the code of one question between two frames.
#[derive(Default)]
pub(super) struct CodePane {
    scrolled: ScrollHandle,
    /// Reading the colours takes longer than a frame may, so they stay for as long as the code is the same.
    painted: RefCell<Painted>,
}

#[derive(Default)]
struct Painted {
    code: Vec<CodePiece>,
    lines: Vec<Vec<Colours>>,
}

impl CodePane {
    pub(super) fn to_the_left(&self) {
        self.scrolled.set_offset(point(px(0.), px(0.)));
    }

    /// Scrolls it as far as `other` is.
    pub(super) fn as_far_as(&self, other: &Self) {
        self.scrolled.set_offset(other.scrolled.offset());
    }

    pub(super) fn scroll(&self, toward: Sideways) {
        let by = match toward {
            Sideways::Left => px(STEP),
            Sideways::Right => px(-STEP),
        };
        let offset = self.scrolled.offset();
        let most = self.scrolled.max_offset().x;
        let x = (offset.x + by).clamp(-most, px(0.));
        self.scrolled.set_offset(point(x, offset.y));
    }

    fn colours(&self, code: &[CodePiece], theme: &Theme) -> Ref<'_, Vec<Vec<Colours>>> {
        if self.painted.borrow().code != code {
            let lines = code.iter().map(|piece| {
                let lines: Vec<_> = text_of(piece).collect();
                colours_of(&piece.place.path, &lines, theme)
            });
            let lines = lines.collect();
            let code = code.to_vec();
            self.painted.replace(Painted { code, lines });
        }
        Ref::map(self.painted.borrow(), |it| &it.lines)
    }
}

fn text_of(piece: &CodePiece) -> impl Iterator<Item = &str> {
    let text = match &piece.lines {
        CodeLines::Here { text, .. } => text.as_slice(),
        CodeLines::LeftOut { .. } | CodeLines::Unknown => &[],
    };
    text.iter().map(|it| it.as_str())
}

/// The code of the question of `row`, when it has some.
pub(super) fn code(
    row: &RowView,
    is: &CodeIs,
    pane: &CodePane,
    theme: &Theme,
    run: &Run,
) -> Option<Div> {
    let code = &row.question.code;
    if code.is_empty() {
        return None;
    }
    let colours = pane.colours(code, theme);
    let column = || div().flex_none().flex().flex_col().line_height(px(LINE));
    let (mut numbers, mut lines) = (column().items_end(), column().min_w_full());
    let mut files = Vec::new();
    let mut top = 0.;
    let show = row.lines_that_show(is);
    for (at, (piece, show)) in code.iter().zip(show).enumerate() {
        if at > 0 {
            top += BETWEEN;
            numbers = numbers.child(div().h(px(BETWEEN)));
            lines = lines.child(div().h(px(BETWEEN)));
        }
        files.push(file(piece, theme).top(px(top)));
        top += FILE + LINE * show as f32;
        numbers = numbers.child(div().h(px(FILE)));
        lines = lines.child(div().h(px(FILE)));
        let mut text = text_of(piece);
        let first = piece.place.first.get();
        for (nth, number) in (0..show).zip(first..) {
            numbers = numbers.child(div().h(px(LINE)).child(number.to_string()));
            // One that is on its way has its room already, so nothing moves when it comes.
            let text = SharedString::from(text.next().unwrap_or_default().to_owned());
            let painted = colours.get(at).and_then(|it| it.get(nth));
            let text = StyledText::new(text).with_highlights(painted.cloned().unwrap_or_default());
            lines = lines.child(
                div()
                    .h(px(LINE))
                    .when((at, nth) == (0, 0), |it| {
                        it.debug_selector(|| "code-line".to_owned())
                    })
                    .child(text),
            );
        }
    }
    let shown = div()
        .relative()
        .flex()
        .gap(px(ROOM))
        .font_family(theme.mono.clone())
        .text_size(theme.code_size)
        .text_color(theme.text_2)
        .child(
            numbers
                .text_color(theme.faint)
                .debug_selector(|| "code-numbers".to_owned()),
        )
        .child(
            div()
                .id("code")
                .flex_1()
                .min_w_0()
                .flex()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&pane.scrolled)
                .whitespace_nowrap()
                .child(
                    lines
                        .relative()
                        .child(fades_where_it_goes_on(theme.panel_2)),
                ),
        )
        .children(files);
    let quiet = |says: String| {
        div()
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(says)
    };
    let stands = match is {
        CodeIs::Here | CodeIs::NotAsked | CodeIs::OnTheWay => None,
        CodeIs::NotRead { reason } => Some(quiet(words::code_not_read(reason))),
    };
    let is_not_all = code.iter().any(|it| match &it.lines {
        CodeLines::Unknown => true,
        CodeLines::Here { .. } | CodeLines::LeftOut { .. } => false,
    });
    let was_cleaned = code.iter().any(|it| match &it.lines {
        CodeLines::Here { shown, .. } => match shown {
            CodeShown::Cleaned => true,
            CodeShown::AsRead | CodeShown::Unknown => false,
        },
        CodeLines::LeftOut { .. } | CodeLines::Unknown => false,
    });
    let was_cleaned = was_cleaned.then(|| {
        quiet(words::CODE_WAS_CLEANED.to_owned())
            .debug_selector(|| "the-code-was-cleaned".to_owned())
    });
    Some(
        div()
            .debug_selector(|| "the-code".to_owned())
            .mb(px(4.))
            .px(px(ROOM))
            .py(px(8.))
            .rounded(px(8.))
            .bg(theme.panel_2)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(shown)
            .children(stands)
            .children(was_cleaned)
            .children(is_not_all.then(|| quiet(words::CODE_NOT_SHOWN.to_owned())))
            .children(the_rest(row, is, theme, run)),
    )
}

/// The file of `piece` with its lines, and where they were read.
fn file(piece: &CodePiece, theme: &Theme) -> Div {
    let place = &piece.place;
    div()
        .absolute()
        .left_0()
        .w_full()
        .h(px(FILE))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .text_color(theme.text)
                .font_weight(FontWeight::MEDIUM)
                .child(div().min_w_0().truncate().child(place.path.clone()))
                .child(div().flex_none().child(words::lines_of(piece))),
        )
        .children(words::read_from(&place.from).map(|says| {
            div()
                .flex_none()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(says)
        }))
}

/// How many lines there are, when not all of them show at first, and the way to them and back.
fn the_rest(row: &RowView, is: &CodeIs, theme: &Theme, run: &Run) -> Option<Div> {
    let all = rest_of_the_code(&row.question.code, is)?;
    let (before, after) = match row.code_shows {
        CodeShows::FirstLines => (words::so_many_lines(all), words::SHOWS_ALL),
        CodeShows::All => (String::new(), words::SHOWS_THE_FIRST),
    };
    let run = Rc::clone(run);
    let bright = theme.text;
    let button = div()
        .id("the-rest-of-the-code")
        .debug_selector(|| "the-rest-of-the-code".to_owned())
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::ToggleCode, window, cx);
        }))
        .children((!before.is_empty()).then_some(before))
        .child(kbd("Space", theme))
        .child(after);
    Some(div().flex().child(button))
}
