//! A terminal over a made-up session, in the place of Changes: how its view is held to the mockup, with no daemon and
//! no tabs yet.

use std::collections::VecDeque;

use chrono::{DateTime, Utc};
use gpui::{App, ClipboardItem, Div, KeyDownEvent, OperatingSystem, Window, div, prelude::*, px};
use komrade_hq_shell::{Focus, Zoom, command_for};
use komrade_hq_terminal::fixtures::Fixture;
use komrade_hq_terminal::ui::{Run, TerminalPane, palette};
use komrade_hq_terminal::{
    AttachId, COMMANDS, End, Half, KeysAt, Modifiers, MouseButton, MouseDid, MouseInput, Place,
    Pointed, Size, StreamSaid, TerminalConfig, TerminalEvent, TerminalInput, TerminalState,
    TerminalView,
};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::HEAD_HEIGHT;

use crate::native_key;

/// What a terminal over the fixtures shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalScene {
    /// This session, with the keys in it.
    Session(Fixture),
    /// The agent, while the keys are elsewhere.
    Elsewhere,
    /// The agent, with some of what it said selected.
    Selected,
    /// A stream that does not open.
    Connecting,
    /// A stream that broke off.
    Lost,
    /// A session that ended.
    Ended,
}

impl TerminalScene {
    fn fixture(self) -> Fixture {
        match self {
            Self::Session(fixture) => fixture,
            _ => Fixture::Agent,
        }
    }
}

/// The terminal, and the session that answers it. The session says again what I type, as a program that waits for a line
/// does.
pub(crate) struct FixtureTerminal {
    scene: TerminalScene,
    state: TerminalState,
    pane: TerminalPane,
    /// The last moment that the state was told. It is ahead of the clock: no moment is waited for.
    at: DateTime<Utc>,
    /// The size of the text that I chose since it was last asked for.
    zoomed: Option<Zoom>,
}

impl FixtureTerminal {
    pub fn new(scene: TerminalScene, zoom: Zoom, window: &mut Window, cx: &mut App) -> Self {
        komrade_hq_terminal::ui::init(cx);
        let palette = palette(Theme::of(cx));
        let mut this = Self {
            scene,
            state: TerminalState::with_config(TerminalConfig {
                palette,
                zoom,
                ..TerminalConfig::default()
            }),
            pane: TerminalPane::new(native_key::typed_now, window, cx),
            at: Utc::now(),
            zoomed: None,
        };
        let session = Some(scene.fixture().session());
        this.handle(TerminalInput::Show { session }, cx);
        if scene != TerminalScene::Elsewhere {
            this.pane.take_the_keys(window, cx);
        }
        this
    }

