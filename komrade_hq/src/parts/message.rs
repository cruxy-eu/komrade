//! The short message at the bottom of the window: what komrade is doing because I asked for it, or did outside the window.

use gpui::{IntoElement, SharedString, div, prelude::*, px};
use komrade_hq_theme::Theme;

/// `says`, in the middle at the bottom of the window. The mouse goes through beside it.
pub(crate) fn message(says: SharedString, theme: &Theme) -> impl IntoElement + use<> {
    div()
        .absolute()
        .bottom(px(18.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px(px(14.))
                .py(px(7.))
                .rounded(px(8.))
                .bg(theme.select)
                .shadow_lg()
                .text_color(theme.text_2)
                .child(says),
        )
}
