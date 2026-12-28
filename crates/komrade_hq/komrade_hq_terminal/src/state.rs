//! The state of the terminals of one window: which session is in front, what is on its screen, and what I do there.

use std::collections::BTreeMap;

use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;

use crate::colour::Palette;
use crate::emulator::{Emulator, SelectBy, Wanted};
use crate::keys::{self, KeyPress, Modifiers, OPTION_KEY};
use crate::modes::MouseReports;
use crate::mouse::{self, MouseButton, MouseDid, MouseInput, Pointed, Reported};
use crate::size::{Size, SizeWeight};
use crate::view::{End, Place, ShownTerminal, Stand, TerminalView};

/// What names one attach to a session, so that what a stream says after I left it is not taken for the next one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AttachId(u64);

/// Whether I look at the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Attention {
    /// It is in front.
    #[default]
    InFront,
    /// It is behind another one, or another app is in front.
    Behind,
}

/// Where the keys go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeysAt {
    /// Into the terminal that is shown.
    Terminal,
    #[default]
    Elsewhere,
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInput {
    /// The tab of `session` is in front, or none of a session is.
    Show {
        session: Option<SessionId>,
    },
    /// `session` is gone, or its tab was closed: nothing is kept of its screen.
    Forget {
        session: SessionId,
    },
    /// The stream of `attach` said something.
    Stream {
        attach: AttachId,
        said: StreamSaid,
    },
    /// The tab has room for this many cells.
    Resized(Size),
    /// The window came to the front, or left it.
    Window(Attention),
    /// The keys went into the terminal, or left it.
    Keys(KeysAt),
    /// I pressed a key while the keys are in the terminal.
    Key(KeyPress),
    /// An input method made this text of several keys, such as an accent and its letter.
    Typed {
        text: String,
    },
    /// The text on the clipboard, which [`TerminalEvent::PasteAsked`] asked for, or that I dropped on the terminal.
    Paste {
        text: String,
    },
    Mouse(MouseInput),
    /// Something I did, by a key or from the palette.
    Command(TerminalCommand),
    /// The moment of [`TerminalEvent::WakeAt`] was reached.
    Woke,
}

/// What the stream of a terminal says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamSaid {
    /// It is open, and what follows starts on an empty screen. A stream that was lost says it again.
    Opened,
    /// The terminal wrote this. The app hands over everything that waits as one, so a burst is drawn once.
    Bytes(Vec<u8>),
    /// It is over.
    Ended(End),
    /// It broke off, and the app is opening it again under the same name.
    Lost { reason: String },
}

/// Something I did in a terminal that is no key for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalCommand {
    /// Copy what I selected.
    Copy,
    /// Type what is on the clipboard.
    Paste,
    /// Select everything on the screen.
    SelectAll,
    /// Show the session again, after its terminal ended.
    ShowAgain,
}

/// What the app does for the terminals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Attach to `session`, with a terminal of this size, and follow what it writes.
    Attach {
        attach: AttachId,
        session: SessionId,
        size: Size,
        weight: SizeWeight,
    },
    /// The terminal of `attach` has another size, or its size counts for another weight.
    Resize {
        attach: AttachId,
        size: Size,
        weight: SizeWeight,
    },
    /// Write these bytes to the terminal of `attach`.
    Write { attach: AttachId, bytes: Vec<u8> },
    /// Let go of `attach`. Its session runs on.
    Detach { attach: AttachId },
    /// Put this text on the clipboard: I copied it, or what runs in the session did.
    Copied { text: String },
    /// I want to paste: the app answers with [`TerminalInput::Paste`].
    PasteAsked,
    /// Come back with [`TerminalInput::Woke`] at this moment.
    WakeAt(Timestamp),
}

/// How the terminals of a window are set up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalConfig {
    pub palette: Palette,
}

/// The terminal of one session, for as long as the window knows it.
#[derive(Debug)]
struct Terminal {
    emulator: Emulator,
    stand: Stand,
    /// The attach whose stream feeds it. There is none while another session is in front, and once it ended.
    attach: Option<AttachId>,
    /// The stream opened again: what is on the screen goes once it writes something.
    starts_anew: bool,
    /// The update that is held back, by its number, and until when.
    held: Option<(u64, Timestamp)>,
    /// Where the program was last told that the keys are.
    told_keys: Option<KeysAt>,
}

