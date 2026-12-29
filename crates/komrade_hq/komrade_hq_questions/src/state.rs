//! The state of the questions in one window.

use komrade_control_api::StreamMessage;
use komrade_hq_shell::{Names, SessionName};
use komrade_kernel::{Address, SessionId, WorkspaceAddress};
use komrade_sessions_api::{Place, SessionList, SessionListChange};

use crate::open::{self, OpenRows, Toward};
use crate::question::{
    AnsweredWhere, DecidedQuestion, Ended, ItemId, OpenQuestion, Question, Sent, Standing,
};

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// What reaches the questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsInput {
    /// These are all that are open now. Until the next word they are, as far as anybody knows.
    Open(Vec<OpenQuestion>),
    /// The daemon that answers does not serve the questions.
    NotServed,
    /// These are the ones that are decided, the newest first.
    Decided(Vec<DecidedQuestion>),
    /// The stream of the sessions brought a message. They say where the one is that asks.
    Sessions(SessionsMessage),
    /// Nobody says what sessions there are.
    SessionsNotServed,
    /// Where the screen is now.
    Shown(Shown),
    /// Something I did, by a key or a click.
    Command(QuestionsCommand),
}

/// Where the screen is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    InFront,
    /// I went from it to another place, and come back from there.
    BehindAnotherPlace,
    /// I am at a workspace.
    #[default]
    Away,
}

/// Which questions are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Open,
    Decided,
}

/// Something I did on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsCommand {
    Next,
    Previous,
    /// Go to this question.
    GoTo(ItemId),
    Show(Filter),
    /// Show what is decided, or what is open again.
    ToggleDecided,
    /// When I am at no question, show the first of those that came, or go back when none did.
    GoOn,
    /// Go to the session that asks.
    GoToSession,
}

/// What the app has to do, or the rest of it may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsEvent {
    /// This many are open now, which is another number than before.
    Waits(usize),
    /// I want to go to the session that asks, in its workspace.
    SessionAsked {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// I want to go to the session that asks, which is in no workspace and so has no tab.
    TerminalAsked(SessionName),
    /// I want to go to the session that asks, which is gone.
    SessionIsGone,
    /// I am done here, and want to go back to where I came from.
    Done,
}

/// The questions, as the window shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionsView {
    /// How many are open.
    pub waits: usize,
    pub filter: Filter,
    /// The rows of the list, from top to bottom.
    pub rows: Vec<RowView>,
    pub selected: Option<ItemId>,
    /// How many came while I was at none, because none was open.
    pub came: usize,
    /// Why nobody can say that nothing is open.
    pub not_known: Option<NotKnown>,
    pub kept: Kept,
    pub names: Names,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKnown {
    NotSaidYet,
    /// The daemon does not serve them.
    NotServed,
}

/// Whether anybody keeps what is decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kept {
    #[default]
    NotYet,
    Kept,
}

/// One question on the list, with all that a row of any form says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub question: Question,
    pub is: RowIs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowIs {
    Open {
        standing: Standing,
        answered: AnsweredWhere,
        /// What I answered, when its agent does not have it yet.
        sent: Option<Sent>,
    },
    /// It ended while I was there.
    Left,
    Decided(Ended),
}

impl From<&OpenQuestion> for RowView {
    fn from(open: &OpenQuestion) -> Self {
        Self {
            question: open.question.clone(),
            is: RowIs::Open {
                standing: open.standing,
                answered: open.answered_where(),
                sent: open.sent.clone(),
            },
        }
    }
}

impl RowView {
    /// Whether it waits for my answer.
    pub fn is_open(&self) -> bool {
        match &self.is {
            RowIs::Open { sent, .. } => sent.is_none(),
            RowIs::Left | RowIs::Decided(_) => false,
        }
    }
}

/// What was said to be open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Said {
    #[default]
    NotYet,
    NotServed,
    Open(Vec<OpenQuestion>),
}

/// How the rows of what is open are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Anew,
    GoesOn,
}

/// The state of the questions in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionsState {
    said: Said,
    open: OpenRows,
    /// None while nobody keeps them.
    decided: Option<Vec<RowView>>,
    /// The one that I am at among those that are decided.
    at_decided: Option<ItemId>,
    sessions: Option<SessionList>,
    shown: Shown,
    filter: Filter,
    /// How many were last said to be open.
    waited: usize,
    view: QuestionsView,
}

impl QuestionsState {
    pub fn view(&self) -> &QuestionsView {
        &self.view
    }

    pub(crate) fn shown(&self) -> Shown {
        self.shown
    }

    /// The question that I am at.
    pub fn selected(&self) -> Option<&RowView> {
        let selected = self.view.selected.as_ref()?;
        self.view.rows.iter().find(|it| it.question.id == *selected)
    }

