//! The app as one state: its features side by side, and the one place that says what each tells the others.
//!
//! A feature of the app is a crate of its own, and names no other. This module is their composition root:
//! [`Hq`] holds the shell and every feature, hands each input to whom it concerns, and routes what a feature
//! says happened to the inputs of the others, in [`route`].
//! It decides nothing else: what a feature does with an input is the feature's.

use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeState, ChangeView, ChangedFiles, Subject,
};
use komrade_hq_inbox::{InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, InboxView};
use komrade_hq_shell::{
    Connection, Focus, Hint, Refusal, RowId, Shell, ShellEffect, ShellInput, Stream, Timestamp,
    command_for, in_order,
};

/// What reaches the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// The window is on the screen.
    WindowOpened,
    /// The window came to the front.
    WindowActivated,
    /// Something I did, by a key or a click.
    Command(Command),
    /// The stream of review brought a message.
    Review(InboxMessage),
    /// The stream of review did not open. The tasks try again, and say so each time.
    StreamRefused(Refusal),
    /// The stream of review ended after it was open.
    StreamEnded,
    /// What the row `row` changes was said.
    Files { row: RowId, files: ChangedFiles },
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
}

/// Something I did, as a command of the feature that runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Inbox(InboxCommand),
    Change(ChangeCommand),
}

/// What the tasks of the app do for its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the live stream of review, and try until it opens.
    /// Each try that fails comes back as [`Input::StreamRefused`], and each message as [`Input::Review`].
    Follow,
    /// Ask review to ask its forges now.
    Refresh,
}

/// What a feature said happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Inbox(InboxEvent),
    Change(ChangeEvent),
}

/// An input of the shell or of one feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    Shell(ShellInput),
    Inbox(InboxInput),
    Change(ChangeInput),
}

/// What an event becomes: the inputs of the shell and of the features that it concerns.
///
/// Every event is named here, also the ones that concern nobody yet, so a new event does not compile until this
/// says what becomes of it.
pub fn route(event: Event) -> Vec<Routed> {
    match event {
        Event::Inbox(InboxEvent::Selected(selected)) => {
            let subject = match selected {
                None => Subject::Nothing,
                Some(selected) => match selected.pull_request {
                    Some(pull_request) => Subject::PullRequest {
                        row: selected.row,
                        pull_request,
                    },
                    None => Subject::Row { row: selected.row },
                },
            };
            vec![Routed::Change(ChangeInput::Show(subject))]
        }
        Event::Inbox(InboxEvent::SearchEntered) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Text))]
        }
        Event::Inbox(InboxEvent::SearchLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Commands))]
        }
        Event::Change(ChangeEvent::FileOpened { .. }) => Vec::new(),
    }
}

/// What the window shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View<'a> {
    /// How the stream of review stands.
    pub connection: Connection,
    /// When review last said something. While the stream is not live, the inbox is as of this moment.
    pub as_of: Option<Timestamp>,
    /// Where the keys go.
    pub focus: Focus,
    pub inbox: &'a InboxView,
    /// What the selected row changes.
    pub change: &'a ChangeView,
    /// The keys that work now.
    pub hints: Vec<Hint>,
}

/// The state of one window of komrade HQ: the shell, and every feature.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hq {
    shell: Shell,
    inbox: InboxState,
    change: ChangeState,
}