impl Terminal {
    /// The attach that takes what I type.
    fn live(&self) -> Option<AttachId> {
        self.attach.filter(|_| self.stand == Stand::Live)
    }

    fn write(&self, bytes: Vec<u8>) -> Vec<TerminalEvent> {
        match self.live() {
            Some(attach) if !bytes.is_empty() => vec![TerminalEvent::Write { attach, bytes }],
            _ => Vec::new(),
        }
    }

    /// Starts the attach of `session` that `attach` names.
    fn attach(
        &mut self,
        attach: AttachId,
        session: SessionId,
        size: Size,
        weight: SizeWeight,
    ) -> TerminalEvent {
        self.attach = Some(attach);
        self.stand = Stand::Connecting;
        self.emulator.resize(size);
        TerminalEvent::Attach {
            attach,
            session,
            size,
            weight,
        }
    }

    /// Lets go of its attach, when it has one.
    fn detach(&mut self) -> Option<TerminalEvent> {
        self.held = None;
        self.told_keys = None;
        let attach = self.attach.take()?;
        Some(TerminalEvent::Detach { attach })
    }

    fn hear(&mut self, said: StreamSaid, palette: &Palette, now: Timestamp) -> Vec<TerminalEvent> {
        match said {
            StreamSaid::Opened => {
                self.stand = Stand::Live;
                self.starts_anew = true;
                self.told_keys = None;
                self.held = None;
                Vec::new()
            }
            StreamSaid::Bytes(bytes) => {
                if std::mem::take(&mut self.starts_anew) {
                    self.emulator = Emulator::new(self.emulator.size(), palette.clone());
                }
                let wanted = self.emulator.read(&bytes);
                self.answer(wanted, now)
            }
            StreamSaid::Ended(end) => {
                self.stand = Stand::Ended(end);
                self.attach = None;
                self.held = None;
                Vec::new()
            }
            StreamSaid::Lost { reason } => {
                self.stand = Stand::Lost { reason };
                self.held = None;
                Vec::new()
            }
        }
    }

    /// Shows an update that was held back for as long as it may be.
    fn wake(&mut self, now: Timestamp) -> Vec<TerminalEvent> {
        if self.held.is_none_or(|(_, until)| now < until) {
            return Vec::new();
        }
        let wanted = self.emulator.stop_waiting();
        self.answer(wanted, now)
    }

    fn answer(&mut self, wanted: Vec<Wanted>, now: Timestamp) -> Vec<TerminalEvent> {
        let mut events = Vec::new();
        for wanted in wanted {
            match wanted {
                Wanted::Answer(bytes) => events.extend(self.write(bytes)),
                Wanted::Copy(text) => events.push(TerminalEvent::Copied { text }),
            }
        }
        match self.emulator.held() {
            None => self.held = None,
            Some(held) if self.held.is_some_and(|(number, _)| number == held.number) => {}
            Some(held) => {
                let until = now + held.at_most;
                self.held = Some((held.number, until));
                events.push(TerminalEvent::WakeAt(until));
            }
        }
        events
    }
}

/// Who has the mouse while a button is down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pressed {
    /// The program hears of it until this button is let go.
    Program(MouseButton),
    /// I am selecting.
    Selecting,
}

