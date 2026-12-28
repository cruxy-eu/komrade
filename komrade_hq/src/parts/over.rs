//! What lies over the window until it closes: a panel over all of it, and a menu that drops from something in it.

use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, Div, ElementId, IntoElement, Pixels, Point, Stateful, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use komrade_hq_theme::{Icon, Theme};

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

/// Where a menu starts.
#[derive(Clone, Copy)]
pub(crate) enum DropsFrom {
    /// Under what holds it, from the left end of that.
    ItsLeft,
    /// Under what holds it, to the right end of that.
    ItsRight,
    /// Anywhere in the window.
    Point(Point<Pixels>),
}

/// The room that stays free beside a menu at the edge of the window.
const FREE_BESIDE_A_MENU: f32 = 8.;

/// `menu` over the window, held by a relative element of the height of its button. A click beside it does `close`, and
/// nothing else.
pub(crate) fn dropped(
    menu: Div,
    from: DropsFrom,
    window: &Window,
    theme: &Theme,
    close: OnClick,
) -> AnyElement {
    let menu = menu
        .id("menu")
        .occlude()
        .p(px(6.))
        .rounded(px(11.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .text_color(theme.text_2)
        .on_any_mouse_down(|_, window, cx| {
            // The keys stay where they are until the state moves them.
            window.prevent_default();
            cx.stop_propagation();
        });
    let beside = div()
        .id("beside-the-menu")
        .occlude()
        .size_full()
        .on_any_mouse_down(move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            close(window, cx);
        });
    let size = window.viewport_size();
    let beside = div().w(size.width).h(size.height).child(beside);
    let beside = anchored().position(point(px(0.), px(0.))).child(beside);
    let menu = anchored()
        .snap_to_window_with_margin(px(FREE_BESIDE_A_MENU))
        .child(menu);
    let menu = match from {
        DropsFrom::ItsLeft => menu.anchor(Anchor::TopLeft),
        DropsFrom::ItsRight => menu.anchor(Anchor::TopRight),
        DropsFrom::Point(at) => menu.position(at),
    };
    div()
        .absolute()
        .top_full()
        .map(|it| match from {
            DropsFrom::ItsRight => it.mt(px(6.)).right_0(),
            DropsFrom::ItsLeft | DropsFrom::Point(_) => it.mt(px(8.)).left_0(),
        })
        .child(deferred(beside).with_priority(1))
        .child(deferred(menu).with_priority(2))
        .into_any_element()
}

/// What stands above the lines of a menu that belong together.
pub(crate) fn heading(words: &str, theme: &Theme) -> Div {
    div()
        .px(px(10.))
        .pt(px(9.))
        .pb(px(3.))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(words.to_owned())
}

/// One line of a menu, with `right` at its end.
pub(crate) fn line_of_a_menu(
    id: impl Into<ElementId>,
    icon: Option<Icon>,
    title: &str,
    right: &str,
    is_at: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .h(px(34.))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .rounded(px(7.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match is_at {
            true => this.bg(theme.select).text_color(theme.text),
            false => this.hover(move |style| style.bg(hover)),
        })
        .children(icon.map(|icon| icon.in_colour(theme.muted)))
        .child(div().min_w_0().truncate().child(title.to_owned()))
        .child(
            div()
                .ml_auto()
                .flex_none()
                .pl(px(14.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(right.to_owned()),
        )
}
