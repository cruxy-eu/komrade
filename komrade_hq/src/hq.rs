//! The app as one state: its features side by side, and the one place that says what each tells the others.
//!
//! A feature of the app is a crate of its own, and names no other. This module is their composition root:
//! [`Hq`] holds the shell and every feature, hands each input to whom it concerns, and routes what a feature
//! says happened to the inputs of the others, in [`route`].
//! It decides nothing else: what a feature does with an input is the feature's.

use komrade_hq_change::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeState, ChangeView, Subject,
    UnseenLines,
};
use komrade_hq_inbox::{
    AdoptionOutcome, InboxCommand, InboxEvent, InboxInput, InboxMessage, InboxState, InboxView,
    SessionsMessage,
};
use komrade_hq_shell::{
    ChangeRef, Connection, Focus, Hint, Refreshing, Refusal, RowId, SelectedBy, Shell,
    ShellCommand, ShellEffect, ShellInput, ShownToast, Stream, Timestamp, UnreadCounts,
    command_for, in_order,
};

use komrade_kernel::SessionId;

use crate::settings::Settings;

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
    /// The stream of the sessions brought a message.
    Sessions(SessionsMessage),
    /// The stream of the sessions did not open. The tasks try again, and say so each time.
    SessionsRefused(Refusal),
    /// The stream of the sessions ended after it was open.
    SessionsEnded,
    /// The stream of `change` brought a message. A message is far larger than any other input, so it is kept
    /// apart.
    Change {
        change: ChangeRef,
        message: Box<ChangeMessage>,
    },
    /// The stream of `change` did not open. The tasks try again, and say so each time, unless the daemon does not
    /// know the change or serves no such stream.
    ChangeRefused { change: ChangeRef, refusal: Refusal },
    /// The stream of `change` ended after it was open.
    ChangeEnded { change: ChangeRef },
    /// The lines of `change` that are new since my last look were said. Only the fixtures say them yet.
    Unseen {
        change: ChangeRef,
        lines: Vec<UnseenLines>,
    },
    /// What came of adopting the worktree of `row`, which [`Effect::AdoptWorktree`] asked for.
    Adoption {
        row: RowId,
        outcome: AdoptionOutcome,
    },
    /// The moment came that [`Hq::wakes_at`] named.
    TimePassed,
    /// The code has room for `columns` columns of its font.
    CodeResized { columns: u32 },
}

/// Something I did, as a command of the feature that runs it, or of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Shell(ShellCommand),
    Inbox(InboxCommand),
    Change(ChangeCommand),
}

/// What the tasks of the app do for its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the stream of the inbox for the head `unread`, in the place of the one that is followed, and try until
    /// it opens. Each try that fails comes back as [`Input::StreamRefused`], and each message as [`Input::Review`].
    Follow { unread: UnreadCounts },
    /// Open the stream of the sessions, in the place of the one that is followed, and try until it opens. Each try
    /// that fails comes back as [`Input::SessionsRefused`], and each message as [`Input::Sessions`].
    FollowSessions,
    /// Ask review to ask its forges now.
    Refresh,
    /// Follow the stream of this change, with the head `unread`, in the place of the one that is followed, or
    /// follow none. It is how review learns which change I look at. Each message comes back as [`Input::Change`],
    /// a try that fails as [`Input::ChangeRefused`], and the end of an open stream as [`Input::ChangeEnded`].
    LookAt {
        change: Option<ChangeRef>,
        unread: UnreadCounts,
    },
    /// Set the read mark of `change` to `head`.
    MarkRead { change: ChangeRef, head: String },
    /// Keep these settings in `hq.toml`, in the place of the ones that are kept.
    Keep(Settings),
    /// Put `text` on the clipboard, in the place of what is there.
    Copy { text: String },
    /// Show `session` in my terminal, and bring the terminal to the front.
    OpenSession { session: SessionId },
    /// Ask the workspaces to adopt the worktree at `directory`, under the name that they give it. What comes of it
    /// comes back as [`Input::Adoption`] of `row`.
    AdoptWorktree { row: RowId, directory: String },
    /// Scroll the inbox to the line that the keys are at.
    ShowSelected,
}

/// What a feature said happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Inbox(InboxEvent),
    Change(ChangeEvent),
}

/// An input of the shell or of one feature, or what the tasks of the app do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Routed {
    Shell(ShellInput),
    Inbox(InboxInput),
    Change(ChangeInput),
    Task(Effect),
    /// Keep the settings as the shell and the features hold them now.
    Keep,
}

