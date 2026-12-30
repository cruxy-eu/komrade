//! The state of the terminals of one window: which sessions are in sight, what is on their screens,
//! and what I do there.

use std::collections::BTreeMap;
use std::time::Duration;

use komrade_hq_shell::{Attention, RESTS_AFTER, Timestamp, Zoom};
use komrade_kernel::SessionId;

use crate::colour::Palette;
use crate::emulator::{Emulator, SelectBy, Wanted};
use crate::keys::{self, KeyPress, Modifiers, OptionKey};
use crate::modes::{Modes, MouseReports};
use crate::mouse::{self, Half, MouseButton, MouseDid, MouseInput, Pointed, Reported};
use crate::size::{Size, SizeWeight};
use crate::view::{End, Place, ShownTerminal, Stand, TerminalsView};

/// What names one attach to a session, so that what a stream says after I left it is not taken for the next one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AttachId(u64);

/// Where the keys go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeysAt {
    /// Into the terminal that I am at.
    Terminal,
    #[default]
    Elsewhere,
}

/// What reaches the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalInput {
    /// These sessions are in sight, each in a pane of its own, and I am `at` one of them or at none. The ones that were
    /// in sight before stay attached.
    Show {
        in_sight: Vec<SessionId>,
        at: Option<SessionId>,
    },
    /// `session` is gone, or its tab was closed: the window lets go of it, and keeps nothing of its screen.
    Forget { session: SessionId },
    /// The stream of `attach` said something.
    Stream { attach: AttachId, said: StreamSaid },
    /// The pane that `session` is in has room for this many cells.
    Resized { session: SessionId, size: Size },
    /// The window came to the front, or left it.
    Window(Attention),
    /// The keys went into the terminal, or left it.
    Keys(KeysAt),
    /// I pressed a key while the keys are in the terminal.
    Key(KeyPress),
    /// An input method made this text of several keys, such as an accent and its letter.
    Typed { text: String },
    /// The text on the clipboard, which [`TerminalEvent::PasteAsked`] asked for, or that I dropped on the terminal.
    Paste { text: String },
    /// What the mouse did over the terminal of `session`, also when I am at another one.
    Mouse { session: SessionId, did: MouseInput },
    /// Something I did, by a key or from the palette.
    Command(TerminalCommand),
    /// The moment of [`TerminalEvent::WakeAt`] was reached.
    Woke,
}

impl TerminalInput {
    /// Whether I type with it, in the session.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Key(_) | Self::Typed { .. } | Self::Paste { .. } => true,
            Self::Show { .. }
            | Self::Forget { .. }
            | Self::Stream { .. }
            | Self::Resized { .. }
            | Self::Window(_)
            | Self::Keys(_)
            | Self::Mouse { .. }
            | Self::Command(_)
            | Self::Woke => false,
        }
    }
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
    ZoomIn,
    ZoomOut,
    /// Go back to the size of the mockup.
    ZoomReset,
    /// Show the session again, after its terminal ended.
    ShowAgain,
}

/// What an attach does about a session whose terminal does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenDown {
    /// It says that the session ended: looking at one starts nothing.
    SaysSo,
    /// It starts the terminal again first, because I asked to see it again.
    StartsIt,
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
        when_down: WhenDown,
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
    /// I chose another size of the text, for every terminal of the window: the app keeps it.
    Zoomed(Zoom),
    /// Come back with [`TerminalInput::Woke`] at this moment.
    WakeAt(Timestamp),
}

/// How the terminals of a window are set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalConfig {
    pub palette: Palette,
    /// How long a session is in sight before the window attaches to it, a quarter of a second by default, so that
    /// passing through the list attaches to nothing on the way: tmux runs the hooks of its configuration for each
    /// attach.
    pub attach_after: Duration,
    /// *Assumed*: it types the character of the keyboard by default.
    pub option_key: OptionKey,
    /// How large the text is at the start, as it was last kept.
    pub zoom: Zoom,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            palette: Palette::default(),
            attach_after: RESTS_AFTER,
            option_key: OptionKey::default(),
            zoom: Zoom::default(),
        }
    }
}

