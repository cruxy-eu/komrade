//! The list of every key, over the window: made of the commands that the shell and the features state.

use gpui::{Div, FontWeight, IntoElement, Window, div, prelude::*, px};
use komrade_hq_shell::{Group, KeyLine};
use komrade_hq_theme::{Icon, Theme};

use super::over::{OnClick, fitting, over};

const WIDTH: f32 = 820.;
const FREE_ABOVE: f32 = 0.06;

/// The part of the height of the window that the list takes at most. The rest of it is scrolled to.
const OF_THE_WINDOW: f32 = 0.88;

/// The groups of each column, from the top.
const COLUMNS: [&[Group]; 2] = [
    &[Group::GoTo, Group::Workspace],
    &[Group::Tabs, Group::Changes, Group::Window],
];

pub(crate) fn keys(
    keys: &[KeyLine],
    window: &Window,
    theme: &Theme,
    close: &OnClick,
) -> impl IntoElement + use<> {
    let on_click = OnClick::clone(close);
    let hover = theme.hover;
    let cross = div()
        .id("close")
        .p(px(5.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(Icon::Cross.in_colour(theme.muted));
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Keys"),
        )
        .child(cross);
    let columns = COLUMNS.map(|groups| {
        let groups = groups
            .iter()
            .filter_map(|group| of_group(*group, keys, theme));
        div().flex_1().min_w_0().children(groups)
    });
    let panel = div()
        .id("keys")
        .w(fitting(WIDTH, window))
        .max_h(window.viewport_size().height * OF_THE_WINDOW)
        .overflow_y_scroll()
        .px(px(26.))
        .py(px(22.))
        .text_color(theme.text_2)
        .child(head)
        .child(div().flex().gap(px(44.)).children(columns));
    over(
        panel.into_any_element(),
        FREE_ABOVE,
        window,
        theme,
        OnClick::clone(close),
    )
}

/// The lines of `group` under its title, when it has any.
fn of_group(group: Group, keys: &[KeyLine], theme: &Theme) -> Option<Div> {
    let mut lines = keys.iter().filter(|line| line.group == group).peekable();
    lines.peek()?;
    let lines = lines.map(|line| {
        div()
            .h(px(25.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(div().min_w_0().truncate().child(line.name))
            .child(
                div()
                    .flex_none()
                    .text_size(theme.small_size)
                    .text_color(theme.muted)
                    .child(line.caps),
            )
    });
    let title = div()
        .mt(px(16.))
        .mb(px(4.))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(group.title());
    Some(div().child(title).children(lines))
}