/// What an event becomes: the inputs of the shell and of the features that it concerns.
///
/// Every event is named here, also the ones that concern nobody yet, so a new event does not compile until this
/// says what becomes of it.
pub fn route(event: Event) -> Vec<Routed> {
    match event {
        Event::Inbox(InboxEvent::Selected(selected)) => {
            let looked = selected.as_ref().and_then(|row| row.change.clone());
            let by = selected.as_ref().map_or(SelectedBy::Itself, |row| row.by);
            let subject = match selected {
                None => Subject::Nothing,
                Some(selected) => match selected.change {
                    Some(change) => Subject::Change {
                        row: selected.row,
                        change,
                    },
                    None => Subject::Row { row: selected.row },
                },
            };
            // The change shows what it holds of the row, and the window looks at the change that the row names.
            vec![
                Routed::Change(ChangeInput::Show { subject, by }),
                Routed::Shell(ShellInput::Looked(looked)),
            ]
        }
        Event::Inbox(InboxEvent::SearchEntered) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Text))]
        }
        Event::Inbox(InboxEvent::SearchLeft) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Commands))]
        }
        Event::Inbox(InboxEvent::MenuEntered) => {
            vec![Routed::Shell(ShellInput::Focused(Focus::Menu))]
        }
        Event::Inbox(InboxEvent::MenuLeft) => vec![Routed::Shell(ShellInput::MenuLeft)],
        Event::Inbox(InboxEvent::WorktreeChosen { row, directory }) => {
            vec![Routed::Task(Effect::AdoptWorktree { row, directory })]
        }
        Event::Inbox(InboxEvent::Say(toast)) => vec![Routed::Shell(ShellInput::Say(toast))],
        Event::Inbox(InboxEvent::Unsay(about)) => vec![Routed::Shell(ShellInput::Unsay(about))],
        Event::Inbox(InboxEvent::ShowSelected) => vec![Routed::Task(Effect::ShowSelected)],
        Event::Inbox(InboxEvent::SourcesChanged) => {
            vec![Routed::Shell(ShellInput::SourcesChanged)]
        }
        Event::Inbox(InboxEvent::SessionChosen(session)) => {
            vec![Routed::Task(Effect::OpenSession { session })]
        }
        Event::Inbox(InboxEvent::DisplayOptionsChanged(display)) => {
            // The streams are followed with the head that counts, and the change reads the one it was opened at.
            vec![
                Routed::Shell(ShellInput::Counted(display.unread_counts)),
                Routed::Change(ChangeInput::Counted(display.unread_counts)),
                Routed::Keep,
            ]
        }
        Event::Change(ChangeEvent::FileOpened { .. }) => Vec::new(),
        Event::Change(ChangeEvent::Read { change, head }) => {
            vec![Routed::Task(Effect::MarkRead { change, head })]
        }
        Event::Change(ChangeEvent::OptionsChanged(_)) => vec![Routed::Keep],
        Event::Change(ChangeEvent::Copied { text }) => vec![Routed::Task(Effect::Copy { text })],
    }
}