/// The terminal of one session, for as long as the window knows it.
#[derive(Debug)]
struct Terminal {
    emulator: Emulator,
    stand: Stand,
    /// The attach whose stream feeds it, also while the session is not in sight. There is none until it was in sight
    /// for a moment, and once it ended.
    attach: Option<AttachId>,
    /// It is attached to at this moment, when it is still in sight then, with this done when it does not run.
    attach_at: Option<(Timestamp, WhenDown)>,
    /// The size and the weight that the attach was last told.
    told: (Size, SizeWeight),
    /// The stream opened again: what is on the screen goes once it writes something.
    starts_anew: bool,
    /// The update that is held back, by its number, and until when.
    held: Option<(u64, Timestamp)>,
    /// The buttons that went down over it and are still down, each with who has it.
    pressed: BTreeMap<MouseButton, Presser>,
    /// Where the program was last told that the mouse is.
    told_mouse: Option<Place>,
}

impl Terminal {
    /// The terminal of a session that is attached to at the moment `attach_at`.
    fn new(size: Size, palette: Palette, attach_at: Timestamp) -> Self {
        Self {
            emulator: Emulator::new(size, palette),
            stand: Stand::Connecting,
            attach: None,
            attach_at: Some((attach_at, WhenDown::SaysSo)),
            told: (size, SizeWeight::GivesWay),
            starts_anew: false,
            held: None,
            pressed: BTreeMap::new(),
            told_mouse: None,
        }
    }

    /// The attach that takes what I type.
    fn live(&self) -> Option<AttachId> {
        self.attach.filter(|_| self.stand == Stand::Live)
    }

