//! The state of one window that no feature owns.

use crate::keymap::{Binding, Focus, Hint, HintKind};
use crate::names::ChangeRef;
use crate::toasts::{ShownToast, Toast, ToastCommand, ToastId, ToastSubject, Toasts};

/// A moment. Review writes its moments as the same type.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// A screen of the app: what fills the window.
///
/// There is one today, so nothing goes anywhere yet. Where I was before, and where back and forward lead, is kept
/// here once a second screen exists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Screen {
    /// The inbox, and what the selected row changes.
    #[default]
    Review,
}

/// A live stream of the daemon that the app follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// The inbox of review.
    Inbox,
    /// The sessions of the machine.
    Sessions,
    /// The change that the window looks at: the one that the selected row names.
    /// It is followed for as long as the window looks at that change, and another one after it.
    Change,
}

/// Why a live stream did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing answers on the daemon's socket.
    Unreachable,
    /// A daemon answers, and it serves no such stream that this app reads: the two are of different versions.
    NotServed,
    /// The daemon serves the stream, and does not know what the app asked to follow.
    /// Only the stream of a change is refused so, and the app does not try again by itself.
    NotKnown,
}

/// How a live stream stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// The stream is open, and what it brought is as the daemon has it.
    Live,
    /// The stream is being opened. What the window holds is what it held last.
    Connecting,
    /// No daemon answers.
    NoDaemon,
    /// The daemon does not serve the stream as this app reads it.
    NotServed,
    /// The daemon does not know what the stream is about: the change that the window looks at.
    NotKnown,
}

/// Which head of a change counts as unread: the option "Unread counts" of Display options.
///
/// It travels with the follow of the inbox and of the change I look at, so the dots and the diff are about the same
/// head. An item and a change of the inbox name no head.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UnreadCounts {
    /// What is pushed: the head commit of the pull request of a change.
    #[default]
    Pushed,
    /// What is here: the commit that a checkout on the daemon's machine has the branch at.
    Here,
}

/// Who moved the selection to a row. Only what I select myself is opened, and opening a change reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedBy {
    /// A key or a click of mine on the list.
    Me,
    /// Nothing I selected in the list: the row that was selected is not drawn any more, a row came to name another
    /// change, or a worktree that I chose to adopt is a workspace now.
    Itself,
}

/// Something I did that no feature runs, by a key or a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellCommand {
    /// Ask review to ask its forges now, as when the window comes to the front.
    Refresh,
    /// Do something with a toast that is shown.
    Toast { id: ToastId, command: ToastCommand },
}

/// Whether review is asking its sources because the window asked it to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refreshing {
    /// Nothing was asked, or the sources said how current they are since.
    Idle,
    /// A refresh was asked, and the sources said nothing since.
    Asking,
}

/// Every key that no feature binds. The bindings are fixed.
/// `R` alone is the seen mark, so a refresh is `⌘R`, which a text field has no use for.
pub const KEYMAP: [Binding<ShellCommand>; 2] = [
    Binding {
        key: "cmd-r",
        focus: Focus::Commands,
        command: ShellCommand::Refresh,
    },
    Binding {
        key: "cmd-r",
        focus: Focus::Text,
        command: ShellCommand::Refresh,
    },
];

const REFRESH: Hint = Hint {
    keys: &["⌘R"],
    does: "refresh",
    kind: HintKind::Acts,
};

/// How long a refresh shows as asking when the sources say nothing.
/// A forge that fails as it failed before changes nothing on the stream, so the window cannot tell it answered.
pub const REFRESH_SHOWN_FOR: chrono::TimeDelta = chrono::TimeDelta::seconds(15);

/// What reaches the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellInput {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// Something I did, by a key or a click.
    Command(ShellCommand),
    /// Say this in a toast.
    Say(Toast),
    /// What was said about this is over: take its toast away.
    Unsay(ToastSubject),
    /// The moment came that [`Shell::wakes_at`] named.
    TimePassed,
    /// The sources of the inbox said how current they are: a refresh that was asked is answered.
    SourcesChanged,
    /// A stream brought a message.
    Heard(Stream),
    /// A stream did not open. The app tries again, and says so each time.
    Refused { stream: Stream, refusal: Refusal },
    /// A stream ended after it was open.
    Ended(Stream),
    /// The keys went to `focus`.
    Focused(Focus),
    /// The menu that had the keys closed: they go back to where they were when it opened.
    MenuLeft,
    /// The window looks at this change now, or at none: the selection came to a row that names it, or left it.
    Looked(Option<ChangeRef>),
    /// This head counts as unread from now on. The inbox and the change I look at are followed again with it.
    Counted(UnreadCounts),
}