impl Hq {
    /// A window that holds nothing yet, and whose stream is not open.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes in one input at the moment `now`, and returns what the tasks of the app have to do.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Effect> {
        let routed = match input {
            Input::WindowOpened => vec![Routed::Shell(ShellInput::WindowOpened)],
            Input::WindowActivated => vec![Routed::Shell(ShellInput::WindowActivated)],
            Input::Command(Command::Inbox(command)) => {
                vec![Routed::Inbox(InboxInput::Command(command))]
            }
            Input::Command(Command::Change(command)) => {
                vec![Routed::Change(ChangeInput::Command(command))]
            }
            Input::Review(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Inbox)),
                Routed::Inbox(InboxInput::Review(message)),
            ],
            Input::StreamRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Inbox,
                refusal,
            })],
            Input::StreamEnded => vec![Routed::Shell(ShellInput::Ended(Stream::Inbox))],
            Input::Files { row, files } => vec![Routed::Change(ChangeInput::Files { row, files })],
            Input::CodeResized { columns } => {
                vec![Routed::Change(ChangeInput::CodeResized { columns })]
            }
        };
        let mut effects = Vec::new();
        // What an input sets off is taken in before the next input: an event becomes inputs, which come first.
        let mut waiting: Vec<Routed> = routed.into_iter().rev().collect();
        while let Some(next) = waiting.pop() {
            let events = self.take(next, now, &mut effects);
            let set_off = events.into_iter().flat_map(route);
            waiting.extend(set_off.collect::<Vec<_>>().into_iter().rev());
        }
        effects
    }

    /// Hands one input to whom it is for, and returns what that one said happened.
    fn take(&mut self, routed: Routed, now: Timestamp, effects: &mut Vec<Effect>) -> Vec<Event> {
        match routed {
            Routed::Shell(input) => {
                let asked = self.shell.handle(input, now);
                effects.extend(asked.into_iter().map(|effect| match effect {
                    ShellEffect::Follow(Stream::Inbox) => Effect::Follow,
                    ShellEffect::Refresh(Stream::Inbox) => Effect::Refresh,
                }));
                Vec::new()
            }
            Routed::Inbox(input) => {
                let events = self.inbox.handle(input);
                events.into_iter().map(Event::Inbox).collect()
            }
            Routed::Change(input) => {
                let events = self.change.handle(input);
                events.into_iter().map(Event::Change).collect()
            }
        }
    }

    /// What the window shows now.
    pub fn view(&self) -> View<'_> {
        View {
            connection: self.shell.connection(Stream::Inbox),
            as_of: self.shell.heard_at(Stream::Inbox),
            focus: self.shell.focus(),
            inbox: self.inbox.view(),
            change: self.change.view(),
            hints: self.hints(),
        }
    }

    /// The command that `key` runs now. A key is written as gpui writes a keystroke: `j`, `/`, `escape`.
    /// The features are asked in turn, so a key that two of them bind runs the command of the first.
    pub fn command_for(&self, key: &str) -> Option<Command> {
        let focus = self.shell.focus();
        let of_the_inbox = command_for(&komrade_hq_inbox::KEYMAP, key, focus).map(Command::Inbox);
        of_the_inbox
            .or_else(|| command_for(&komrade_hq_change::KEYMAP, key, focus).map(Command::Change))
    }

    /// Where the keys go now.
    pub fn focus(&self) -> Focus {
        self.shell.focus()
    }

    /// The keys that work now, as the bar at the foot of the window names them.
    fn hints(&self) -> Vec<Hint> {
        let focus = self.shell.focus();
        let mut hints = self.inbox.hints(focus);
        hints.extend(self.change.hints(focus));
        in_order(hints)
    }
}

/// What the app shows without a daemon: the inbox that the inbox holds itself, and what the pull requests of its
/// rows change, as the change holds it.
pub mod fixtures {
    use komrade_hq_change::ChangedFiles;
    use komrade_hq_inbox::InboxMessage;
    use komrade_hq_shell::RowId;

    /// The inbox as the first message of a stream.
    pub fn snapshot() -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot()
    }

    /// What the pull requests of the inbox change, each with its row: both features name a pull request by the
    /// same value.
    pub fn files() -> Vec<(RowId, ChangedFiles)> {
        let changes = komrade_hq_change::fixtures::changes();
        komrade_hq_inbox::fixtures::pull_requests()
            .into_iter()
            .filter_map(|listed| {
                let change = changes
                    .iter()
                    .find(|change| change.pull_request == listed.pull_request)?;
                Some((listed.row, change.files.clone()))
            })
            .collect()
    }
}
