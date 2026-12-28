//! The state of the terminals of one window: which session is in front, what is on its screen, and what I do there.

use std::collections::BTreeMap;
use std::time::Duration;

use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;

use crate::colour::Palette;
use crate::emulator::{Emulator, SelectBy, Wanted};
use crate::keys::{self, KeyPress, Modifiers, OPTION_KEY};
use crate::modes::MouseReports;
use crate::mouse::{self, Half, MouseButton, MouseDid, MouseInput, Pointed, Reported};
use crate::size::{Size, SizeWeight};
use crate::view::{End, Place, ShownTerminal, Stand, TerminalView};

/// How long a session is in front before the window attaches to it, so that passing through the list attaches to
/// nothing on the way: tmux runs the hooks of its configuration for each attach.
pub const ATTACH_AFTER: Duration = Duration::from_millis(250);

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
    /// The tab of `session` is in front, or none of a session is. The one that was in front before stays attached.
    Show {
        session: Option<SessionId>,
    },
    /// `session` is gone, or its tab was closed: the window lets go of it, and keeps nothing of its screen.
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
    /// It broke off, and the app is opening it again under the same name, with the size and the weight it was last told.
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
    /// The attach whose stream feeds it, also while another session is in front. There is none until the session was in
    /// front for a moment, and once it ended.
    attach: Option<AttachId>,
    /// The size and the weight that the attach was last told.
    told: (Size, SizeWeight),
    /// The stream opened again: what is on the screen goes once it writes something.
    starts_anew: bool,
    /// The update that is held back, by its number, and until when.
    held: Option<(u64, Timestamp)>,
}

impl Terminal {
    /// The terminal of a session that is not attached to yet.
    fn new(size: Size, palette: Palette) -> Self {
        Self {
            emulator: Emulator::new(size, palette),
            stand: Stand::Connecting,
            attach: None,
            told: (size, SizeWeight::GivesWay),
            starts_anew: false,
            held: None,
        }
    }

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

    /// Gives it this size and this weight, and tells its attach when that is news.
    fn settle(&mut self, size: Size, weight: SizeWeight) -> Option<TerminalEvent> {
        self.emulator.resize(size);
        let attach = self.attach?;
        (std::mem::replace(&mut self.told, (size, weight)) != (size, weight)).then_some(
            TerminalEvent::Resize {
                attach,
                size,
                weight,
            },
        )
    }

