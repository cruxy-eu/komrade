//! The conversation of an open message: a line for each entry, under the one that it replies to.

use std::num::NonZeroU64;
use std::rc::Rc;

use gpui::{Div, FontWeight, Stateful, div, prelude::*, px};
use komrade_hq_shell::Clock;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;

use super::Run;
use crate::conversation::{Conversation, Said};
use crate::state::JournalCommand;
use crate::words;

/// How far a reply stands in from what it replies to.
const STEP: f32 = 14.;
/// A long exchange goes no further in than this many steps, or nothing of its lines is left.
const MOST_STEPS: usize = 5;

/// `open` is the number of the entry that is open.
pub(super) fn conversation(
    it: &Conversation,
    open: NonZeroU64,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Div {
    let begins = words::begins(it.begins);
    div()
        .debug_selector(|| "conversation".to_owned())
        .flex()
        .flex_col()
        .pt(px(12.))
        .child(heading("Its conversation"))
        .children(begins.map(|says| {
            div()
                .py(px(4.))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(says)
        }))
        .children(it.lines.iter().map(|it| line(it, open, clock, theme, run)))
}

pub(super) fn heading(says: &'static str) -> Div {
    div()
        .pb(px(4.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(says)
}

fn line(said: &Said, open: NonZeroU64, clock: Clock, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let number = said.entry.number;
    let hover = theme.hover;
    let steps = said.depth.min(MOST_STEPS) as f32;
    div()
        .id(("said", number.get()))
        .debug_selector(move || format!("said-{number}"))
        .ml(px(steps * STEP))
        .px(px(8.))
        .py(px(4.))
        .flex()
        .items_baseline()
        .gap(px(10.))
        .rounded(px(6.))
        .cursor_pointer()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text_2)
                .child(words::title(&said.entry, clock)),
        )
        .child(
            div()
                .flex_none()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(words::time(said.entry.at, clock.zone)),
        )
        .map(|it| match number == open {
            true => it.bg(theme.select),
            false => it.hover(move |style| style.bg(hover)),
        })
        .on_click(once(move |window, cx| {
            run(JournalCommand::OpenEntry(number), window, cx);
        }))
}
