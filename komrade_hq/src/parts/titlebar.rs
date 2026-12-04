//! The title bar: where the selection is, and how the stream of review stands.

use std::path::Path;

use gpui::{FontWeight, IntoElement, div, prelude::*, px};
use gpui_component::TitleBar;
use komrade_hq_shell::{Connection, words};
use komrade_hq_theme::bits::status_dot;
use komrade_hq_theme::{Icon, Theme};

/// The height of the title bar of the mockup.
pub(crate) const HEIGHT: f32 = 38.;

/// `crumbs` say where the selection is, and `connection` how the stream of review stands.
/// `socket` is where the daemon listens whose review the window follows. A window over fixtures follows none, so
/// it has no stream to say anything of.
pub(crate) fn titlebar(
    crumbs: &[String],
    connection: Connection,
    socket: Option<&Path>,
    theme: &Theme,
) -> impl IntoElement + use<> {
    let last = crumbs.len().saturating_sub(1);
    let crumbs = crumbs.iter().enumerate().flat_map(|(at, crumb)| {
        let word = if at == last && at > 0 {
            div()
                .text_color(theme.text)
                .font_weight(FontWeight::MEDIUM)
                .child(crumb.clone())
        } else {
            div().child(crumb.clone())
        };
        let chevron = (at > 0).then(|| Icon::Chevron.in_colour(theme.muted).into_any_element());
        chevron.into_iter().chain([word.into_any_element()])
    });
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
    TitleBar::new()
        .h(px(HEIGHT))
        .pl(px(88.))
        .bg(theme.panel)
        .border_color(theme.line)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(theme.muted)
                .children(crumbs),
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
                .child(status_dot(colour, soft))
                .child(label),
        )
}
