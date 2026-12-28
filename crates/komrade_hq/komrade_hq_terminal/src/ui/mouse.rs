//! The mouse over the grid, as the state takes it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    CursorStyle, DispatchPhase, FocusHandle, Hitbox, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window,
};

use super::Run;
use super::metrics::Metrics;
use super::typing::modifiers;
use crate::mouse::{MouseButton, MouseDid, MouseInput};
use crate::state::TerminalInput;

/// What the mouse did before.
#[derive(Default)]
pub(super) struct Pointer {
    /// The button that went down on the grid and is still down: the grid hears of it wherever the mouse goes.
    held: Cell<Option<MouseButton>>,
    /// What a scroll moved by less than a row, for the next one.
    left_over: Cell<f32>,
}

impl Pointer {
    /// How many whole rows a scroll by `rows` makes, with what was left over of the ones before.
    fn scrolled(&self, rows: f32, phase: TouchPhase) -> i32 {
        let before = match phase {
            TouchPhase::Started => 0.,
            _ => self.left_over.get(),
        };
        let moved = before + rows;
        self.left_over.set(moved.fract());
        moved.trunc() as i32
    }
}

fn button(button: gpui::MouseButton) -> Option<MouseButton> {
    match button {
        gpui::MouseButton::Left => Some(MouseButton::Left),
        gpui::MouseButton::Middle => Some(MouseButton::Middle),
        gpui::MouseButton::Right => Some(MouseButton::Right),
        gpui::MouseButton::Navigate(_) => None,
    }
}

/// Hands what the mouse does over the grid, which starts at `origin`, to the state for as long as this frame is shown.
pub(super) fn listen(
    pointer: &Rc<Pointer>,
    hitbox: &Hitbox,
    origin: Point<Pixels>,
    metrics: &Metrics,
    focus: &FocusHandle,
    run: &Run,
    window: &mut Window,
) {
    window.set_cursor_style(CursorStyle::IBeam, hitbox);
    let input = {
        let metrics = metrics.clone();
        move |did, position, held| {
            TerminalInput::Mouse(MouseInput {
                did,
                at: metrics.pointed(origin, position),
                modifiers: modifiers(held),
            })
        }
    };

    window.on_mouse_event({
        let (pointer, hitbox, focus) = (Rc::clone(pointer), hitbox.clone(), focus.clone());
        let (run, input) = (Rc::clone(run), input.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            let Some(button) = button(event.button) else {
                return;
            };
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                return;
            }
            window.focus(&focus, cx);
            pointer.held.set(Some(button));
            let did = MouseDid::Pressed {
                button,
                clicks: event.click_count,
            };
            run(input(did, event.position, event.modifiers), window, cx);
            cx.stop_propagation();
        }
    });

    window.on_mouse_event({
        let (pointer, run, input) = (Rc::clone(pointer), Rc::clone(run), input.clone());
        move |event: &MouseUpEvent, phase, window, cx| {
            let released = button(event.button).filter(|it| pointer.held.get() == Some(*it));
            if let Some(button) = released
                && phase == DispatchPhase::Capture
            {
                pointer.held.set(None);
                let did = MouseDid::Released { button };
                run(input(did, event.position, event.modifiers), window, cx);
            }
        }
    });

    window.on_mouse_event({
        let (pointer, hitbox) = (Rc::clone(pointer), hitbox.clone());
        let (run, input) = (Rc::clone(run), input.clone());
        move |event: &MouseMoveEvent, phase, window, cx| {
            let is_ours = pointer.held.get().is_some() || hitbox.is_hovered(window);
            if phase == DispatchPhase::Bubble && is_ours {
                run(
                    input(MouseDid::Moved, event.position, event.modifiers),
                    window,
                    cx,
                );
            }
        }
    });

    window.on_mouse_event({
        let (pointer, hitbox) = (Rc::clone(pointer), hitbox.clone());
        let (run, row) = (Rc::clone(run), metrics.row);
        move |event: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                return;
            }
            let rows = match event.delta {
                ScrollDelta::Lines(lines) => lines.y,
                ScrollDelta::Pixels(moved) => moved.y / row,
            };
            let rows = pointer.scrolled(rows, event.touch_phase);
            if rows != 0 {
                let did = MouseDid::Scrolled { rows };
                run(input(did, event.position, event.modifiers), window, cx);
            }
            cx.stop_propagation();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scroll_by_less_than_a_row_counts_with_the_next_one() {
        let pointer = Pointer::default();
        assert_eq!(pointer.scrolled(0.6, TouchPhase::Started), 0);
        assert_eq!(pointer.scrolled(0.6, TouchPhase::Moved), 1);
        assert_eq!(pointer.scrolled(-2.5, TouchPhase::Moved), -2);
        // Another scroll starts from nothing.
        assert_eq!(pointer.scrolled(-0.9, TouchPhase::Started), 0);
    }
}
