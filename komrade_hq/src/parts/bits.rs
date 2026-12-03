//! The small elements that several parts share, as the mockup styles them.

use gpui::{Div, FontWeight, Hsla, div, prelude::*, px};

use crate::theme::Theme;

/// A key cap.
pub(crate) fn kbd(cap: &str, theme: &Theme) -> Div {
    div()
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_b_2()
        .border_color(theme.line_2)
        .bg(theme.panel_2)
        .font_family(theme.mono.clone())
        .text_size(px(11.))
        .text_color(theme.muted)
        .child(cap.to_owned())
}

/// One property of the selected row, in the strip.
pub(crate) fn prop(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(7.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(theme.raised)
        .text_color(theme.text_2)
        .text_size(theme.small_size)
}

/// A property in a colour of its own, on the soft tone of that colour.
pub(crate) fn toned_prop(colour: Hsla, soft: Hsla, theme: &Theme) -> Div {
    prop(theme).bg(soft).text_color(colour)
}

/// Whether something that the window offers to choose is what is in effect now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    InEffect,
    Offered,
}

/// A view of the list that I choose, drawn as the one that is shown while it is in effect.
pub(crate) fn chip(label: String, choice: Choice, theme: &Theme) -> Div {
    let chip = div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(12.))
        .border_1()
        .text_size(theme.small_size);
    let chip = if choice == Choice::InEffect {
        chip.border_color(theme.accent)
            .bg(theme.accent_soft)
            .text_color(theme.text)
    } else {
        chip.border_color(theme.line_2).text_color(theme.text_2)
    };
    chip.child(label)
}

/// A dot on the soft tone of its colour, as the one before `Live`.
pub(crate) fn status_dot(colour: Hsla, soft: Hsla) -> Div {
    div()
        .size(px(12.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(soft)
        .child(div().size(px(6.)).rounded_full().bg(colour))
}

/// What a part says when it has nothing to show: a line, and a quieter one under it when there is one.
pub(crate) fn nothing(line: &str, under: &str, theme: &Theme) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .px(px(24.))
        .child(
            div()
                .text_color(theme.muted)
                .font_weight(FontWeight::MEDIUM)
                .child(line.to_owned()),
        )
        .children((!under.is_empty()).then(|| {
            div()
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(under.to_owned())
        }))
}
