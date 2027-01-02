//! The field in which I type words to find something by.

use std::rc::Rc;

use gpui::{App, Div, Entity, Window, div, prelude::*, px};
use gpui_component::input::{Enter, Escape, Input, InputState, MoveDown};

use crate::{Icon, Theme};

/// A key that is no text in the field, and may leave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    Escape,
    Enter,
    Down,
}

/// The field of `input`, as wide as what holds it makes it. `pressed` is told of each [`FieldKey`], which then does nothing
/// else. In a head, a press on it does not move the window.
pub fn search_field(
    input: &Entity<InputState>,
    theme: &Theme,
    pressed: impl Fn(FieldKey, &mut Window, &mut App) + 'static,
) -> Div {
    let pressed = Rc::new(pressed);
    let tells = |key: FieldKey| {
        let pressed = Rc::clone(&pressed);
        move |window: &mut Window, cx: &mut App| {
            pressed(key, window, cx);
            cx.stop_propagation();
        }
    };
    let (escape, enter, down) = (
        tells(FieldKey::Escape),
        tells(FieldKey::Enter),
        tells(FieldKey::Down),
    );
    div()
        .h(px(28.))
        .occlude()
        .flex()
        .items_center()
        .gap(px(4.))
        .pl(px(10.))
        .rounded(px(7.))
        .bg(theme.raised)
        .capture_action(move |_: &Escape, window, cx| escape(window, cx))
        .capture_action(move |_: &Enter, window, cx| enter(window, cx))
        .capture_action(move |_: &MoveDown, window, cx| down(window, cx))
        .child(Icon::Search.in_colour(theme.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(input).appearance(false).bordered(false)),
        )
}
