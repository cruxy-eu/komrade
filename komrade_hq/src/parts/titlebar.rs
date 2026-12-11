//! The title bar: where the selection is, how the stream of review stands, and the button that refreshes it.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, FontWeight, IntoElement, MouseButton, Transformation, Window,
    div, percentage, prelude::*, px,
};
use gpui_component::TitleBar;
use komrade_hq_shell::{Connection, Refreshing, words};
use komrade_hq_theme::bits::status_dot;
use komrade_hq_theme::{Icon, Theme};

/// The height of the title bar of the mockup.
pub(crate) const HEIGHT: f32 = 38.;

/// What a click on the refresh button does.
pub(crate) type Refresh = Rc<dyn Fn(&mut Window, &mut App)>;

/// How long the icon of a refresh that waits for the sources takes to turn once.
const TURN: Duration = Duration::from_millis(900);

/// `crumbs` say where the selection is, and `connection` how the stream of review stands.
/// `socket` is where the daemon listens whose review the window follows. A window over fixtures follows none, so
/// it has no stream to say anything of.
/// `refreshing` says whether a refresh waits for the sources, and `refresh` is what a click on its button does.
pub(crate) fn titlebar(
    crumbs: &[String],
    connection: Connection,
    socket: Option<&Path>,
    refreshing: Refreshing,
    refresh: Refresh,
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
                .child(refresh_button(connection, refreshing, refresh, theme))
                .child(div().w(px(4.)))
                .child(status_dot(colour, soft))
                .child(label),
        )
}

/// The button that asks review to ask its forges now, as `⌘R` does. Its icon turns while the refresh waits for the
/// sources, and is faint while there is no live stream to ask over.
fn refresh_button(
    connection: Connection,
    refreshing: Refreshing,
    refresh: Refresh,
    theme: &Theme,
) -> impl IntoElement + use<> {
    let colour = match (connection, refreshing) {
        (Connection::Live, Refreshing::Asking) => theme.text,
        (Connection::Live, Refreshing::Idle) => theme.muted,
        (
            Connection::Connecting
            | Connection::NoDaemon
            | Connection::NotServed
            | Connection::NotKnown,
            _,
        ) => theme.faint,
    };
    let icon = Icon::Refresh.in_colour(colour);
    let icon = match refreshing {
        Refreshing::Asking => icon
            .with_animation(
                "refreshing",
                Animation::new(TURN).repeat(),
                |icon, turned| icon.with_transformation(Transformation::rotate(percentage(turned))),
            )
            .into_any_element(),
        Refreshing::Idle => icon.into_any_element(),
    };
    div()
        .id("refresh")
        .w(px(26.))
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|button| button.bg(theme.hover))
        // The title bar moves the window on a press that nothing took.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| refresh(window, cx))
        .child(icon)
}
