//! The title bar: the switch of factories, and how the stream of review stands.

use std::path::Path;

use gpui::{AnyElement, IntoElement, div, prelude::*, px};
use gpui_component::TitleBar;
use komrade_hq_shell::{Connection, Refreshing, words};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::status_dot;

/// The height of the title bar of the mockup.
pub(crate) const HEIGHT: f32 = 38.;

/// Where the switch of factories starts: right of the lights of the window.
const SWITCH_LEFT: f32 = 96.;

/// `switch` is the switch of factories, when it is drawn, in the `room` that the list under it takes. `connection` says
/// how the stream of review stands, and `refreshing` whether komrade asks the sources now, which is said here because
/// the title bar is always in sight.
/// `socket` is where the daemon listens whose review the window follows. A window over fixtures follows none, so
/// it has no stream to say anything of.
pub(crate) fn titlebar(
    switch: Option<AnyElement>,
    room: f32,
    connection: Connection,
    refreshing: Refreshing,
    socket: Option<&Path>,
    theme: &Theme,
) -> impl IntoElement + use<> {
    let (label, colour, soft) = match connection {
        _ if socket.is_none() => ("Fixtures", theme.muted, theme.raised),
        Connection::Live => (
            words::connection(Connection::Live),
            theme.green,
            theme.green_soft,
        ),
        Connection::Connecting => (
            words::connection(Connection::Connecting),
            theme.orange,
            theme.orange_soft,
        ),
        connection @ (Connection::NoDaemon | Connection::NotServed | Connection::NotKnown) => {
            (words::connection(connection), theme.red, theme.red_soft)
        }
    };
    let asking = refreshing == Refreshing::Asking;
    TitleBar::new()
        .h(px(HEIGHT))
        .pl(px(SWITCH_LEFT))
        .bg(theme.panel)
        .border_color(theme.line)
        .child(
            div()
                .flex()
                .max_w(px((room - SWITCH_LEFT).max(0.)))
                .children(switch),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .pr(px(14.))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                // It stands before the dot, so nothing moves while komrade asks.
                .children(asking.then(|| div().pr(px(6.)).text_color(theme.faint).child("asking…")))
                .child(status_dot(colour, soft))
                .child(label),
        )
}
