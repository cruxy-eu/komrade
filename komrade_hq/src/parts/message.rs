//! What is said at the bottom of the window: what komrade is doing because I asked for it, or did outside the window, and what
//! a feature has to say wherever I am.

use gpui::{AnyElement, IntoElement, SharedString, div, prelude::*, px};
use komrade_hq_theme::Theme;

/// `lines` above each other, in the middle at the bottom of the window. The mouse goes through beside them.
pub(crate) fn at_the_bottom(lines: Vec<AnyElement>) -> impl IntoElement + use<> {
    div()
        .absolute()
        .bottom(px(18.))
        .left_0()
        .right_0()
        .px(px(18.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .children(lines)
}

pub(crate) fn message(says: SharedString, theme: &Theme) -> impl IntoElement + use<> {
    div()
        .px(px(14.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(theme.select)
        .shadow_lg()
        .text_color(theme.text_2)
        .child(says)
}
