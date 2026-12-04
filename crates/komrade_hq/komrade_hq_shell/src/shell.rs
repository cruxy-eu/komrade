//! The state of one window that no feature owns.

use crate::keymap::Focus;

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
}

/// Why a live stream did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing answers on the daemon's socket.
    Unreachable,
    /// A daemon answers, and it serves no such stream that this app reads: the two are of different versions.
    NotServed,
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
}

/// What reaches the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellInput {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// A stream brought a message.
    Heard(Stream),
    /// A stream did not open. The app tries again, and says so each time.
    Refused { stream: Stream, refusal: Refusal },
    /// A stream ended after it was open.
    Ended(Stream),
    /// The keys went to `focus`.
    Focused(Focus),
}

/// What the app does for the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEffect {
    /// Open a live stream, and try until it opens.
    /// Each try that fails comes back as [`ShellInput::Refused`], and each message as [`ShellInput::Heard`].
    Follow(Stream),
    /// Ask whoever serves a stream to ask its own sources now.
    Refresh(Stream),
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
    inbox: Followed,
}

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
            inbox: Followed {
                connection: Connection::Connecting,
                heard_at: None,
            },
        }
    }

    /// Takes in one input at the moment `now`, and returns what the app has to do.
    pub fn handle(&mut self, input: ShellInput, now: Timestamp) -> Vec<ShellEffect> {
        match input {
            ShellInput::WindowOpened => vec![ShellEffect::Follow(Stream::Inbox)],
            ShellInput::WindowActivated => match self.inbox.connection {
                Connection::Live => vec![ShellEffect::Refresh(Stream::Inbox)],
                // A stream that opens makes its daemon ask by itself.
                Connection::Connecting | Connection::NoDaemon | Connection::NotServed => Vec::new(),
            },
            ShellInput::Heard(stream) => {
                let followed = self.followed_mut(stream);
                followed.connection = Connection::Live;
                followed.heard_at = Some(now);
                Vec::new()
            }
            ShellInput::Refused { stream, refusal } => {
                self.followed_mut(stream).connection = match refusal {
                    Refusal::Unreachable => Connection::NoDaemon,
                    Refusal::NotServed => Connection::NotServed,
                };
                Vec::new()
            }
            ShellInput::Ended(stream) => {
                self.followed_mut(stream).connection = Connection::Connecting;
                vec![ShellEffect::Follow(stream)]
            }
            ShellInput::Focused(focus) => {
                self.focus = focus;
                Vec::new()
            }
        }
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

    fn followed(&self, stream: Stream) -> &Followed {
        match stream {
            Stream::Inbox => &self.inbox,
        }
    }

    fn followed_mut(&mut self, stream: Stream) -> &mut Followed {
        match stream {
            Stream::Inbox => &mut self.inbox,
        }
    }
}
