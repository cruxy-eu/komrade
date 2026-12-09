//! The small elements that several views share, as the mockup styles them.

use gpui::{Div, FontWeight, Hsla, SharedString, Stateful, div, prelude::*, px};

use crate::icons::Icon;
use crate::theme::Theme;

/// A key cap.
pub fn kbd(cap: &str, theme: &Theme) -> Div {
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
pub fn prop(theme: &Theme) -> Div {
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
pub fn toned_prop(colour: Hsla, soft: Hsla, theme: &Theme) -> Div {
    prop(theme).bg(soft).text_color(colour)
}

/// Whether something that the window offers to choose is what is in effect now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    InEffect,
    Offered,
}

/// A view of the list that I choose, drawn as the one that is shown while it is in effect.
pub fn chip(label: String, choice: Choice, theme: &Theme) -> Div {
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
pub fn status_dot(colour: Hsla, soft: Hsla) -> Div {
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
pub fn nothing(line: &str, under: &str, theme: &Theme) -> Div {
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

/// The title of a line of a menu, over its values.
pub fn menu_title(title: &str, theme: &Theme) -> Div {
    div()
        .px(px(6.))
        .pt(px(4.))
        .text_size(theme.fine_size)
        .text_color(theme.faint)
        .child(title.to_owned())
}

/// One value of a line of a menu, marked while it is the one in effect.
pub fn menu_choice(
    id: impl Into<SharedString>,
    label: &str,
    choice: Choice,
    theme: &Theme,
) -> Stateful<Div> {
    let chosen = choice == Choice::InEffect;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .text_color(if chosen { theme.text } else { theme.text_2 })
        .child(
            div()
                .w(px(12.))
                .flex_none()
                .children(chosen.then(|| Icon::Check.in_colour(theme.accent))),
        )
        .child(label.to_owned())
}
