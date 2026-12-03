//! The bar at the foot of the window: the keys that work right now.

use gpui::{IntoElement, div, prelude::*, px};
use komrade_hq_shell::Hint;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::kbd;

pub(crate) fn hints(hints: &[Hint], theme: &Theme) -> impl IntoElement + use<> {
    div()
        .h(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(14.))
        .border_t_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .text_color(theme.faint)
        .text_size(theme.small_size)
        .overflow_hidden()
        .children(hints.iter().map(|hint| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .children(hint.keys.iter().map(|cap| kbd(cap, theme)))
                .child(hint.does)
        }))
}
