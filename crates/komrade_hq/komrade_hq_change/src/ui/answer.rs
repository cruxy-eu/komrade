//! What was said under a stamp, as it is drawn under its line.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Div, FontWeight, MouseButton, Pixels, Point,
    SharedString, UniformListDecoration, Window, div, prelude::*, px, size,
};
use komrade_hq_prose::ui::{self as prose, Opens};
use komrade_hq_shell::Clock;
use komrade_hq_theme::{Icon, Theme};

use super::Run;
use super::diff::{Drawing, SIGN_WIDTH, dragged_under, number_width, release};
use super::stamps::{BAR_LEFT, BAR_WIDTH, colour_of};
use crate::answers::{AnswerCommand, OpenAnswer, Said, Talk};
use crate::gap::{DrawnRows, Gap};
use crate::selection::Side;
use crate::stamps::StampView;
use crate::state::ChangeCommand;
use crate::words;

/// How wide the words are at most, and the room over them, under them and between two that were said.
const WIDEST: f32 = 600.;
const OVER_AND_UNDER: f32 = 12.;
const BETWEEN: f32 = 12.;

/// An open answer, with all that it is drawn with.
#[derive(Clone)]
pub(super) struct UnderItsLine {
    pub(super) answer: Arc<OpenAnswer>,
    pub(super) theme: Theme,
    pub(super) clock: Clock,
    /// How wide the code is, and a column of its font.
    pub(super) width: Pixels,
    pub(super) column: Pixels,
    pub(super) run: Run,
}

impl UnderItsLine {
    /// The rows of the code with room for it, in lines that are `line` high.
    pub(super) fn rows(&self, line: Pixels, window: &mut Window, cx: &mut App) -> DrawnRows {
        let room = size(
            AvailableSpace::Definite(self.width),
            AvailableSpace::MinContent,
        );
        let mut drawn = self.draw().into_any_element();
        let height = drawn.layout_as_root(room, window, cx).height;
        DrawnRows {
            gap: Some(Gap {
                after: self.answer.under.row,
                rows: (height / line).ceil() as usize,
            }),
        }
    }

    /// It takes the whole width, and its words are where the code of its side is.
    fn draw(&self) -> Div {
        let Self { answer, theme, .. } = self;
        let gutter = answer.under.gutter;
        let digits = match answer.under.side {
            Side::Unified => [gutter.old, gutter.new],
            Side::Old => [gutter.old, None],
            Side::New => [None, gutter.new],
        };
        let numbers = digits.into_iter().flatten();
        let numbers: Pixels = numbers.map(|it| number_width(self.column, it)).sum();
        let is_in_two = gutter.old.is_some() && gutter.new.is_some();
        let left = match answer.under.side {
            Side::New if is_in_two => self.width / 2.,
            Side::New | Side::Old | Side::Unified => px(0.),
        };
        let bar = div()
            .absolute()
            .left(left + px(BAR_LEFT))
            .top_0()
            .bottom_0()
            .w(px(BAR_WIDTH))
            .bg(colour_of(answer.asks, theme));
        let run = Rc::clone(&self.run);
        let opens: Opens = Rc::new(move |page, window, cx| {
            let command = AnswerCommand::OpenPage { page };
            run(ChangeCommand::Answer(command), window, cx);
        });
        let says = answer.says.iter().map(|it| self.said(it, &opens));
        let words = div()
            .max_w(px(WIDEST))
            .flex()
            .flex_col()
            .gap(px(BETWEEN))
            .children(says);
        div()
            .relative()
            .w(self.width)
            .bg(theme.panel_2)
            .pl(left + numbers + px(SIGN_WIDTH))
            .pr(px(24.))
            .py(px(OVER_AND_UNDER))
            .font_family(theme.sans.clone())
            .text_size(theme.text_size)
            .line_height(px(20.))
            .text_color(theme.text)
            .child(bar)
            .child(words)
    }

    fn said(&self, said: &Said, opens: &Opens) -> Div {
        let theme = &self.theme;
        let id = format!("said:{}", said.number);
        let drawn = prose::Drawn {
            theme,
            colour: theme.text_2,
            weight: FontWeight::NORMAL,
            ground: theme.raised,
            over_code: None,
            opens,
        };
        let blocks: Vec<Div> = said
            .text
            .iter()
            .enumerate()
            .map(|(at, it)| prose::block(&format!("{id}-{at}"), it, &drawn))
            .collect();
        let who = div()
            .flex()
            .gap(px(8.))
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(div().min_w_0().truncate().child(words::said_by(&said.by)))
            .child(
                div()
                    .flex_none()
                    .text_color(theme.faint)
                    .child(self.clock.moment(said.at)),
            );
        div()
            .debug_selector(move || id)
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(who)
            .children(blocks)
    }
}

/// Draws an open answer in the gap that the rows of `drawing` have for it.
pub(super) struct InTheGap {
    pub(super) open: UnderItsLine,
    pub(super) drawing: Rc<Drawing>,
    pub(super) run: Run,
}

impl UniformListDecoration for InTheGap {
    fn compute(
        &self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        line: Pixels,
        _: usize,
        _: &mut Window,
        _: &mut App,
    ) -> AnyElement {
        let height = line * self.drawing.rows.gap.map_or(0, |gap| gap.rows) as f32;
        let row = self.open.answer.under.row;
        // What is around the code does not hear of the mouse here, so this goes on with a drag of the selection and ends it.
        let answer = self
            .open
            .draw()
            .debug_selector(|| "the-answer".to_owned())
            .h(height)
            .overflow_hidden()
            .block_mouse_except_scroll()
            .on_mouse_move(dragged_under(row, &self.drawing, &self.run))
            .on_mouse_up(MouseButton::Left, release(&self.drawing, &self.run));
        // The rows are scrolled, and this with them.
        div()
            .pt(line * (row + 1) as f32)
            .child(answer)
            .into_any_element()
    }
}

/// The word that says that `stamp` was answered. A click on it opens the answer, or closes it when it is `open`.
pub(super) fn word(
    stamp: &StampView,
    open: Option<&OpenAnswer>,
    theme: &Theme,
    run: &Run,
) -> Option<Div> {
    match stamp.talk {
        Talk::WaitsForMe => {}
        Talk::Nothing | Talk::MineNotSent | Talk::MineOnItsWay | Talk::WithTheAgent => return None,
    }
    let is_open = open.is_some_and(|it| (&it.change, it.number) == (&stamp.change, stamp.number));
    let chevron = match is_open {
        true => Icon::ChevronDown,
        false => Icon::Chevron,
    };
    let (change, number) = (stamp.change.clone(), stamp.number);
    let run = Rc::clone(run);
    let word = div()
        .debug_selector(move || format!("answered:{number}"))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .text_color(theme.accent_text)
        .child(chevron.in_colour(theme.faint).size(px(12.)))
        .child(SharedString::from(words::ANSWERED));
    Some(
        word.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            if event.first_mouse {
                return;
            }
            let change = change.clone();
            let command = AnswerCommand::Toggle { change, number };
            run(ChangeCommand::Answer(command), window, cx);
        }),
    )
}