/// What one window holds of the terminals of its sessions.
#[derive(Debug)]
pub struct TerminalState {
    config: TerminalConfig,
    shown: Option<SessionId>,
    /// The terminals I looked at. One that is not in front keeps its screen, so it is there at once when I come back.
    terminals: BTreeMap<SessionId, Terminal>,
    /// How many attaches there were: the name of the last one.
    attaches: u64,
    /// How many cells there is room for, once the window said so.
    room: Option<Size>,
    attention: Attention,
    keys: KeysAt,
    pressed: Option<Pressed>,
    /// Where the program was last told that the mouse is.
    told_mouse: Option<Place>,
    view: TerminalView,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalState {
    /// A window with no session in front.
    pub fn new() -> Self {
        Self::with_config(TerminalConfig::default())
    }

    pub fn with_config(config: TerminalConfig) -> Self {
        Self {
            config,
            shown: None,
            terminals: BTreeMap::new(),
            attaches: 0,
            room: None,
            attention: Attention::default(),
            keys: KeysAt::default(),
            pressed: None,
            told_mouse: None,
            view: TerminalView::default(),
        }
    }

    /// What the window shows, as of the last input.
    pub fn view(&self) -> &TerminalView {
        &self.view
    }

    pub fn handle(&mut self, input: TerminalInput, now: Timestamp) -> Vec<TerminalEvent> {
        let mut events = match input {
            TerminalInput::Show { session } => self.show(session),
            TerminalInput::Forget { session } => self.forget(&session),
            TerminalInput::Stream { attach, said } => self.hear(attach, said, now),
            TerminalInput::Resized(size) => self.resize(size),
            TerminalInput::Window(attention) => self.look(attention),
            TerminalInput::Keys(at) => {
                self.keys = at;
                Vec::new()
            }
            TerminalInput::Key(press) => self.press(&press),
            TerminalInput::Typed { text } => self.type_bytes(text.into_bytes()),
            TerminalInput::Paste { text } => self.paste(&text),
            TerminalInput::Mouse(mouse) => self.mouse(mouse),
            TerminalInput::Command(command) => self.run(command),
            TerminalInput::Woke => match self.in_front_mut() {
                Some(terminal) => terminal.wake(now),
                None => Vec::new(),
            },
        };
        events.extend(self.tell_keys());
        self.view = self.look_again();
        events
    }

    fn in_front(&self) -> Option<&Terminal> {
        self.terminals.get(self.shown.as_ref()?)
    }

    fn in_front_mut(&mut self) -> Option<&mut Terminal> {
        self.terminals.get_mut(self.shown.as_ref()?)
    }

    /// Whether the terminal in front ended, and can be shown again.
    pub(crate) fn has_ended(&self) -> bool {
        self.in_front()
            .is_some_and(|terminal| matches!(terminal.stand, Stand::Ended(_)))
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.in_front()
            .is_some_and(|terminal| terminal.emulator.has_selection())
    }

    pub(crate) fn is_live(&self) -> bool {
        self.in_front()
            .is_some_and(|terminal| terminal.live().is_some())
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    fn weight(&self) -> SizeWeight {
        match self.attention {
            Attention::InFront => SizeWeight::Decides,
            Attention::Behind => SizeWeight::GivesWay,
        }
    }

    fn show(&mut self, session: Option<SessionId>) -> Vec<TerminalEvent> {
        if session == self.shown {
            return Vec::new();
        }
        let left = self.in_front_mut().and_then(Terminal::detach);
        self.pressed = None;
        self.told_mouse = None;
        self.shown = session;
        left.into_iter().chain(self.attach()).collect()
    }

    /// Attaches to the session in front, once there is room for it.
    fn attach(&mut self) -> Option<TerminalEvent> {
        let session = self.shown.clone()?;
        let weight = self.weight();
        let palette = &self.config.palette;
        let terminal = self
            .terminals
            .entry(session.clone())
            .or_insert_with(|| Terminal {
                emulator: Emulator::new(self.room.unwrap_or(Size::UNTIL_TOLD), palette.clone()),
                stand: Stand::Connecting,
                attach: None,
                starts_anew: false,
                held: None,
                told_keys: None,
            });
        // One that ended while it was in front is attached to anew when I come back to it.
        terminal.stand = Stand::Connecting;
        let size = self.room?;
        self.attaches += 1;
        Some(terminal.attach(AttachId(self.attaches), session, size, weight))
    }

    fn forget(&mut self, session: &SessionId) -> Vec<TerminalEvent> {
        if self.shown.as_ref() == Some(session) {
            let events = self.show(None);
            self.terminals.remove(session);
            return events;
        }
        self.terminals.remove(session);
        Vec::new()
    }

    fn hear(&mut self, attach: AttachId, said: StreamSaid, now: Timestamp) -> Vec<TerminalEvent> {
        let palette = self.config.palette.clone();
        match self.in_front_mut() {
            Some(terminal) if terminal.attach == Some(attach) => terminal.hear(said, &palette, now),
            // A session that I left, or an attach before this one.
            _ => Vec::new(),
        }
    }

    fn resize(&mut self, size: Size) -> Vec<TerminalEvent> {
        if self.room.replace(size) == Some(size) {
            return Vec::new();
        }
        let weight = self.weight();
        let Some(terminal) = self.in_front_mut() else {
            return Vec::new();
        };
        terminal.emulator.resize(size);
        match (terminal.attach, &terminal.stand) {
            (Some(attach), _) => vec![TerminalEvent::Resize {
                attach,
                size,
                weight,
            }],
            // It waited for the room.
            (None, Stand::Connecting) => self.attach().into_iter().collect(),
            (None, _) => Vec::new(),
        }
    }

    fn look(&mut self, attention: Attention) -> Vec<TerminalEvent> {
        if std::mem::replace(&mut self.attention, attention) == attention {
            return Vec::new();
        }
        let weight = self.weight();
        let attach = self.in_front().and_then(|terminal| terminal.attach);
        match (attach, self.room) {
            (Some(attach), Some(size)) => vec![TerminalEvent::Resize {
                attach,
                size,
                weight,
            }],
            _ => Vec::new(),
        }
    }

    /// Tells the program where the keys are, when it wants to know and was not told.
    fn tell_keys(&mut self) -> Vec<TerminalEvent> {
        let at = match self.attention {
            Attention::InFront => self.keys,
            Attention::Behind => KeysAt::Elsewhere,
        };
        let Some(terminal) = self.in_front_mut() else {
            return Vec::new();
        };
        if terminal.live().is_none()
            || !terminal.emulator.modes().focus_reports
            || terminal.told_keys == Some(at)
        {
            return Vec::new();
        }
        terminal.told_keys = Some(at);
        terminal.write(match at {
            KeysAt::Terminal => b"\x1b[I".to_vec(),
            KeysAt::Elsewhere => b"\x1b[O".to_vec(),
        })
    }

    fn press(&mut self, press: &KeyPress) -> Vec<TerminalEvent> {
        let Some(terminal) = self.in_front() else {
            return Vec::new();
        };
        let bytes = keys::bytes(press, terminal.emulator.modes(), OPTION_KEY);
        self.type_bytes(bytes)
    }

    fn paste(&mut self, text: &str) -> Vec<TerminalEvent> {
        match self.in_front() {
            Some(terminal) if !text.is_empty() => {
                let bytes = keys::pasted(text, terminal.emulator.modes());
                self.type_bytes(bytes)
            }
            _ => Vec::new(),
        }
    }

    /// Writes what I typed. That ends a selection, as it does in any text.
    fn type_bytes(&mut self, bytes: Vec<u8>) -> Vec<TerminalEvent> {
        match self.in_front_mut() {
            Some(terminal) if !bytes.is_empty() => {
                let events = terminal.write(bytes);
                if !events.is_empty() {
                    terminal.emulator.select_nothing();
                }
                events
            }
            _ => Vec::new(),
        }
    }

    /// The mouse is the program's when it asked for it, and mine when it did not or while I hold shift.
    /// Whoever has it when a button goes down has it until that button is let go.
    fn mouse(&mut self, mouse: MouseInput) -> Vec<TerminalEvent> {
        let MouseInput { did, at, modifiers } = mouse;
        let pressed = self.pressed;
        let Some(terminal) = self.in_front_mut() else {
            return Vec::new();
        };
        let reports = terminal
            .emulator
            .modes()
            .mouse
            .filter(|_| terminal.live().is_some());
        let is_the_programs = reports.is_some() && !modifiers.shift;
        match did {
            MouseDid::Pressed { button, .. } if is_the_programs => {
                terminal.emulator.select_nothing();
                self.pressed = Some(Pressed::Program(button));
                self.report(Reported::Pressed(button), at, modifiers)
            }
            MouseDid::Pressed {
                button: MouseButton::Left,
                clicks,
            } => {
                let runs_on = modifiers.shift && reports.is_none();
                if runs_on && terminal.emulator.has_selection() {
                    terminal.emulator.select_to(at);
                } else {
                    terminal.emulator.select(by_clicks(clicks), at);
                }
                self.pressed = Some(Pressed::Selecting);
                Vec::new()
            }
            MouseDid::Pressed { .. } => Vec::new(),
            MouseDid::Released { button } => match pressed {
                Some(Pressed::Program(held)) if held == button => {
                    self.pressed = None;
                    self.report(Reported::Released(button), at, modifiers)
                }
                Some(Pressed::Selecting) if button == MouseButton::Left => {
                    self.pressed = None;
                    Vec::new()
                }
                _ => Vec::new(),
            },
            MouseDid::Moved => match pressed {
                Some(Pressed::Selecting) => {
                    terminal.emulator.select_to(at);
                    Vec::new()
                }
                Some(Pressed::Program(button)) if reports >= Some(MouseReports::Drags) => {
                    self.report_move(Some(button), at, modifiers)
                }
                None if is_the_programs && reports == Some(MouseReports::Moves) => {
                    self.report_move(None, at, modifiers)
                }
                _ => Vec::new(),
            },
            MouseDid::Scrolled { rows } => self.scroll(rows, at, modifiers),
        }
    }

    /// Reports a move, when it came to another cell.
    fn report_move(
        &mut self,
        button: Option<MouseButton>,
        at: Pointed,
        held: Modifiers,
    ) -> Vec<TerminalEvent> {
        let place = self
            .in_front()
            .map(|terminal| terminal.emulator.nearest(at.place));
        match place == self.told_mouse {
            true => Vec::new(),
            false => self.report(Reported::Moved(button), at, held),
        }
    }

    fn report(&mut self, what: Reported, at: Pointed, held: Modifiers) -> Vec<TerminalEvent> {
        let Some(terminal) = self.in_front() else {
            return Vec::new();
        };
        let place = terminal.emulator.nearest(at.place);
        let modes = terminal.emulator.modes();
        // The program may have stopped asking for the mouse while a button was down.
        let bytes = match modes.mouse {
            Some(_) => mouse::report(what, place, held, modes),
            None => Vec::new(),
        };
        let events = terminal.write(bytes);
        self.told_mouse = Some(place);
        events
    }

    /// A wheel is the program's, also while I hold shift: nothing is kept here to scroll through.
    fn scroll(&mut self, rows: i32, at: Pointed, held: Modifiers) -> Vec<TerminalEvent> {
        let Some(terminal) = self.in_front() else {
            return Vec::new();
        };
        let modes = terminal.emulator.modes();
        let screen = u32::from(terminal.emulator.size().rows());
        let times = rows.unsigned_abs().min(screen) as usize;
        let up = rows > 0;
        let once = if modes.mouse.is_some() {
            let what = match up {
                true => Reported::WheelUp,
                false => Reported::WheelDown,
            };
            mouse::report(what, terminal.emulator.nearest(at.place), held, modes)
        } else if modes.wheel_is_arrows {
            let arrow = KeyPress {
                key: match up {
                    true => keys::Key::Up,
                    false => keys::Key::Down,
                },
                modifiers: Modifiers::default(),
                text: None,
            };
            keys::bytes(&arrow, modes, OPTION_KEY)
        } else {
            Vec::new()
        };
        terminal.write(once.repeat(times))
    }

    fn run(&mut self, command: TerminalCommand) -> Vec<TerminalEvent> {
        match command {
            TerminalCommand::Copy => self
                .in_front()
                .and_then(|terminal| terminal.emulator.selected_text())
                .map(|text| TerminalEvent::Copied { text })
                .into_iter()
                .collect(),
            TerminalCommand::Paste if self.is_live() => vec![TerminalEvent::PasteAsked],
            TerminalCommand::Paste => Vec::new(),
            TerminalCommand::SelectAll => {
                if let Some(terminal) = self.in_front_mut() {
                    terminal.emulator.select_all();
                }
                Vec::new()
            }
            TerminalCommand::ShowAgain if self.has_ended() => self.attach().into_iter().collect(),
            TerminalCommand::ShowAgain => Vec::new(),
        }
    }

    fn look_again(&self) -> TerminalView {
        let (Some(session), Some(terminal)) = (&self.shown, self.in_front()) else {
            return TerminalView::Nothing;
        };
        let keys_are_here = self.keys == KeysAt::Terminal
            && self.attention == Attention::InFront
            && terminal.live().is_some();
        TerminalView::Terminal(ShownTerminal {
            session: session.clone(),
            stand: terminal.stand.clone(),
            title: terminal.emulator.title().map(str::to_owned),
            screen: terminal.emulator.screen(keys_are_here),
        })
    }
}

/// A second click in a row takes words, and a third one rows.
fn by_clicks(clicks: usize) -> SelectBy {
    match clicks {
        0 | 1 => SelectBy::Character,
        2 => SelectBy::Word,
        _ => SelectBy::Row,
    }
}
