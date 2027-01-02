//! The view of the terminals in sight, drawn with gpui: the grid of each session, what I am typing with an input method, and how its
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

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, Hsla, IntoElement, KeyBinding, KeyDownEvent, NoAction, Rgba,
    SharedString, Subscription, Window, div, prelude::*, px,
};
use komrade_hq_theme::Theme;
use komrade_kernel::SessionId;

use crate::colour::{Palette, Rgb};
use crate::state::{TerminalCommand, TerminalInput};
use crate::view::{ShownTerminal, Stand, TerminalsView};
use crate::{symbols, words};
use mouse::Pointer;
use row::PaintedRow;
use typing::Composing;

/// What the view does with what I do: it hands it to the state.
pub type Run = Rc<dyn Fn(TerminalInput, &mut Window, &mut App)>;

/// What the key that is pressed now types on my keyboard, with the shift and the option key that I hold and without `⌃`.
/// gpui does not say it, and the app asks the system.
pub type TypedNow = fn() -> Option<String>;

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

/// What the view of the terminals holds between two frames.
///
/// There is one place for the keys, however many terminals are in sight: the one that I am at has it.
pub struct TerminalPane {
    focus: FocusHandle,
    composing: Rc<RefCell<Composing>>,
    /// What is kept of each terminal in sight.
    kept: RefCell<BTreeMap<SessionId, Kept>>,
    typed_now: TypedNow,
    /// The font that draws the symbols that the font of the terminal lacks, when one is installed.
    symbols: Option<SharedString>,
    _focus_out: Subscription,
}

/// What is kept of one terminal for its next frame.
#[derive(Clone, Default)]
struct Kept {
    /// The rows as they were last shaped, each at its place on the screen.
    rows: Rc<RefCell<Vec<PaintedRow>>>,
    pointer: Rc<Pointer>,
}

impl TerminalPane {
    pub fn new(typed_now: TypedNow, window: &mut Window, cx: &mut App) -> Self {
        let focus = cx.focus_handle();
        let composing = Rc::<RefCell<Composing>>::default();
        // What I was making goes with the keys: the session would get it when I am back, after something else.
        let left = Rc::clone(&composing);
        let focus_out = window.on_focus_out(&focus, cx, move |_, window, _| {
            left.borrow_mut().end();
            window.refresh();
        });
        let installed = cx.text_system().all_font_names();
        let symbols = symbols::family_among(&installed).map(|family| family.to_owned().into());
        Self {
            focus,
            composing,
            kept: RefCell::default(),
            typed_now,
            symbols,
            _focus_out: focus_out,
        }
    }

    /// Whether what I type goes into a terminal, the one that I am at.
    pub fn has_the_keys(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Puts the keys in the terminal that I am at.
    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The terminal of `session` in all the room that its parent has, or none when that is not in sight.
    pub fn terminal(
        &self,
        session: &SessionId,
        terminals: &TerminalsView,
        theme: &Theme,
        run: &Run,
    ) -> Option<impl IntoElement + use<>> {
        let shown = terminals.of(session)?;
        let kept = {
            let mut kept = self.kept.borrow_mut();
            kept.retain(|session, _| terminals.of(session).is_some());
            kept.entry(session.clone()).or_default().clone()
        };
        if shown.is_mine {
            self.composing.borrow_mut().is_in(session);
        }
        let typed = Rc::clone(run);
        let option_key = shown.option_key;
        let typed_now = self.typed_now;
        let terminal = div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(shown.is_mine, |it| {
                it.key_context(CONTEXT)
                    .track_focus(&self.focus)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let press = typing::pressed(&event.keystroke, option_key, typed_now);
                        if let Some(press) = press {
                            typed(TerminalInput::Key(press), window, cx);
                            cx.stop_propagation();
                        }
                    })
            })
            .bg(drawn(shown.screen.background))
            .child(self.grid(shown, kept, theme, run))
            .children(stand(shown, theme, run));
        Some(terminal)
    }
}