    fn hear(&mut self, said: StreamSaid, palette: &Palette, now: Timestamp) -> Vec<TerminalEvent> {
        match said {
            StreamSaid::Opened => {
                self.stand = Stand::Live;
                self.starts_anew = true;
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
    /// The session in front is attached to at this moment, when it is still there then.
    attach_at: Option<Timestamp>,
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
            attach_at: None,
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
            TerminalInput::Show { session } => self.show(session, now),
            TerminalInput::Forget { session } => self.forget(&session),
            TerminalInput::Stream { attach, said } => self.hear(attach, said, now),
            TerminalInput::Resized(size) => {
                self.room = Some(size);
                Vec::new()
            }
            TerminalInput::Window(attention) => {
                self.attention = attention;
                Vec::new()
            }
            TerminalInput::Keys(at) => {
                self.keys = at;
                Vec::new()
            }
            TerminalInput::Key(press) => self.press(&press),
            TerminalInput::Typed { text } => self.type_bytes(text.into_bytes()),
            TerminalInput::Paste { text } => self.paste(&text),
            TerminalInput::Mouse(mouse) => self.mouse(mouse),
            TerminalInput::Command(command) => self.run(command, now),
            TerminalInput::Woke => self
                .terminals
                .values_mut()
                .flat_map(|terminal| terminal.wake(now))
                .collect(),
        };
        events.extend(self.settle());
        events.extend(self.attach_when_due(now));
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

    /// The weight of the terminal in front. Any other one gives way.
    fn weight(&self) -> SizeWeight {
        match self.attention {
            Attention::InFront => SizeWeight::Decides,
            Attention::Behind => SizeWeight::GivesWay,
        }
    }

    fn show(&mut self, session: Option<SessionId>, now: Timestamp) -> Vec<TerminalEvent> {
        if session == self.shown {
            return Vec::new();
        }
        let mut events = self.let_go_of_the_mouse();
        // One that I only passed was never attached to, and has nothing to keep.
        if let Some(passed) = &self.shown
            && self
                .in_front()
                .is_some_and(|it| it.attach.is_none() && it.stand == Stand::Connecting)
        {
            self.terminals.remove(passed);
        }
        self.shown = session;
        self.attach_at = None;
        let Some(session) = self.shown.clone() else {
            return events;
        };
        if !self.terminals.contains_key(&session) {
            let size = self.room.unwrap_or(Size::UNTIL_TOLD);
            let terminal = Terminal::new(size, self.config.palette.clone());
            self.terminals.insert(session, terminal);
            let at = now + ATTACH_AFTER;
            self.attach_at = Some(at);
            events.push(TerminalEvent::WakeAt(at));
        }
        events
    }

    /// Ends what the mouse does in the terminal in front. Its program stays attached, and would wait for the end.
    fn let_go_of_the_mouse(&mut self) -> Vec<TerminalEvent> {
        let events = match (self.pressed.take(), self.told_mouse) {
            (Some(Pressed::Program(button)), Some(place)) => {
                let at = Pointed {
                    place,
                    half: Half::Left,
                };
                self.report(Reported::Released(button), at, Modifiers::default())
            }
            _ => Vec::new(),
        };
        self.told_mouse = None;
        events
    }

    /// Attaches to the session in front, once it was there for long enough and there is room for it.
    fn attach_when_due(&mut self, now: Timestamp) -> Option<TerminalEvent> {
        self.attach_at.filter(|at| *at <= now)?;
        let size = self.room?;
        let weight = self.weight();
        let session = self.shown.clone()?;
        self.attach_at = None;
        self.attaches += 1;
        let attach = AttachId(self.attaches);
        let terminal = self.in_front_mut()?;
        terminal.attach = Some(attach);
        terminal.told = (size, weight);
        Some(TerminalEvent::Attach {
            attach,
            session,
            size,
            weight,
        })
    }

    /// Gives the terminal in front the room there is, and has every other one give way.
    fn settle(&mut self) -> Vec<TerminalEvent> {
        let weight = self.weight();
        let Self {
            terminals,
            shown,
            room,
            ..
        } = self;
        terminals
            .iter_mut()
            .filter_map(|(session, terminal)| {
                let (told, _) = terminal.told;
                match shown.as_ref() == Some(session) {
                    true => terminal.settle(room.unwrap_or(told), weight),
                    false => terminal.settle(told, SizeWeight::GivesWay),
                }
            })
            .collect()
    }

    fn forget(&mut self, session: &SessionId) -> Vec<TerminalEvent> {
        if self.shown.as_ref() == Some(session) {
            self.shown = None;
            self.attach_at = None;
            self.pressed = None;
            self.told_mouse = None;
        }
        let attach = self
            .terminals
            .remove(session)
            .and_then(|terminal| terminal.attach);
        attach
            .map(|attach| TerminalEvent::Detach { attach })
            .into_iter()
            .collect()
    }

    fn hear(&mut self, attach: AttachId, said: StreamSaid, now: Timestamp) -> Vec<TerminalEvent> {
        let mut terminals = self.terminals.values_mut();
        match terminals.find(|terminal| terminal.attach == Some(attach)) {
            Some(terminal) => terminal.hear(said, &self.config.palette, now),
            // An attach that I let go of.
            None => Vec::new(),
        }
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

    fn run(&mut self, command: TerminalCommand, now: Timestamp) -> Vec<TerminalEvent> {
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
            TerminalCommand::ShowAgain => {
                if self.has_ended()
                    && let Some(terminal) = self.in_front_mut()
                {
                    terminal.stand = Stand::Connecting;
                    self.attach_at = Some(now);
                }
                Vec::new()
            }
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