/// What the window shows now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View<'a> {
    /// How the stream of review stands.
    pub connection: Connection,
    /// When review last said something. While the stream is not live, the inbox is as of this moment.
    pub as_of: Option<Timestamp>,
    /// How the stream of the sessions stands, and when it last said something.
    pub sessions_connection: Connection,
    pub sessions_as_of: Option<Timestamp>,
    /// Where the keys go.
    pub focus: Focus,
    pub inbox: &'a InboxView,
    /// What the selected row changes.
    pub change: &'a ChangeView,
    /// How the stream of the change that the selected row names stands.
    pub change_connection: Connection,
    /// The toasts in sight, the newest last.
    pub toasts: &'a [ShownToast],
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

    /// A window as [`new`](Self::new) is, with the settings that the app kept.
    pub fn with_settings(settings: Settings) -> Self {
        let counting = settings.display.unread_counts;
        let mut change = ChangeState::with_options(settings.change);
        change.handle(ChangeInput::Counted(counting));
        Self {
            shell: Shell::counting(counting),
            inbox: InboxState::with_display(settings.display),
            change,
        }
    }

    /// Takes in one input at the moment `now`, and returns what the tasks of the app have to do.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Effect> {
        let routed = match input {
            Input::WindowOpened => vec![Routed::Shell(ShellInput::WindowOpened)],
            Input::WindowActivated => vec![Routed::Shell(ShellInput::WindowActivated)],
            Input::Command(Command::Shell(command)) => {
                vec![Routed::Shell(ShellInput::Command(command))]
            }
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
            Input::Sessions(message) => vec![
                Routed::Shell(ShellInput::Heard(Stream::Sessions)),
                Routed::Inbox(InboxInput::Sessions(message)),
            ],
            Input::SessionsRefused(refusal) => vec![Routed::Shell(ShellInput::Refused {
                stream: Stream::Sessions,
                refusal,
            })],
            Input::SessionsEnded => vec![
                Routed::Shell(ShellInput::Ended(Stream::Sessions)),
                Routed::Inbox(InboxInput::SessionsEnded),
            ],
            Input::Change { change, message } => {
                // The change holds what every change said. The stream that stands is the one of the change that
                // the window looks at: a message of one it looked at before says nothing of that.
                let heard = self
                    .looks_at(&change)
                    .then_some(ShellInput::Heard(Stream::Change));
                let content = Routed::Change(ChangeInput::Content { change, message });
                heard
                    .map(Routed::Shell)
                    .into_iter()
                    .chain([content])
                    .collect()
            }
            Input::ChangeRefused { change, refusal } => self
                .looks_at(&change)
                .then_some(Routed::Shell(ShellInput::Refused {
                    stream: Stream::Change,
                    refusal,
                }))
                .into_iter()
                .collect(),
            Input::ChangeEnded { change } => self
                .looks_at(&change)
                .then_some(Routed::Shell(ShellInput::Ended(Stream::Change)))
                .into_iter()
                .collect(),
            Input::Unseen { change, lines } => {
                vec![Routed::Change(ChangeInput::Unseen { change, lines })]
            }
            Input::Adoption { row, outcome } => {
                vec![Routed::Inbox(InboxInput::Adoption { row, outcome })]
            }
            Input::TimePassed => vec![Routed::Shell(ShellInput::TimePassed)],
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
                let unread = self.shell.unread_counts();
                effects.extend(asked.into_iter().map(|effect| match effect {
                    ShellEffect::Follow(Stream::Inbox) => Effect::Follow { unread },
                    ShellEffect::Follow(Stream::Sessions) => Effect::FollowSessions,
                    ShellEffect::Follow(Stream::Change) => Effect::LookAt {
                        change: self.shell.looking().cloned(),
                        unread,
                    },
                    // Review asks its forges for the inbox and for every followed change with one operation.
                    ShellEffect::Refresh(_) => Effect::Refresh,
                    ShellEffect::LookAt(change) => Effect::LookAt { change, unread },
                    ShellEffect::Copy { text } => Effect::Copy { text },
                }));
                Vec::new()
            }
            Routed::Task(effect) => {
                effects.push(effect);
                Vec::new()
            }
            Routed::Keep => {
                effects.push(Effect::Keep(self.settings()));
                Vec::new()
            }
            Routed::Inbox(input) => {
                let events = self.inbox.handle(input, now);
                events.into_iter().map(Event::Inbox).collect()
            }
            Routed::Change(input) => {
                let events = self.change.handle(input);
                events.into_iter().map(Event::Change).collect()
            }
        }
    }

    /// Whether `change` is the one that the window looks at.
    fn looks_at(&self, change: &ChangeRef) -> bool {
        self.shell.looking() == Some(change)
    }

    /// What the window shows now.
    pub fn view(&self) -> View<'_> {
        View {
            connection: self.shell.connection(Stream::Inbox),
            as_of: self.shell.heard_at(Stream::Inbox),
            sessions_connection: self.shell.connection(Stream::Sessions),
            sessions_as_of: self.shell.heard_at(Stream::Sessions),
            focus: self.shell.focus(),
            inbox: self.inbox.view(),
            change: self.change.view(),
            change_connection: self.shell.connection(Stream::Change),
            toasts: self.shell.toasts(),
            hints: self.hints(),
        }
    }

    /// The command that `key` runs now. A key is written as gpui writes a keystroke: `j`, `/`, `escape`.
    /// The shell and then the features are asked in turn, so a key that two of them bind runs the command of the
    /// first. A toast is dismissed by a key that nobody else wants.
    pub fn command_for(&self, key: &str) -> Option<Command> {
        let focus = self.shell.focus();
        command_for(&komrade_hq_shell::KEYMAP, key, focus)
            .map(Command::Shell)
            .or_else(|| self.inbox.command_for(key, focus).map(Command::Inbox))
            .or_else(|| command_for(&komrade_hq_change::KEYMAP, key, focus).map(Command::Change))
            .or_else(|| self.shell.dismissed_by(key).map(Command::Shell))
    }

    /// When the app has to be told that [time passed](Input::TimePassed), if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        self.shell.wakes_at()
    }

    /// Whether a refresh that the window asked for waits for the sources at `now`.
    pub fn refreshing(&self, now: Timestamp) -> Refreshing {
        self.shell.refreshing(now)
    }

    /// The settings as the shell and the features hold them now.
    pub fn settings(&self) -> Settings {
        Settings {
            display: self.inbox.display(),
            change: self.change.options(),
        }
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
        hints.extend(self.shell.hints());
        in_order(hints)
    }
}

