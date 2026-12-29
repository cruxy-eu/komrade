//! The view of the questions, drawn with gpui: the list at the left, and the question that I am at next to it.
//!
//! It draws what [`QuestionsView`] shows and decides nothing: a click runs a command of the questions, through the [`Run`]
//! that the app hands in.

mod briefing;
mod list;
mod question;
mod row;

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{App, Div, ScrollHandle, SharedString, Stateful, Window, div, point, prelude::*, px};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::bits::{HEAD_HEIGHT, kbd, nothing, once};
use komrade_hq_theme::{Icon, Theme};

use crate::state::{Filter, Kept, QuestionsCommand, QuestionsView, RowView};
use crate::wheel::{Distance, Turn};
use crate::words;

/// What a click of the view does: it runs a command of the questions.
pub type Run = Rc<dyn Fn(QuestionsCommand, &mut Window, &mut App)>;

/// What hears of each turn of the wheel in the Briefing.
pub type OnTurn = Rc<dyn Fn(Turn, &mut Window, &mut App)>;

/// What a click on the way back does.
pub type Leave = Rc<dyn Fn(&mut Window, &mut App)>;

/// How much is left to see of what waits no more.
const DIMMED: f32 = 0.45;

/// The room that the lights of the window take at the left of the head.
const LIGHTS: f32 = 78.;

/// What the view is told that the questions do not hold.
pub struct Around {
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
    /// How large the window is.
    pub width: f32,
    pub height: f32,
    /// What I go back to from here.
    pub back_to: SharedString,
    pub movement: Movement,
}

/// Whether the system asks for things to move less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    Shown,
    Reduced,
}

/// What the view holds between two frames: how far the list and the question are scrolled.
#[derive(Default)]
pub struct QuestionsPane {
    rows: ScrollHandle,
    question: ScrollHandle,
    /// The question that leaves the Briefing stays as far scrolled as it was.
    leaves: ScrollHandle,
}

impl QuestionsPane {
    /// Has the row that I am at in sight, and its question from the top.
    pub fn show_the_selected(&self, view: &QuestionsView, now: Timestamp, zone: FixedOffset) {
        if let Some(at) = list::place_of_the_selected(view, now, zone) {
            self.rows.scroll_to_item(at);
        }
        self.leaves.set_offset(self.question.offset());
        self.question.set_offset(point(px(0.), px(0.)));
    }

    /// Scrolls the question in the Briefing.
    pub fn scroll(&self, by: Distance) {
        let offset = self.question.offset();
        let most = self.question.max_offset().y;
        let y = (offset.y - px(by.as_pixels())).clamp(-most, px(0.));
        self.question.set_offset(point(offset.x, y));
    }

    /// The question that I am at alone, in the whole window.
    pub fn briefing(
        &self,
        view: &QuestionsView,
        around: &Around,
        theme: &Theme,
        run: &Run,
        turned: OnTurn,
        leave: Leave,
    ) -> impl IntoElement + use<> {
        briefing::screen(self, view, around, theme, run, turned, leave)
    }

    /// The whole screen.
    pub fn screen(
        &self,
        view: &QuestionsView,
        around: &Around,
        theme: &Theme,
        run: &Run,
        leave: Leave,
    ) -> impl IntoElement + use<> {
        let list_width = list::width_in(around.width);
        let selected = view.selected.as_ref();
        let selected = view
            .rows
            .iter()
            .find(|it| Some(&it.question.id) == selected);
        let shown = match selected {
            Some(row) => self.scrolled(row, around, around.width - list_width, theme, run),
            None => no_question(view, theme, run),
        };
        div()
            .size_full()
            .flex()
            .bg(theme.bg)
            .child(list::list(view, &self.rows, around, list_width, theme, run))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(head(view, around, theme, run, leave))
                    .child(shown),
            )
    }

    fn scrolled(
        &self,
        row: &RowView,
        around: &Around,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> Div {
        let question = question::question(row, around, width, theme, run);
        div().flex_1().min_h_0().child(
            div()
                .id("question")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.question)
                .child(question.pt(px(60.)).pb(px(40.))),
        )
    }
}

/// The head over the question, with the way back.
fn head(view: &QuestionsView, around: &Around, theme: &Theme, run: &Run, leave: Leave) -> Div {
    let bright = theme.text;
    let has_a_briefing = view.filter == Filter::Open && view.selected.is_some();
    let run = Rc::clone(run);
    let to_the_briefing = div()
        .id("to-the-briefing")
        .occlude()
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::ToggleBriefing, window, cx);
        }))
        .child("Briefing");
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .px(px(16.))
        .text_color(theme.muted)
        .child(way_back(around, theme, leave))
        .children(has_a_briefing.then_some(to_the_briefing))
}

fn way_back(around: &Around, theme: &Theme, leave: Leave) -> Stateful<Div> {
    let bright = theme.text;
    div()
        .id("back")
        .occlude()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| leave(window, cx)))
        .child("‹")
        .child(around.back_to.clone())
}

/// What stands in the place of a question when I am at none.
fn no_question(view: &QuestionsView, theme: &Theme, run: &Run) -> Div {
    match view.filter {
        Filter::Decided => {
            let (says, under) = match view.kept {
                Kept::Kept => (words::NOTHING_DECIDED, ""),
                Kept::NotYet => (words::NOT_KEPT, words::NOT_KEPT_WHY),
            };
            nothing(says, under, theme)
        }
        Filter::Open => match view.not_known {
            Some(why) => {
                let (says, under) = words::not_known(why);
                nothing(says, under, theme)
            }
            None => {
                let under = match view.rows.is_empty() {
                    true => words::NOTHING_WAITS,
                    false => words::NOTHING_MORE_WAITS,
                };
                silence(view.came, under, theme, run)
            }
        },
    }
}

/// That nothing is open any more, with the way back, or how many came since.
fn silence(came: usize, waits: &str, theme: &Theme, run: &Run) -> Div {
    let (title, under, button) = match came {
        0 => (words::SILENCE.to_owned(), waits, words::GO_BACK),
        _ => (words::came(came), "", words::show(came)),
    };
    let run = Rc::clone(run);
    let hover = theme.hover;
    let button = div()
        .id("on-from-the-silence")
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(theme.raised)
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::GoOn, window, cx);
        }))
        .child(button)
        .child(kbd("↵", theme));
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .pb(px(HEAD_HEIGHT))
        .child(Icon::WalkieTalkie.in_colour(theme.faint).size(px(26.)))
        .child(nothing(&title, under, theme).flex_none())
        .child(button)
}
