//! The mouse over the grid, as the state takes it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    CursorStyle, DispatchPhase, FocusHandle, Hitbox, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window,
};
use komrade_kernel::SessionId;

use super::Run;
use super::metrics::Metrics;
use super::typing::modifiers;
use crate::mouse::{MouseButton, MouseDid, MouseInput};
use crate::state::TerminalInput;

/// What the mouse did before.
#[derive(Default)]
pub(super) struct Pointer {
    /// The buttons that went down on the grid and are still down: the grid hears of them wherever the mouse goes.
    held: RefCell<BTreeSet<MouseButton>>,
    /// What a scroll moved by less than a row, for the next one.
    left_over: Cell<f32>,
}

impl Pointer {
    fn press(&self, button: MouseButton) {
        self.held.borrow_mut().insert(button);
    }

    fn is_held(&self) -> bool {
        !self.held.borrow().is_empty()
    }

    /// The button that a release of `button` lets go, or none when no such one went down here.
    ///
    /// gpui makes the left button the right one while I hold `⌃`, each time it goes down or up. So when `⌃` was pressed
    /// or let go in between, the one that is let go is the other one of the two.
    fn release(&self, button: MouseButton) -> Option<MouseButton> {
        let mut held = self.held.borrow_mut();
        let other = match button {
            MouseButton::Left => Some(MouseButton::Right),
            MouseButton::Right => Some(MouseButton::Left),
            MouseButton::Middle => None,
        };
        [Some(button), other]
            .into_iter()
            .flatten()
            .find(|button| held.remove(button))
    }

    /// Lets go of every button that is still held: their releases never came.
    fn release_all(&self) -> BTreeSet<MouseButton> {
        self.held.take()
    }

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

/// The grid of `session` in one frame, over which the mouse is heard.
pub(super) struct Listener {
    pub session: SessionId,
    pub pointer: Rc<Pointer>,
    pub hitbox: Hitbox,
    /// The top left of the first cell.
    pub origin: Point<Pixels>,
    pub metrics: Metrics,
    pub focus: FocusHandle,
    pub run: Run,
}

impl Listener {
    /// Hands what the mouse does over the grid to the state for as long as this frame is shown.
    pub fn listen(self, window: &mut Window) {
        let Self {
            session,
            pointer,
            hitbox,
            origin,
            metrics,
            focus,
            run,
        } = self;
        window.set_cursor_style(CursorStyle::IBeam, &hitbox);
        let row = metrics.row;
        let input = move |did, position, held| TerminalInput::Mouse {
            session: session.clone(),
            did: MouseInput {
                did,
                at: metrics.pointed(origin, position),
                modifiers: modifiers(held),
            },
        };

        window.on_mouse_event({
            let (pointer, hitbox, focus) = (Rc::clone(&pointer), hitbox.clone(), focus);
            let (run, input) = (Rc::clone(&run), input.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                let Some(button) = button(event.button) else {
                    return;
                };
                if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                    return;
                }
                window.focus(&focus, cx);
                pointer.press(button);
                let did = MouseDid::Pressed {
                    button,
                    clicks: event.click_count,
                };
                run(input(did, event.position, event.modifiers), window, cx);
                cx.stop_propagation();
            }
        });

        window.on_mouse_event({
            let (pointer, run, input) = (Rc::clone(&pointer), Rc::clone(&run), input.clone());
            move |event: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let released = button(event.button).and_then(|button| pointer.release(button));
                if let Some(button) = released {
                    let did = MouseDid::Released { button };
                    run(input(did, event.position, event.modifiers), window, cx);
                }
            }
        });

        window.on_mouse_event({
            let (pointer, hitbox) = (Rc::clone(&pointer), hitbox.clone());
            let (run, input) = (Rc::clone(&run), input.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.pressed_button.is_none() {
                    for button in pointer.release_all() {
                        let did = MouseDid::Released { button };
                        run(input(did, event.position, event.modifiers), window, cx);
                    }
                }
                // A drag that began in another pane is not about this one.
                let is_over_it = event.pressed_button.is_none() && hitbox.is_hovered(window);
                let is_ours = pointer.is_held() || is_over_it;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_two_buttons_is_let_go_by_its_own_release() {
        let pointer = Pointer::default();
        pointer.press(MouseButton::Left);
        pointer.press(MouseButton::Right);
        assert_eq!(pointer.release(MouseButton::Left), Some(MouseButton::Left));
        assert!(pointer.is_held());
        assert_eq!(
            pointer.release(MouseButton::Right),
            Some(MouseButton::Right)
        );
        assert!(!pointer.is_held());
        assert_eq!(pointer.release(MouseButton::Left), None);
    }

    #[test]
    fn a_release_that_control_made_another_button_lets_go_of_the_one_that_is_down() {
        let pointer = Pointer::default();
        pointer.press(MouseButton::Left);
        assert_eq!(pointer.release(MouseButton::Right), Some(MouseButton::Left));
        pointer.press(MouseButton::Right);
        assert_eq!(pointer.release(MouseButton::Left), Some(MouseButton::Right));
        pointer.press(MouseButton::Left);
        assert_eq!(pointer.release(MouseButton::Middle), None);
        assert!(pointer.is_held());
    }

    #[test]
    fn a_button_whose_release_never_came_is_let_go_once() {
        let pointer = Pointer::default();
        pointer.press(MouseButton::Left);
        pointer.press(MouseButton::Middle);
        let left = [MouseButton::Left, MouseButton::Middle];
        assert_eq!(pointer.release_all(), left.into());
        assert_eq!(pointer.release_all(), [].into());
    }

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