/// What the app does for the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellEffect {
    /// Open a live stream, and try until it opens.
    /// Each try that fails comes back as [`ShellInput::Refused`], and each message as [`ShellInput::Heard`].
    Follow(Stream),
    /// Ask whoever serves a stream to ask its own sources now.
    Refresh(Stream),
    /// Follow the stream of this change in the place of the one that is followed, or follow none.
    /// Following is how the daemon learns what the window looks at, and no operation says it.
    /// A message of that stream comes back as [`ShellInput::Heard`] of [`Stream::Change`].
    LookAt(Option<ChangeRef>),
    /// Put `text` on the clipboard.
    Copy { text: String },
}

/// How one stream stands, and when it last said something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Followed {
    connection: Connection,
    heard_at: Option<Timestamp>,
}

/// The state of one window that no feature owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    front: Screen,
    focus: Focus,
    /// Where the keys go back to when the menu that has them closes.
    beneath: Focus,
    inbox: Followed,
    sessions: Followed,
    /// The change that the window looks at, and how its stream stands.
    looking: Option<ChangeRef>,
    change: Followed,
    /// The head that the streams are followed with.
    counting: UnreadCounts,
    /// When a refresh was asked that the sources did not answer yet.
    refresh_asked: Option<Timestamp>,
    toasts: Toasts,
}

/// A stream that is being opened, and brought nothing yet.
const OPENING: Followed = Followed {
    connection: Connection::Connecting,
    heard_at: None,
};

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

impl Shell {
    /// A window whose streams are not open, with its keys in the window.
    pub fn new() -> Self {
        Self {
            front: Screen::default(),
            focus: Focus::Commands,
            beneath: Focus::Commands,
            inbox: OPENING,
            sessions: OPENING,
            looking: None,
            change: OPENING,
            counting: UnreadCounts::default(),
            refresh_asked: None,
            toasts: Toasts::default(),
        }
    }

    /// A window as [`new`](Self::new) is, whose streams are followed with `counting` as the head that counts.
    pub fn counting(counting: UnreadCounts) -> Self {
        Self {
            counting,
            ..Self::new()
        }
    }

    /// Takes in one input at the moment `now`, and returns what the app has to do.
    pub fn handle(&mut self, input: ShellInput, now: Timestamp) -> Vec<ShellEffect> {
        self.toasts.pass(now);
        match input {
            ShellInput::TimePassed => Vec::new(),
            ShellInput::Say(toast) => {
                self.toasts.say(toast, now);
                Vec::new()
            }
            ShellInput::Unsay(about) => {
                self.toasts.unsay(&about);
                Vec::new()
            }
            ShellInput::Command(ShellCommand::Toast { id, command }) => {
                let copied = self.toasts.run(id, command, now);
                copied
                    .map(|text| ShellEffect::Copy { text })
                    .into_iter()
                    .collect()
            }
            ShellInput::WindowOpened => vec![
                ShellEffect::Follow(Stream::Inbox),
                ShellEffect::Follow(Stream::Sessions),
            ],
            ShellInput::WindowActivated | ShellInput::Command(ShellCommand::Refresh) => {
                self.refresh(now)
            }
            ShellInput::SourcesChanged => {
                self.refresh_asked = None;
                Vec::new()
            }
            ShellInput::Heard(stream) => {
                let followed = self.followed_mut(stream);
                followed.connection = Connection::Live;
                followed.heard_at = Some(now);
                Vec::new()
            }
            ShellInput::Refused { stream, refusal } => {
                if stream == Stream::Inbox {
                    self.refresh_asked = None;
                }
                self.followed_mut(stream).connection = match refusal {
                    Refusal::Unreachable => Connection::NoDaemon,
                    Refusal::NotServed => Connection::NotServed,
                    Refusal::NotKnown => Connection::NotKnown,
                };
                Vec::new()
            }
            ShellInput::Ended(Stream::Inbox) => {
                self.refresh_asked = None;
                self.inbox.connection = Connection::Connecting;
                vec![ShellEffect::Follow(Stream::Inbox)]
            }
            ShellInput::Ended(Stream::Sessions) => {
                self.sessions.connection = Connection::Connecting;
                vec![ShellEffect::Follow(Stream::Sessions)]
            }
            ShellInput::Ended(Stream::Change) => {
                // A stream that ended while the window looks at its change is opened again.
                // One that ended because the window looks elsewhere is the one of another change.
                if self.looking.is_none() {
                    return Vec::new();
                }
                self.change.connection = Connection::Connecting;
                vec![ShellEffect::LookAt(self.looking.clone())]
            }
            ShellInput::Focused(focus) => {
                if focus == Focus::Menu && self.focus != Focus::Menu {
                    self.beneath = self.focus;
                }
                self.focus = focus;
                Vec::new()
            }
            ShellInput::MenuLeft => {
                self.focus = self.beneath;
                Vec::new()
            }
            ShellInput::Looked(change) => {
                if change == self.looking {
                    return Vec::new();
                }
                self.looking.clone_from(&change);
                self.change = OPENING;
                vec![ShellEffect::LookAt(change)]
            }
            ShellInput::Counted(counting) => {
                if counting == self.counting {
                    return Vec::new();
                }
                // Following the other head is following another stream, which starts with a snapshot.
                self.counting = counting;
                self.inbox.connection = Connection::Connecting;
                let mut effects = vec![ShellEffect::Follow(Stream::Inbox)];
                if self.looking.is_some() {
                    self.change = OPENING;
                    effects.push(ShellEffect::LookAt(self.looking.clone()));
                }
                effects
            }
        }
    }

