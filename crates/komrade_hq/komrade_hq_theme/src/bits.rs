//! The small elements that several views share, as the mockup styles them.

use std::time::Duration;

use gpui::{
    App, ClickEvent, Div, FontWeight, SharedString, Stateful, Svg, TimedTransformation,
    Transformation, Window, div, prelude::*, px,
};
use gpui_component::tooltip::Tooltip;

use crate::icons::Icon;
use crate::theme::Theme;

/// What a click does that puts something else under the mouse: the second click of a double click was not meant for that,
/// and does nothing.
pub fn once(
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |click, window, cx| {
        if click.click_count() <= 1 {
            run(window, cx);
        }
    }
}

/// How often the window is shown again in a second for the rings that turn, at most. An agent works for a long time, and
/// each time the GPU draws the whole window.
const TURNS_AT: f32 = 15.;

/// `icon`, which turns around once in every `turn`. The window moves it in the scene that it
/// has, so no view is drawn again, and several that turn share each frame.
pub fn turning(icon: Svg, turn: Duration) -> Svg {
    let round = TimedTransformation::rotation(turn, Transformation::default());
    icon.with_timed_transformation(round.with_max_fps(TURNS_AT))
}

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

/// The letter that marks what has a name: a project, or a factory.
pub fn letter_mark(letter: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(theme.select)
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_2)
        .child(letter.into())
}

/// The height of the head of each part of the window: the list, the main area and the files at the side.
pub const HEAD_HEIGHT: f32 = 46.;

/// A button that is an icon alone, and says what it does when the mouse is on it. In a head, a press on it does not move
/// the window.
pub fn icon_button(
    id: &'static str,
    icon: Icon,
    says: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let says = says.into();
    let raised = theme.raised;
    div()
        .id(id)
        .occlude()
        .flex()
        .flex_none()
        .size(px(28.))
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(move |it| it.bg(raised))
        .tooltip(move |window, cx| Tooltip::new(says.clone()).build(window, cx))
        .child(icon.in_colour(theme.muted))
}

/// `inner` as a box that floats over the window: a menu, a list or a dialog. A click in it stays in it.
pub fn floating(id: &'static str, inner: Div, theme: &Theme) -> Stateful<Div> {
    inner
        .id(id)
        .occlude()
        .rounded(px(11.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .on_any_mouse_down(|_, window, cx| {
            // The keys stay where they are until the state moves them.
            window.prevent_default();
            cx.stop_propagation();
        })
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