/// How high the line is that says how the stream stands.
const STAND_HEIGHT: f32 = 34.;

/// The line over the end of the screen that says why the terminal is not live. It lies over the grid, which keeps its
/// size: another one would have the session drawn anew for a stream that is back in a moment.
fn stand(shown: &ShownTerminal, theme: &Theme, run: &Run) -> Option<AnyElement> {
    let says = words::stand(&shown.stand)?;
    let again = matches!(shown.stand, Stand::Ended(_)).then(|| {
        let run = Rc::clone(run);
        let hover = theme.hover;
        div()
            .id(format!("show the terminal of {} again", shown.session))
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
    use std::time::SystemTime;

    use gpui::{Context, InputHandler, Render, TestAppContext};

    use super::*;
    use crate::state::TerminalState;
    use typing::Typing;

    /// A window with a terminal, and with something else that takes the keys.
    struct Holder {
        state: TerminalState,
        pane: TerminalPane,
        elsewhere: FocusHandle,
    }

    impl Render for Holder {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let run: Run = Rc::new(|_, _, _| {});
            let (terminals, theme) = (self.state.view(), Theme::of_the_mockup(&[]));
            let terminal =
                |it: &ShownTerminal| self.pane.terminal(&it.session, terminals, &theme, &run);
            div()
                .size_full()
                .children(terminals.in_sight.iter().filter_map(terminal))
                .child(div().track_focus(&self.elsewhere))
        }
    }

    #[gpui::test]
    fn what_i_compose_is_typed_when_macos_takes_it_and_is_gone_when_the_keys_leave(
        cx: &mut TestAppContext,
    ) {
        let (holder, cx) = cx.add_window_view(|window, cx| {
            let mut state = TerminalState::new();
            let [claude, shell] = ["claude", "shell"].map(SessionId::from);
            let shows = TerminalInput::Show {
                in_sight: vec![shell, claude.clone()],
                at: Some(claude),
            };
            state.handle(shows, SystemTime::now().into());
            Holder {
                state,
                pane: TerminalPane::new(|| None, window, cx),
                elsewhere: cx.focus_handle(),
            }
        });
        let composing = cx.update(|window, cx| {
            window.activate_window();
            let holder = holder.read(cx);
            let (focus, composing) = (holder.pane.focus.clone(), &holder.pane.composing);
            let composing = Rc::clone(composing);
            window.focus(&focus, cx);
            composing
        });
        cx.run_until_parked();
        let said = Rc::new(RefCell::new(Vec::new()));
        let mut typing = Typing {
            composing: Rc::clone(&composing),
            cursor: Rc::default(),
            run: Rc::new({
                let said = Rc::clone(&said);
                move |input, _: &mut Window, _: &mut App| said.borrow_mut().push(input)
            }),
        };
        let typed = |text: &str| TerminalInput::Typed {
            text: text.to_owned(),
        };
        let shown = || composing.borrow().text().map(str::to_owned);

        cx.update(|window, cx| {
            typing.replace_and_mark_text_in_range(None, "´", None, window, cx);
            assert_eq!(shown().as_deref(), Some("´"));
            typing.replace_text_in_range(None, "é", window, cx);
            assert_eq!(shown(), None);
            typing.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
            typing.unmark_text(window, cx);
            assert_eq!(shown(), None);
            typing.replace_and_mark_text_in_range(None, "`", None, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(shown().as_deref(), Some("`"));

        cx.update(|window, cx| {
            let elsewhere = holder.read(cx).elsewhere.clone();
            window.focus(&elsewhere, cx);
        });
        cx.run_until_parked();
        assert_eq!(shown(), None);
        assert_eq!(*said.borrow(), [typed("é"), typed("にほ")]);
    }

    #[test]
    fn the_state_starts_with_the_colours_of_the_theme() {
        let theme = Theme::of_the_mockup(&[]);
        assert_eq!(palette(&theme), Palette::default());
    }
}
