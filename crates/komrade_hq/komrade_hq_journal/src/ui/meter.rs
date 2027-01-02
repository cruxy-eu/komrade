//! The meters at the right of the head: what is left at each forge.

use std::rc::Rc;

use gpui::{Div, FontWeight, SharedString, Stateful, div, prelude::*, px, relative};
use komrade_hq_shell::Clock;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;

use super::Run;
use crate::forge::{Length, Meter, Stands};
use crate::state::{JournalCommand, JournalView};

const HEIGHT: f32 = 28.;
const BAR_WIDTH: f32 = 64.;
const BAR_HEIGHT: f32 = 4.;

/// A meter for each forge, in the room that the rest of the head leaves.
pub(super) fn meters(view: &JournalView, clock: Clock, theme: &Theme, run: &Run) -> Div {
    let meters = view.meters(clock.now);
    let length = match meters.len() {
        0 | 1 => Length::Whole,
        _ => Length::Short,
    };
    let listed = view.filter.forge();
    let meters = meters.into_iter().map(|it| {
        let is_listed = listed == Some(&it.host);
        meter(it, is_listed, length, clock, theme, run)
    });
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .justify_end()
        .gap(px(4.))
        .children(meters)
}

fn meter(
    of: Meter,
    is_listed: bool,
    length: Length,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let (run, hover) = (Rc::clone(run), theme.select);
    let Meter { host, stands } = of;
    let (first, rest) = stands.says(length, clock);
    let colour = match stands {
        Stands::Left { .. } | Stands::LeftThen { .. } | Stands::WasFull { .. } => theme.text_2,
        Stands::Refused { .. } => theme.orange,
    };
    let bar = div()
        .flex_none()
        .w(px(BAR_WIDTH))
        .h(px(BAR_HEIGHT))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.line_2)
        .child(
            div()
                .h_full()
                .w(relative(stands.filled()))
                .rounded_full()
                .bg(theme.muted),
        );
    let id = SharedString::from(format!("meter:{host}"));
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector)
        .occlude()
        .h(px(HEIGHT))
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .rounded(px(7.))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_color(theme.muted)
        .map(|it| match is_listed {
            true => it.bg(theme.select),
            false => it.hover(move |style| style.bg(hover)),
        })
        .child(div().min_w_0().truncate().child(host.to_string()))
        .child(bar)
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(4.))
                .child(
                    div()
                        .text_color(colour)
                        .font_weight(FontWeight::MEDIUM)
                        .child(first),
                )
                .children((!rest.is_empty()).then_some(rest)),
        )
        .on_click(once(move |window, cx| {
            run(JournalCommand::PressMeter(host.clone()), window, cx);
        }))
}
