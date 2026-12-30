//! What is about to leave, for wherever I am: what I said, to which question, and "Undo".

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{Div, div, prelude::*, px};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;

use super::Run;
use crate::answers::{AnswerIs, Holds};
use crate::state::{Leaves, QuestionsCommand};
use crate::words;

/// How wide it is at most, so that "Undo" is not far from what it takes back.
const WIDEST: f32 = 800.;

/// What it asks for of a bar that has other things, and what it has at least: the time and "Undo".
const ASKS_FOR: f32 = 300.;
const NARROWEST: f32 = 150.;

/// Who gives way first where there is too little room: the question, how many more there are, and what I said. Why it
/// cannot leave is the last, and the time and "Undo" never do. Each takes all that is missing until nothing of it is left.
const QUESTION_GIVES: f32 = 1e27;
const OTHERS_GIVE: f32 = 1e18;
const ANSWER_GIVES: f32 = 1e9;
const REASON_GIVES: f32 = 1.;

/// What a bar has between its left and its right: what is about to leave, in the middle.
pub(super) fn between(
    leaves: Option<&Leaves>,
    now: Timestamp,
    zone: FixedOffset,
    theme: &Theme,
    run: &Run,
) -> Div {
    leaves.map_or_else(
        || div().flex_1(),
        |it| self::leaves(it, now, zone, theme, run),
    )
}

/// It takes the free room of the bar that it stands in.
pub fn leaves(leaves: &Leaves, now: Timestamp, zone: FixedOffset, theme: &Theme, run: &Run) -> Div {
    let id = leaves.question.id.clone();
    let run = Rc::clone(run);
    let bright = theme.text;
    let undo = div()
        .id("undo-what-leaves")
        .debug_selector(|| "undo what leaves".to_owned())
        // The bar is what moves the window.
        .occlude()
        .flex_none()
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::TakeBack(id.clone()), window, cx);
        }))
        .child("Undo");
    let gives_way = |by: f32, says: String| div().min_w_0().flex_shrink(by).truncate().child(says);
    let stands = words::how_mine_stands(&leaves.mine.is, now, zone);
    let stands = match &leaves.mine.is {
        AnswerIs::Held(Holds::Until(_)) => div().flex_none().child(stands),
        _ => gives_way(REASON_GIVES, stands),
    };
    let line = div()
        .min_w_0()
        .max_w(px(WIDEST))
        .flex()
        .items_center()
        .gap(px(12.))
        .text_size(px(12.5))
        .text_color(theme.muted)
        .child(
            gives_way(ANSWER_GIVES, words::leaves(leaves))
                .debug_selector(|| "what i said".to_owned())
                .text_color(theme.green),
        )
        .child(
            gives_way(QUESTION_GIVES, words::asks(&leaves.question))
                .debug_selector(|| "what it answers".to_owned()),
        )
        .child(stands)
        .children(words::and_others(leaves).map(|it| gives_way(OTHERS_GIVE, it)))
        .child(undo);
    div()
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(ASKS_FOR))
        .min_w(px(NARROWEST))
        .flex()
        .items_center()
        .justify_center()
        .child(line)
}