/// What the app shows without a daemon: the inbox that the inbox holds itself, and what the changes that its
/// rows name hold, as the change holds it.
pub mod fixtures {
    use komrade_hq_inbox::{AdoptionOutcome, InboxMessage, SessionsMessage};

    use super::Input;

    /// What comes of adopting a worktree without a daemon.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum Adopting {
        /// It is only shown.
        #[default]
        OnlyShown,
        /// Nothing yet, as while a daemon searches for it.
        Unanswered,
        /// It is refused, as a daemon refuses a name that is taken.
        Refused,
    }

    impl Adopting {
        /// What is answered, or none while nothing is.
        pub fn outcome(self) -> Option<AdoptionOutcome> {
            match self {
                Self::OnlyShown => Some(AdoptionOutcome::OnlyShown),
                Self::Unanswered => None,
                Self::Refused => Some(AdoptionOutcome::NameTaken {
                    reason:
                        "the name `platform/0.19/fix-retry` is taken, or was once: choose another"
                            .to_owned(),
                }),
            }
        }
    }

    /// The inbox as the first message of a stream.
    pub fn snapshot() -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot()
    }

    /// The same, with the last activity of each item counted back from `now`.
    pub fn snapshot_at(now: komrade_hq_shell::Timestamp) -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot_at(now)
    }

    /// The same, on a machine with no factory.
    pub fn snapshot_without_factory_at(now: komrade_hq_shell::Timestamp) -> InboxMessage {
        komrade_hq_inbox::fixtures::snapshot_without_factory_at(now)
    }

    /// The sessions of the inbox as the first message of a stream, started so long before `now`.
    pub fn sessions_at(now: komrade_hq_shell::Timestamp) -> SessionsMessage {
        komrade_hq_inbox::fixtures::sessions_at(now)
    }

    /// What the changes of the inbox hold, as the streams of those changes would bring it: both features name a
    /// change by the same value, so what the change holds of one is shown under the row that names it.
    /// A row that names a change that the change holds nothing of has no pull request, and its stream says so.
    pub fn changes() -> Vec<Input> {
        let held = komrade_hq_change::fixtures::changes();
        let named = komrade_hq_inbox::fixtures::changes().into_iter();
        let without_pull_request = named
            .filter(|row| held.iter().all(|fixture| fixture.change != row.change))
            .map(|row| Input::Change {
                change: row.change,
                message: Box::new(komrade_hq_change::fixtures::without_pull_request()),
            })
            .collect::<Vec<_>>();
        let said = held.into_iter().flat_map(|fixture| {
            let content = Input::Change {
                change: fixture.change.clone(),
                message: Box::new(fixture.message),
            };
            let unseen = Input::Unseen {
                change: fixture.change,
                lines: fixture.unseen,
            };
            [content, unseen]
        });
        said.chain(without_pull_request).collect()
    }

    /// The same, with the first change that the change holds as large as a pull request gets:
    /// `komrade_hq_change::fixtures::large`.
    pub fn large_changes() -> Vec<Input> {
        let first = komrade_hq_change::fixtures::changes().remove(0).change;
        let mut changes = changes();
        for input in &mut changes {
            if let Input::Change { change, message } = input
                && *change == first
            {
                **message = komrade_hq_change::fixtures::large(
                    komrade_hq_change::fixtures::LARGE_FILES,
                    komrade_hq_change::fixtures::LARGE_LINES_PER_FILE,
                );
            }
        }
        changes
    }
}
