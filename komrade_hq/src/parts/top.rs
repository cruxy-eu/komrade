//! The top of the window: what moves it, and the head of the list, with the lights of the window, the switch of factories
//! and the button that hides the list.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Div, IntoElement, MouseButton, MouseMoveEvent, Stateful, div, prelude::*, px,
};
use gpui_component::InteractiveElementExt as _;
use komrade_hq_shell::{Panel, ShellCommand};
use komrade_hq_theme::bits::{HEAD_HEIGHT, icon_button};
use komrade_hq_theme::{Icon, Theme};

use super::factories::OnShell;

/// Where the lights of the window are, from its left and its top.
pub(crate) const LIGHTS: (f32, f32) = (14., 16.);

/// Where the switch of factories starts, right of the lights.
const SWITCH_LEFT: f32 = 96.;

/// Where the button that shows the list starts, right of the lights.
const SHOW_LEFT: f32 = 79.;

/// Whether the window moves with the mouse when that moves next: it was pressed on the top of the window.
pub(crate) type Pressed = Rc<Cell<bool>>;

/// The strip along the top of the window that moves it, and that a double click does with what the system says. It is
/// drawn first, under the heads: a button in one of them keeps the mouse from it, and so does what is open over the
/// window.
pub(crate) fn handle(pressed: &Pressed) -> impl IntoElement + use<> {
    let press = |to: bool| {
        let pressed = Rc::clone(pressed);
        move || pressed.set(to)
    };
    let (down, up, out) = (press(true), press(false), press(false));
    let pressed = Rc::clone(pressed);
    div()
        .id("top-of-the-window")
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(HEAD_HEIGHT))
        .on_double_click(|_, window, _| window.titlebar_double_click())
        .on_mouse_down(MouseButton::Left, move |_, _, _| down())
        .on_mouse_up(MouseButton::Left, move |_, _, _| up())
        .on_mouse_up_out(MouseButton::Left, move |_, _, _| out())
        .on_mouse_move(move |event: &MouseMoveEvent, window, _| {
            let was_pressed = pressed.replace(false);
            if was_pressed && event.pressed_button == Some(MouseButton::Left) {
                window.start_window_move();
            }
        })
}

/// The head of the list, with the `switch` of factories when there is one.
pub(crate) fn of_the_list(switch: Option<AnyElement>, theme: &Theme, run: &OnShell) -> AnyElement {
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(SWITCH_LEFT))
        .pr(px(14.))
        .child(div().flex_1().min_w_0().flex().children(switch))
        .child(list_button(Panel::Shown, theme, run))
        .into_any_element()
}

/// What stands at the left of the main area while the list is hidden: room for the lights, and the button that shows it.
pub(crate) fn without_the_list(theme: &Theme, run: &OnShell) -> AnyElement {
    div()
        .flex_none()
        .pl(px(SHOW_LEFT))
        .child(list_button(Panel::Hidden, theme, run))
        .into_any_element()
}

/// The button that hides the list, or shows it again.
fn list_button(list: Panel, theme: &Theme, run: &OnShell) -> Stateful<Div> {
    let says = match list {
        Panel::Shown => "Hide the sidebar  \\",
        Panel::Hidden => "Show the sidebar  \\",
    };
    let run = Rc::clone(run);
    icon_button("sidebar", Icon::Sidebar, says, theme)
        .on_click(move |_, window, cx| run(ShellCommand::ToggleList, window, cx))
}