    /// What its program asked for. That of a stream that opened again asked for nothing yet, whatever is still on the
    /// screen.
    fn modes(&self) -> Modes {
        match self.starts_anew {
            true => Modes::default(),
            false => self.emulator.modes(),
        }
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
                self.stop_holding(now)
            }
            StreamSaid::Lost { reason } => {
                self.stand = Stand::Lost { reason };
                self.stop_holding(now)
            }
        }
    }

    /// Shows an update that was held back for as long as it may be.
    fn wake(&mut self, now: Timestamp) -> Vec<TerminalEvent> {
        let (Some((number, until)), Some(update)) = (self.held, self.emulator.held()) else {
            return Vec::new();
        };
        if now < until {
            // The clock may have been set back, and an update waits no longer for that.
            self.held = Some((number, until.min(now + update.at_most)));
            return Vec::new();
        }
        self.stop_holding(now)
    }

    /// Shows what is held back of an update, whose end may never come.
    fn stop_holding(&mut self, now: Timestamp) -> Vec<TerminalEvent> {
        if self.emulator.held().is_none() {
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

    /// Ends what the mouse does in it. Its program stays attached, and would wait for the end.
    fn let_go_of_the_mouse(&mut self) -> Vec<TerminalEvent> {
        let pressed = std::mem::take(&mut self.pressed);
        let Some(place) = self.told_mouse else {
            return Vec::new();
        };
        let at = Pointed {
            place,
            half: Half::Left,
        };
        let events = pressed
            .into_iter()
            .filter(|(_, by)| *by == Presser::Program)
            .flat_map(|(button, _)| {
                self.report(Reported::Released(button), at, Modifiers::default())
            })
            .collect();
        self.told_mouse = None;
        events
    }

    /// The mouse is the program's when it asked for it, and mine when it did not or while I hold shift.
    /// Whoever has it when a button goes down has it until that button is let go.
    fn mouse(&mut self, mouse: MouseInput, option_key: OptionKey) -> Vec<TerminalEvent> {
        let MouseInput { did, at, modifiers } = mouse;
        let i_select = self.pressed.values().any(|by| *by == Presser::Me);
        // The one that a move is reported with, when several are down.
        let first = self.pressed.keys().next().copied();
        let reports = self.modes().mouse.filter(|_| self.live().is_some());
        let is_the_programs = reports.is_some() && !modifiers.shift;
        match did {
            MouseDid::Pressed { button, .. } if is_the_programs => {
                self.emulator.select_nothing();
                self.pressed.insert(button, Presser::Program);
                self.report(Reported::Pressed(button), at, modifiers)
            }
            MouseDid::Pressed {
                button: MouseButton::Left,
                clicks,
            } => {
                let runs_on = modifiers.shift && reports.is_none();
                if runs_on && self.emulator.has_selection() {
                    self.emulator.select_to(at);
                } else {
                    self.emulator.select(by_clicks(clicks), at);
                }
                self.pressed.insert(MouseButton::Left, Presser::Me);
                Vec::new()
            }
            MouseDid::Pressed { .. } => Vec::new(),
            MouseDid::Released { button } => match self.pressed.remove(&button) {
                Some(Presser::Program) => self.report(Reported::Released(button), at, modifiers),
                Some(Presser::Me) | None => Vec::new(),
            },
            MouseDid::Moved if i_select => {
                self.emulator.select_to(at);
                Vec::new()
            }
            MouseDid::Moved => match first {
                Some(button) if reports >= Some(MouseReports::Drags) => {
                    self.report_move(Some(button), at, modifiers)
                }
                None if is_the_programs && reports == Some(MouseReports::Moves) => {
                    self.report_move(None, at, modifiers)
                }
                _ => Vec::new(),
            },
            MouseDid::Scrolled { rows } => self.scroll(rows, at, modifiers, option_key),
        }
    }

    /// Reports a move, when it came to another cell.
    fn report_move(
        &mut self,
        button: Option<MouseButton>,
        at: Pointed,
        held: Modifiers,
    ) -> Vec<TerminalEvent> {
        let place = Some(self.emulator.nearest(at.place));
        match place == self.told_mouse {
            true => Vec::new(),
            false => self.report(Reported::Moved(button), at, held),
        }
    }

    fn report(&mut self, what: Reported, at: Pointed, held: Modifiers) -> Vec<TerminalEvent> {
        let place = self.emulator.nearest(at.place);
        let modes = self.modes();
        // The program may have stopped asking for the mouse while a button was down.
        let bytes = match modes.mouse {
            Some(_) => mouse::report(what, place, held, modes),
            None => Vec::new(),
        };
        let events = self.write(bytes);
        self.told_mouse = Some(place);
        events
    }

    /// A wheel is the program's, also while I hold shift: nothing is kept here to scroll through. It does not hear of
    /// the shift, because tmux scrolls for a wheel alone: with shift it is another key, which has no binding.
    fn scroll(
        &self,
        rows: i32,
        at: Pointed,
        held: Modifiers,
        option_key: OptionKey,
    ) -> Vec<TerminalEvent> {
        let held = Modifiers {
            shift: false,
            ..held
        };
        let modes = self.modes();
        let screen = u32::from(self.emulator.size().rows());
        let times = rows.unsigned_abs().min(screen) as usize;
        let up = rows > 0;
        let once = if modes.mouse.is_some() {
            let what = match up {
                true => Reported::WheelUp,
                false => Reported::WheelDown,
            };
            mouse::report(what, self.emulator.nearest(at.place), held, modes)
        } else if modes.wheel_is_arrows {
            let arrow = KeyPress {
                key: match up {
                    true => keys::Key::Up,
                    false => keys::Key::Down,
                },
                modifiers: Modifiers::default(),
                text: None,
            };
            keys::bytes(&arrow, modes, option_key)
        } else {
            Vec::new()
        };
        self.write(once.repeat(times))
    }
}

/// Who has a button from when it goes down until it is let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presser {
    /// The program, which hears of it.
    Program,
    /// I do, and I am selecting.
    Me,
}