    /// Hands `input` to the state, and what the session makes of it, until there is nothing more to say.
    pub fn handle(&mut self, input: TerminalInput, cx: &mut App) {
        self.at = self.at.max(Utc::now());
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for event in self.state.handle(input, self.at) {
                match event {
                    TerminalEvent::WakeAt(at) => self.at = self.at.max(at),
                    TerminalEvent::Zoomed(zoom) => self.zoomed = Some(zoom),
                    _ => {}
                }
                inputs.extend(self.answer(event, cx));
            }
        }
    }

    /// The size of the text that I chose since this was last asked, for the settings.
    pub fn zoomed(&mut self) -> Option<Zoom> {
        self.zoomed.take()
    }

    fn answer(&self, event: TerminalEvent, cx: &mut App) -> Vec<TerminalInput> {
        let says = |attach, said| TerminalInput::Stream { attach, said };
        match event {
            TerminalEvent::Attach { attach, size, .. } => {
                let said = self.opens(size).into_iter();
                let said = said.map(|said| says(attach, said));
                said.chain(self.selects()).collect()
            }
            TerminalEvent::Resize { attach, size, .. } => vec![self.draws(attach, size)],
            TerminalEvent::Write { attach, bytes } if !bytes.starts_with(b"\x1b") => {
                let echo = String::from_utf8_lossy(&bytes).replace('\r', "\r\n");
                vec![says(attach, StreamSaid::Bytes(echo.into_bytes()))]
            }
            TerminalEvent::Copied { text } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                Vec::new()
            }
            TerminalEvent::PasteAsked => {
                let text = cx.read_from_clipboard().and_then(|it| it.text());
                text.map(|text| TerminalInput::Paste { text })
                    .into_iter()
                    .collect()
            }
            TerminalEvent::WakeAt(_) => vec![TerminalInput::Woke],
            TerminalEvent::Write { .. }
            | TerminalEvent::Detach { .. }
            | TerminalEvent::Zoomed(_) => Vec::new(),
        }
    }

    fn draws(&self, attach: AttachId, size: Size) -> TerminalInput {
        let said = StreamSaid::Bytes(self.scene.fixture().bytes(size));
        TerminalInput::Stream { attach, said }
    }

    /// What the stream says when it is attached to.
    fn opens(&self, size: Size) -> Vec<StreamSaid> {
        let drawn = StreamSaid::Bytes(self.scene.fixture().bytes(size));
        match self.scene {
            TerminalScene::Connecting => Vec::new(),
            TerminalScene::Lost => {
                let reason = "the daemon does not answer".to_owned();
                vec![StreamSaid::Opened, drawn, StreamSaid::Lost { reason }]
            }
            TerminalScene::Ended => {
                let ended = StreamSaid::Ended(End::SessionEnded);
                vec![StreamSaid::Opened, drawn, ended]
            }
            _ => vec![StreamSaid::Opened, drawn],
        }
    }

    /// A drag with shift, which selects here whatever the program does with the mouse.
    fn selects(&self) -> Vec<TerminalInput> {
        if self.scene != TerminalScene::Selected {
            return Vec::new();
        }
        let mouse = |did, row, column| {
            TerminalInput::Mouse(MouseInput {
                did,
                at: Pointed {
                    place: Place { row, column },
                    half: Half::Left,
                },
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            })
        };
        let button = MouseButton::Left;
        vec![
            mouse(MouseDid::Pressed { button, clicks: 1 }, 6, 2),
            mouse(MouseDid::Moved, 9, 35),
            mouse(MouseDid::Released { button }, 9, 35),
        ]
    }

    /// The row that the cursor is in, as text.
    #[cfg(test)]
    pub fn row_of_the_cursor(&self) -> String {
        let TerminalView::Terminal(shown) = self.state.view() else {
            return String::new();
        };
        let row = shown.screen.cursor_at.row;
        shown.screen.rows[row].text()
    }

    /// Whether a key that the window hears of is not for its commands: it ran one of the terminal, or it types there.
    pub fn takes(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut App) -> bool {
        if !self.pane.has_the_keys(window) {
            return false;
        }
        let name = event.keystroke.unparse(OperatingSystem::Mac);
        match command_for(COMMANDS, &name, Focus::Commands) {
            Some(command) => {
                self.handle(TerminalInput::Command(command), cx);
                cx.stop_propagation();
                true
            }
            None => !event.keystroke.modifiers.platform,
        }
    }

    /// The main area: the terminal under the room that the tabs will have.
    pub fn draw(&mut self, run: &Run, theme: &Theme, window: &Window, cx: &mut App) -> Div {
        let keys = match self.pane.has_the_keys(window) {
            true => KeysAt::Terminal,
            false => KeysAt::Elsewhere,
        };
        self.handle(TerminalInput::Keys(keys), cx);
        let terminal = match self.state.view() {
            TerminalView::Nothing => None,
            TerminalView::Terminal(shown) => Some(self.pane.terminal(shown, theme, run)),
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(px(HEAD_HEIGHT))
                    .border_b_1()
                    .border_color(theme.line),
            )
            .child(div().flex_1().min_h_0().children(terminal))
    }
}