    /// Asks review to refresh while the inbox is live.
    fn refresh(&mut self, now: Timestamp) -> Vec<ShellEffect> {
        match self.inbox.connection {
            Connection::Live => {
                self.refresh_asked = Some(now);
                vec![ShellEffect::Refresh(Stream::Inbox)]
            }
            // A stream that opens makes its daemon ask by itself.
            Connection::Connecting
            | Connection::NoDaemon
            | Connection::NotServed
            | Connection::NotKnown => Vec::new(),
        }
    }

    /// Whether a refresh that was asked is still waiting for the sources at `now`.
    /// One shows as asking for [`REFRESH_SHOWN_FOR`] at most.
    pub fn refreshing(&self, now: Timestamp) -> Refreshing {
        match self.refresh_asked {
            Some(asked) if now - asked < REFRESH_SHOWN_FOR => Refreshing::Asking,
            Some(_) | None => Refreshing::Idle,
        }
    }

    /// The toasts in sight, the newest last.
    pub fn toasts(&self) -> &[ShownToast] {
        self.toasts.in_sight()
    }

    /// When the shell has to be told that [time passed](ShellInput::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        self.toasts.next_goes_at()
    }

    /// What `key` does with the toasts when nothing else wants it: `escape` dismisses the newest, while the keys are
    /// in the window.
    pub fn dismissed_by(&self, key: &str) -> Option<ShellCommand> {
        let newest = self.toasts.in_sight().last()?;
        (key == "escape" && self.focus == Focus::Commands).then_some(ShellCommand::Toast {
            id: newest.id,
            command: ToastCommand::Dismiss,
        })
    }

    /// The keys that no feature binds and that work now.
    pub fn hints(&self) -> Vec<Hint> {
        match self.focus {
            Focus::Commands => vec![REFRESH],
            Focus::Text | Focus::Menu => Vec::new(),
        }
    }

    /// The head that counts as unread, which the streams are followed with.
    pub fn unread_counts(&self) -> UnreadCounts {
        self.counting
    }

    /// The screen that fills the window.
    pub fn front(&self) -> Screen {
        self.front
    }

    /// Where the keys go now.
    pub fn focus(&self) -> Focus {
        self.focus
    }

    /// How `stream` stands.
    pub fn connection(&self, stream: Stream) -> Connection {
        self.followed(stream).connection
    }

    /// When `stream` last said something. While it is not live, what it brought is as of this moment.
    pub fn heard_at(&self, stream: Stream) -> Option<Timestamp> {
        self.followed(stream).heard_at
    }

    /// The change that the window looks at, when it looks at one.
    pub fn looking(&self) -> Option<&ChangeRef> {
        self.looking.as_ref()
    }

    fn followed(&self, stream: Stream) -> &Followed {
        match stream {
            Stream::Inbox => &self.inbox,
            Stream::Sessions => &self.sessions,
            Stream::Change => &self.change,
        }
    }

    fn followed_mut(&mut self, stream: Stream) -> &mut Followed {
        match stream {
            Stream::Inbox => &mut self.inbox,
            Stream::Sessions => &mut self.sessions,
            Stream::Change => &mut self.change,
        }
    }
}