/// What one window holds of the terminals of its sessions.
#[derive(Debug)]
pub struct TerminalState {
    config: TerminalConfig,
    /// The sessions in sight, from the top left on.
    in_sight: Vec<SessionId>,
    /// The one of them that I am at.
    at: Option<SessionId>,
    /// The terminals I looked at. One that is not in sight keeps its screen, so it is there at once when I come back.
    terminals: BTreeMap<SessionId, Terminal>,
    /// How many attaches there were: the name of the last one.
    attaches: u64,
    /// How many cells there is room for in the pane of each session, once the window drew it there. One that left the
    /// sight has none: it may come back in another pane, or in the same one in another size.
    rooms: BTreeMap<SessionId, Size>,
    attention: Attention,
    keys: KeysAt,
    zoom: Zoom,
    view: TerminalsView,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalState {
    /// A window with no session in sight.
    pub fn new() -> Self {
        Self::with_config(TerminalConfig::default())
    }

    pub fn with_config(config: TerminalConfig) -> Self {
        Self {
            zoom: config.zoom,
            config,
            in_sight: Vec::new(),
            at: None,
            terminals: BTreeMap::new(),
            attaches: 0,
            rooms: BTreeMap::new(),
            attention: Attention::default(),
            keys: KeysAt::default(),
            view: TerminalsView::default(),
        }
    }

    /// How large the text of every terminal is, for the settings.
    pub fn zoom(&self) -> Zoom {
        self.zoom
    }

    /// What the window shows, as of the last input.
    pub fn view(&self) -> &TerminalsView {
        &self.view
    }

    pub fn handle(&mut self, input: TerminalInput, now: Timestamp) -> Vec<TerminalEvent> {
        let woke = input == TerminalInput::Woke;
        // What one of them writes changes nothing of the others.
        let of_one = match &input {
            TerminalInput::Stream { attach, .. } => Some(*attach),
            _ => None,
        };
        let mut events = match input {
            TerminalInput::Show { in_sight, at } => self.show(in_sight, at, now),
            TerminalInput::Forget { session } => self.forget(&session),
            TerminalInput::Stream { attach, said } => self.hear(attach, said, now),
            TerminalInput::Resized { session, size } => {
                self.rooms.insert(session, size);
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
            TerminalInput::Mouse { session, did } => self.mouse(&session, did),
            TerminalInput::Command(command) => self.run(command, now),
            TerminalInput::Woke => self.wake(now),
        };
        events.extend(self.settle());
        events.extend(self.attach_when_due(now));
        if woke {
            events.extend(self.wake_again(now));
        }
        match of_one {
            Some(attach) => self.look_again_at(attach),
            None => self.view = self.look_again(),
        }
        events
    }

    fn wake(&mut self, now: Timestamp) -> Vec<TerminalEvent> {
        // The clock may have been set back, and a session waits no longer for that.
        let at_most = now + self.config.attach_after;
        let terminals = self.terminals.values_mut();
        terminals
            .flat_map(|terminal| {
                if let Some((at, _)) = &mut terminal.attach_at {
                    *at = at_most.min(*at);
                }
                terminal.wake(now)
            })
            .collect()
    }

    /// The next moment that something waits for. The timer that just went may have been the one for it, and early.
    fn wake_again(&self, now: Timestamp) -> Option<TerminalEvent> {
        let terminals = self.terminals.values();
        terminals
            .flat_map(|terminal| {
                let held = terminal.held.map(|(_, until)| until);
                held.into_iter().chain(terminal.attach_at.map(|(at, _)| at))
            })
            .filter(|at| *at > now)
            .min()
            .map(TerminalEvent::WakeAt)
    }

    /// The terminal that I am at.
    fn mine(&self) -> Option<&Terminal> {
        self.terminals.get(self.at.as_ref()?)
    }

    fn mine_mut(&mut self) -> Option<&mut Terminal> {
        self.terminals.get_mut(self.at.as_ref()?)
    }

    /// Whether the terminal that I am at ended, and can be shown again.
    pub(crate) fn has_ended(&self) -> bool {
        self.mine()
            .is_some_and(|terminal| matches!(terminal.stand, Stand::Ended(_)))
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.mine()
            .is_some_and(|terminal| terminal.emulator.has_selection())
    }

    pub(crate) fn is_live(&self) -> bool {
        self.mine()
            .is_some_and(|terminal| terminal.live().is_some())
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.at.is_some()
    }

    /// Whether `next` is another size than the one its text has.
    pub(crate) fn can_zoom(&self, next: fn(Zoom) -> Zoom) -> bool {
        self.is_shown() && next(self.zoom) != self.zoom
    }

    /// The weight of a terminal in sight. Any other one gives way.
    fn weight(&self) -> SizeWeight {
        match self.attention {
            Attention::InFront => SizeWeight::Decides,
            Attention::Behind => SizeWeight::GivesWay,
        }
    }

    fn show(
        &mut self,
        in_sight: Vec<SessionId>,
        at: Option<SessionId>,
        now: Timestamp,
    ) -> Vec<TerminalEvent> {
        self.at = at;
        let were_in_sight = std::mem::replace(&mut self.in_sight, in_sight);
        let mut events = Vec::new();
        for left in were_in_sight {
            let Some(terminal) = self.terminals.get_mut(&left) else {
                continue;
            };
            if self.in_sight.contains(&left) {
                continue;
            }
            self.rooms.remove(&left);
            events.extend(terminal.let_go_of_the_mouse());
            // One that I only passed was never attached to, and has nothing to keep.
            if terminal.attach.is_none() && terminal.stand == Stand::Connecting {
                self.terminals.remove(&left);
            }
        }
        let attach_at = now + self.config.attach_after;
        let before = self.terminals.len();
        for session in &self.in_sight {
            self.terminals.entry(session.clone()).or_insert_with(|| {
                let size = self.rooms.get(session).copied();
                let size = size.unwrap_or(Size::UNTIL_TOLD);
                Terminal::new(size, self.config.palette.clone(), attach_at)
            });
        }
        if self.terminals.len() > before {
            events.push(TerminalEvent::WakeAt(attach_at));
        }
        events
    }

    /// Attaches to each session in sight that was there for long enough, once there is room for it.
    fn attach_when_due(&mut self, now: Timestamp) -> Vec<TerminalEvent> {
        let weight = self.weight();
        let mut events = Vec::new();
        for session in &self.in_sight {
            let (Some(terminal), Some(size)) =
                (self.terminals.get_mut(session), self.rooms.get(session))
            else {
                continue;
            };
            let Some((_, when_down)) = terminal.attach_at.take_if(|(at, _)| *at <= now) else {
                continue;
            };
            self.attaches += 1;
            let attach = AttachId(self.attaches);
            terminal.attach = Some(attach);
            terminal.told = (*size, weight);
            events.push(TerminalEvent::Attach {
                attach,
                session: session.clone(),
                size: *size,
                weight,
                when_down,
            });
        }
        events
    }

    /// Gives each terminal in sight the room of its pane, and has every other one give way, also one whose pane did not
    /// say yet how large it is: a size that it does not keep would only have its program draw twice.
    fn settle(&mut self) -> Vec<TerminalEvent> {
        let weight = self.weight();
        let Self {
            terminals,
            in_sight,
            rooms,
            ..
        } = self;
        terminals
            .iter_mut()
            .filter_map(|(session, terminal)| {
                let (told, _) = terminal.told;
                let room = rooms.get(session).filter(|_| in_sight.contains(session));
                match room {
                    Some(room) => terminal.settle(*room, weight),
                    None => terminal.settle(told, SizeWeight::GivesWay),
                }
            })
            .collect()
    }

    fn forget(&mut self, session: &SessionId) -> Vec<TerminalEvent> {
        self.in_sight.retain(|it| it != session);
        self.at.take_if(|it| it == session);
        self.rooms.remove(session);
        let attach = self
            .terminals
            .remove(session)
            .and_then(|terminal| terminal.attach);
        attach
            .map(|attach| TerminalEvent::Detach { attach })
            .into_iter()
            .collect()
    }

    /// Whether `attach` is the one of a terminal in sight.
    pub fn shows(&self, attach: AttachId) -> bool {
        self.session_of(attach).is_some()
    }

    /// The session in sight that `attach` is the one of.
    fn session_of(&self, attach: AttachId) -> Option<&SessionId> {
        let mut in_sight = self.in_sight.iter();
        in_sight.find(|session| {
            let terminal = self.terminals.get(session);
            terminal.is_some_and(|it| it.attach == Some(attach))
        })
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
        let Some(terminal) = self.mine() else {
            return Vec::new();
        };
        let bytes = keys::bytes(press, terminal.modes(), self.config.option_key);
        self.type_bytes(bytes)
    }

    fn paste(&mut self, text: &str) -> Vec<TerminalEvent> {
        match self.mine() {
            Some(terminal) if !text.is_empty() => {
                let bytes = keys::pasted(text, terminal.modes());
                self.type_bytes(bytes)
            }
            _ => Vec::new(),
        }
    }

    /// Writes what I typed. That ends a selection, as it does in any text.
    fn type_bytes(&mut self, bytes: Vec<u8>) -> Vec<TerminalEvent> {
        match self.mine_mut() {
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

    fn mouse(&mut self, session: &SessionId, did: MouseInput) -> Vec<TerminalEvent> {
        // One that left may still be on the screen for a frame.
        let terminal = match self.in_sight.contains(session) {
            true => self.terminals.get_mut(session),
            false => None,
        };
        terminal.map_or_else(Vec::new, |it| it.mouse(did, self.config.option_key))
    }

    fn run(&mut self, command: TerminalCommand, now: Timestamp) -> Vec<TerminalEvent> {
        match command {
            TerminalCommand::Copy => self
                .mine()
                .and_then(|terminal| terminal.emulator.selected_text())
                .map(|text| TerminalEvent::Copied { text })
                .into_iter()
                .collect(),
            TerminalCommand::Paste if self.is_live() => vec![TerminalEvent::PasteAsked],
            TerminalCommand::Paste => Vec::new(),
            TerminalCommand::SelectAll => {
                if let Some(terminal) = self.mine_mut() {
                    terminal.emulator.select_all();
                }
                Vec::new()
            }
            // The window says how many cells there is room for then.
            TerminalCommand::ZoomIn => self.zoom_to(self.zoom.larger()),
            TerminalCommand::ZoomOut => self.zoom_to(self.zoom.smaller()),
            TerminalCommand::ZoomReset => self.zoom_to(Zoom::ACTUAL),
            TerminalCommand::ShowAgain => {
                if self.has_ended()
                    && let Some(terminal) = self.mine_mut()
                {
                    terminal.stand = Stand::Connecting;
                    terminal.attach_at = Some((now, WhenDown::StartsIt));
                }
                Vec::new()
            }
        }
    }

    fn zoom_to(&mut self, zoom: Zoom) -> Vec<TerminalEvent> {
        match std::mem::replace(&mut self.zoom, zoom) == zoom {
            true => Vec::new(),
            false => vec![TerminalEvent::Zoomed(zoom)],
        }
    }

    fn look_again(&self) -> TerminalsView {
        let shown = self.in_sight.iter().filter_map(|it| self.shown(it));
        TerminalsView {
            in_sight: shown.collect(),
        }
    }

    /// Looks again at the terminal of `attach` alone.
    fn look_again_at(&mut self, attach: AttachId) {
        // One that ended has no attach any more.
        let Some(session) = self.session_of(attach) else {
            self.view = self.look_again();
            return;
        };
        let shown = self.shown(session);
        let mut in_sight = self.view.in_sight.iter_mut();
        if let Some(shown) = shown
            && let Some(before) = in_sight.find(|it| it.session == shown.session)
        {
            *before = shown;
        }
    }

    fn shown(&self, session: &SessionId) -> Option<ShownTerminal> {
        let terminal = self.terminals.get(session)?;
        let is_mine = self.at.as_ref() == Some(session);
        // A key goes nowhere while the window is behind, or the terminal is not live.
        let keys = match self.attention {
            Attention::InFront if is_mine && terminal.live().is_some() => self.keys,
            Attention::InFront | Attention::Behind => KeysAt::Elsewhere,
        };
        Some(ShownTerminal {
            session: session.clone(),
            is_mine,
            stand: terminal.stand.clone(),
            room: self.rooms.get(session).copied(),
            zoom: self.zoom,
            option_key: self.config.option_key,
            title: terminal.emulator.title().map(str::to_owned),
            screen: terminal.emulator.screen(keys),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_drawn_once_however_long_it_is() {
        let now = "2026-01-01T09:00:00Z".parse().unwrap();
        let mut state = crate::fixtures::Fixture::Shell.state(Size::new(80, 24).unwrap(), now);
        let draws = |state: &TerminalState| state.mine().unwrap().emulator.draws;
        let attach = state.mine().unwrap().attach.unwrap();
        let before = draws(&state);

        let lines: String = (0..10_000).map(|line| format!("{line}\r\n")).collect();
        let said = StreamSaid::Bytes(lines.into_bytes());
        state.handle(TerminalInput::Stream { attach, said }, now);
        assert_eq!(draws(&state), before + 1);

        // What writes nothing draws nothing.
        state.handle(TerminalInput::Keys(KeysAt::Elsewhere), now);
        state.handle(TerminalInput::Woke, now);
        assert_eq!(draws(&state), before + 1);
    }
}