    pub fn handle(&mut self, input: QuestionsInput) -> Vec<QuestionsEvent> {
        let mut events = Vec::new();
        // Nothing is over because nobody says any more what is open.
        let mut list = match (self.shown, &self.said) {
            (Shown::Away, _) | (_, Said::NotYet | Said::NotServed) => Listing::Anew,
            (Shown::InFront | Shown::BehindAnotherPlace, Said::Open(_)) => Listing::GoesOn,
        };
        match input {
            QuestionsInput::Open(open) => self.said = Said::Open(open),
            QuestionsInput::NotServed => {
                self.said = Said::NotServed;
                list = Listing::Anew;
            }
            QuestionsInput::Decided(decided) => {
                let rows: Vec<_> = decided.into_iter().map(RowView::from).collect();
                let at = self.at_decided.as_ref();
                let is_there = rows.iter().any(|it| at == Some(&it.question.id));
                if !is_there {
                    self.at_decided = rows.first().map(|it| it.question.id.clone());
                }
                self.decided = Some(rows);
            }
            QuestionsInput::Sessions(message) => self.take_sessions(message),
            QuestionsInput::SessionsNotServed => self.sessions = None,
            QuestionsInput::Shown(shown) => {
                if shown == Shown::Away {
                    list = Listing::Anew;
                    self.open.leaves();
                    self.filter = Filter::Open;
                    let decided = self.decided.iter().flatten().next();
                    self.at_decided = decided.map(|it| it.question.id.clone());
                }
                self.shown = shown;
            }
            QuestionsInput::Command(command) => events.extend(self.command(command)),
        }
        self.renew(list);
        events.extend(self.says_how_many_wait());
        events
    }

    fn command(&mut self, command: QuestionsCommand) -> Option<QuestionsEvent> {
        match command {
            QuestionsCommand::Next => self.go(Toward::Next),
            QuestionsCommand::Previous => self.go(Toward::Previous),
            QuestionsCommand::GoTo(id) => match self.filter {
                Filter::Open => self.open.select(&id),
                Filter::Decided => {
                    let mut decided = self.decided.iter().flatten();
                    if decided.any(|it| it.question.id == id) {
                        self.at_decided = Some(id);
                    }
                }
            },
            QuestionsCommand::Show(filter) => self.filter = filter,
            QuestionsCommand::ToggleDecided => {
                self.filter = match self.filter {
                    Filter::Open => Filter::Decided,
                    Filter::Decided => Filter::Open,
                }
            }
            QuestionsCommand::GoOn => {
                let is_at_none = self.filter == Filter::Open && self.open.selected().is_none();
                if is_at_none && self.view.not_known.is_none() {
                    if self.view.came == 0 {
                        return Some(QuestionsEvent::Done);
                    }
                    self.open.go_to_the_first();
                }
            }
            QuestionsCommand::GoToSession => return self.goes_to_the_session(),
        }
        None
    }

    fn go(&mut self, toward: Toward) {
        match self.filter {
            Filter::Open => self.open.go(toward),
            Filter::Decided => {
                let decided = self.decided.as_deref().unwrap_or_default();
                open::go(decided, &mut self.at_decided, toward);
            }
        }
    }

    fn goes_to_the_session(&self) -> Option<QuestionsEvent> {
        let id = &self.selected()?.question.asker.session;
        let mut sessions = self.sessions.iter().flat_map(|it| &it.sessions);
        let Some(session) = sessions.find(|it| it.id == *id) else {
            return Some(QuestionsEvent::SessionIsGone);
        };
        let id = session.id.clone();
        Some(match &session.place {
            Place::Workspace { workspace } => QuestionsEvent::SessionAsked {
                workspace: workspace.clone(),
                session: id,
            },
            Place::Home { .. } | Place::Free => QuestionsEvent::TerminalAsked(SessionName {
                id,
                name: session.name.clone(),
            }),
        })
    }

    fn take_sessions(&mut self, message: SessionsMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.sessions = Some(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if let Some(sessions) = &mut self.sessions {
                    sessions.apply(change.change);
                }
            }
        }
    }

    fn renew(&mut self, list: Listing) {
        let (now, not_known): (&[_], _) = match &self.said {
            Said::Open(open) => (open, None),
            Said::NotYet => (&[], Some(NotKnown::NotSaidYet)),
            Said::NotServed => (&[], Some(NotKnown::NotServed)),
        };
        match list {
            Listing::Anew => self.open.anew(now),
            Listing::GoesOn => self.open.go_on(now),
        }
        let waits = now.iter().filter(|it| it.sent.is_none()).count();
        let (rows, selected) = match self.filter {
            Filter::Open => (self.open.rows().to_vec(), self.open.selected()),
            Filter::Decided => (
                self.decided.clone().unwrap_or_default(),
                self.at_decided.as_ref(),
            ),
        };
        let is_at_none = self.filter == Filter::Open && selected.is_none();
        let addresses: Vec<_> = rows.iter().filter_map(address_of).collect();
        self.view = QuestionsView {
            waits,
            filter: self.filter,
            selected: selected.cloned(),
            came: if is_at_none { waits } else { 0 },
            not_known,
            kept: match self.decided {
                Some(_) => Kept::Kept,
                None => Kept::NotYet,
            },
            names: Names::new(&addresses, None),
            rows,
        };
    }

    fn says_how_many_wait(&mut self) -> Option<QuestionsEvent> {
        let waits = self.view.waits;
        let before = std::mem::replace(&mut self.waited, waits);
        (before != waits).then_some(QuestionsEvent::Waits(waits))
    }
}

impl From<DecidedQuestion> for RowView {
    fn from(decided: DecidedQuestion) -> Self {
        Self {
            question: decided.question,
            is: RowIs::Decided(decided.ended),
        }
    }
}

/// The address of whoever asks, as the names know it.
pub(crate) fn address_of(row: &RowView) -> Option<Address> {
    let address = row.question.asker.address.as_ref()?;
    Some(Address::Session {
        session: address.session.clone(),
        workspace: address.workspace.clone(),
    })
}
