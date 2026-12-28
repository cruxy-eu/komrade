//! The view of a terminal, drawn with gpui: the grid of its session, what I am typing with an input method, and how its
//! stream stands when it is not live.
//!
//! It draws what [`ShownTerminal`] shows and decides nothing: a key, a text, the mouse and the room that there is become a
//! [`TerminalInput`], which goes through the [`Run`] that the app hands in.
//!
//! # Keys
//!
//! A key that types a character is not taken when it goes down: macOS makes the text of it, alone or with the keys
//! around it, and that text is a [`TerminalInput::Typed`]. So an accent and its letter, and an input method, work as in any
//! field. Whoever is around the pane hears such a key go down, and leaves it alone while the pane
//! [has the keys](TerminalPane::has_the_keys). It also hears each key with `⌘`: those are the app's.
//!
//! # Drawing
//!
//! gpui draws a whole window anew for each frame, and keeps no part of an element. What is kept here is what costs
//! most: a row is shaped once, for as long as the state shows the same row.

mod grid;
mod lines;
mod metrics;
mod mouse;
mod row;
mod typing;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, Hsla, IntoElement, KeyBinding, KeyDownEvent, NoAction, Rgba,
    Window, div, prelude::*, px,
};
use komrade_hq_theme::Theme;

use crate::colour::{Palette, Rgb};
use crate::size::Size;
use crate::state::{TerminalCommand, TerminalInput};
use crate::view::{ShownTerminal, Stand};
use crate::words;
use mouse::Pointer;
use row::PaintedRow;
use typing::Composing;

/// What the view does with what I do: it hands it to the state.
pub type Run = Rc<dyn Fn(TerminalInput, &mut Window, &mut App)>;

/// The context of the keys while a terminal has them.
const CONTEXT: &str = "Terminal";

/// The keys that move from field to field elsewhere are typed in a terminal.
pub fn init(cx: &mut App) {
    cx.bind_keys(["tab", "shift-tab"].map(|key| KeyBinding::new(key, NoAction, Some(CONTEXT))));
}

/// The colours of the theme, for the state to draw with.
pub fn palette(theme: &Theme) -> Palette {
    Palette {
        foreground: from_the_theme(theme.text_2),
        background: from_the_theme(theme.bg),
        cursor: from_the_theme(theme.text),
        ansi: theme.terminal.map(from_the_theme),
    }
}

fn from_the_theme(colour: Hsla) -> Rgb {
    let Rgba { r, g, b, .. } = colour.into();
    let part = |part: f32| (part * 255.).round() as u8;
    Rgb {
        red: part(r),
        green: part(g),
        blue: part(b),
    }
}

fn drawn(Rgb { red, green, blue }: Rgb) -> Hsla {
    let part = |part: u8| f32::from(part) / 255.;
    Rgba {
        r: part(red),
        g: part(green),
        b: part(blue),
        a: 1.,
    }
    .into()
}

/// What the view of a terminal holds between two frames.
pub struct TerminalPane {
    focus: FocusHandle,
    /// The rows as they were last shaped, each at its place on the screen.
    rows: Rc<RefCell<Vec<PaintedRow>>>,
    /// How many cells there is room for, as the state was last told.
    told: Rc<Cell<Option<Size>>>,
    composing: Rc<RefCell<Composing>>,
    pointer: Rc<Pointer>,
}

impl TerminalPane {
    pub fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            rows: Rc::default(),
            told: Rc::default(),
            composing: Rc::default(),
            pointer: Rc::default(),
        }
    }

    /// Whether what I type goes into the terminal.
    pub fn has_the_keys(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Puts the keys in the terminal.
    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The terminal that `shown` shows, in all the room that its parent has.
    pub fn terminal(
        &self,
        shown: &ShownTerminal,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        self.composing.borrow_mut().is_in(&shown.session);
        let typed = Rc::clone(run);
        let option_key = shown.option_key;
        div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(press) = typing::pressed(&event.keystroke, option_key) {
                    typed(TerminalInput::Key(press), window, cx);
                    cx.stop_propagation();
                }
            })
            .bg(drawn(shown.screen.background))
            .child(self.grid(shown, theme, run))
            .children(stand(&shown.stand, theme, run))
    }
}

/// How high the line is that says how the stream stands.
const STAND_HEIGHT: f32 = 34.;

/// The line over the end of the screen that says why the terminal is not live. It lies over the grid, which keeps its
/// size: another one would have the session drawn anew for a stream that is back in a moment.
fn stand(stand: &Stand, theme: &Theme, run: &Run) -> Option<AnyElement> {
    let says = words::stand(stand)?;
    let again = matches!(stand, Stand::Ended(_)).then(|| {
        let run = Rc::clone(run);
        let hover = theme.hover;
        div()
            .id("show the terminal again")
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(theme.text)
            .hover(move |it| it.bg(hover))
            .on_click(move |_, window, cx| {
                run(
                    TerminalInput::Command(TerminalCommand::ShowAgain),
                    window,
                    cx,
                );
            })
            .child(words::SHOW_AGAIN)
    });
    let line = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(STAND_HEIGHT))
        .px(px(grid::ROOM_AT_THE_SIDES))
        .flex()
        .items_center()
        .gap(px(12.))
        .occlude()
        .bg(theme.panel)
        .border_t_1()
        .border_color(theme.line)
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(div().min_w_0().truncate().child(says))
        .children(again);
    Some(line.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_starts_with_the_colours_of_the_theme() {
        let theme = Theme::of_the_mockup(&[]);
        assert_eq!(palette(&theme), Palette::default());
    }
}
