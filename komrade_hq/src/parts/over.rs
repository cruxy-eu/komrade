//! What lies over the whole window until it closes.

use std::rc::Rc;

use gpui::{AnyElement, App, IntoElement, Pixels, Window, deferred, div, prelude::*, px};
use komrade_hq_theme::Theme;

/// What a click of a part does.
pub(crate) type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// The room that stays free at each side of a panel.
const FREE_BESIDE: f32 = 16.;

/// How wide a panel of `width` is in this window, which may be narrower.
pub(crate) fn fitting(width: f32, window: &Window) -> Pixels {
    px(width).min(window.viewport_size().width - px(2. * FREE_BESIDE))
}

/// `panel`, `below_the_top` of the height of the window under its top, over the dimmed window. A click beside it does
/// `close`, and nothing else.
pub(crate) fn over(
    panel: AnyElement,
    below_the_top: f32,
    window: &Window,
    theme: &Theme,
    close: OnClick,
) -> impl IntoElement + use<> {
    let dimmed = div()
        .id("over")
        .occlude()
        .absolute()
        .inset_0()
        .bg(theme.scrim)
        .flex()
        .items_start()
        .justify_center()
        .pt(window.viewport_size().height * below_the_top)
        .on_any_mouse_down(move |_, window, cx| {
            // The keys stay where they are until the state moves them.
            window.prevent_default();
            cx.stop_propagation();
            close(window, cx);
        })
        .child(
            div()
                .id("panel")
                .occlude()
                .rounded(px(11.))
                .border_1()
                .border_color(theme.line_2)
                .bg(theme.overlay)
                .shadow_lg()
                .overflow_hidden()
                .on_any_mouse_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(panel),
        );
    deferred(dimmed).with_priority(1)
}
