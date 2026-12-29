//! What is about to leave, for wherever I am: what I said, to which question, and "Undo".

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{IntoElement, div, prelude::*, px};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;

use super::Run;
use crate::state::{Leaves, QuestionsCommand};
use crate::words;

/// How wide it is at most.
const WIDTH: f32 = 640.;

pub fn leaves(
    leaves: &Leaves,
    now: Timestamp,
    zone: FixedOffset,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let id = leaves.question.id.clone();
    let run = Rc::clone(run);
    let bright = theme.text;
    let undo = div()
        .id("undo-what-leaves")
        .debug_selector(|| "undo what leaves".to_owned())
        .flex_none()
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::TakeBack(id.clone()), window, cx);
        }))
        .child("Undo");
    let others = words::and_others(leaves);
    div()
        .id("what-leaves")
        // What is under it is another thing to click.
        .occlude()
        .max_w(px(WIDTH))
        .px(px(14.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(theme.select)
        .shadow_lg()
        .flex()
        .items_center()
        .gap(px(12.))
        .text_color(theme.muted)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.green)
                .child(words::leaves(leaves)),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(words::asks(&leaves.question)),
        )
        .child(
            div()
                .flex_none()
                .child(words::how_mine_stands(&leaves.mine.is, now, zone)),
        )
        .children(others.map(|it| div().flex_none().child(it)))
        .child(undo)
}
