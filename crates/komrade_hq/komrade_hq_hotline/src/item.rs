//! One thing that waits for me, and what of it decides where it stands.

use std::cmp::Ordering;

use komrade_hq_shell::Timestamp;
use komrade_kernel::{MessageId, SessionId};
use komrade_sessions_api::{AgentState, BlockedOn, Place, Session, TerminalState};
use komrade_walkie_talkie_api::{Asks, Kind, Undoing, Waiting, WentOnWithoutMe};

/// One thing that waits for me, or that did until its agent went on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A question to me, or an escalation.
    Message(Box<Waiting>),
    /// A question to me whose agent went on without my answer.
    WentOn(Box<WentOnWithoutMe>),
    /// A session whose agent asks whether it may do something.
    Permission(Box<Blocked>),
}

/// What names an [`Item`]. A question keeps its name when its agent goes on without me.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemId {
    Message(MessageId),
    Session(SessionId),
}

impl ItemId {
    /// Any order that is the same each time, for two that are alike in everything else.
    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Message(one), Self::Message(other)) => one.cmp(other),
            (Self::Session(one), Self::Session(other)) => one.as_str().cmp(other.as_str()),
            (Self::Message(_), Self::Session(_)) => Ordering::Less,
            (Self::Session(_), Self::Message(_)) => Ordering::Greater,
        }
    }
}

/// A session that is blocked on a permission. The prompt itself is in its terminal alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    pub session: SessionId,
    pub place: Place,
    /// What the session is called in its place.
    pub name: String,
    pub since: Timestamp,
}

/// Whether I can decide it on its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decided {
    OnTheRow,
    /// It needs a closer look, for this reason.
    Closer(Closer),
}

/// Why something is not decided on its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closer {
    /// Nothing takes back what I decide.
    Final,
    NothingToChooseFrom,
    Escalation,
    Permission,
    /// It says something that only a later version of komrade knows, which may be a reason to look closer.
    NotUnderstood,
}

/// Whether the agent that asks stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    StandsStill {
        since: Timestamp,
    },
    WorksOn,
    /// Nobody says it, as of a plain shell, or of a session whose terminal is gone.
    NotKnown,
}

impl Item {
    pub fn id(&self) -> ItemId {
        match self {
            Self::Message(waiting) => ItemId::Message(waiting.message.clone()),
            Self::WentOn(went_on) => ItemId::Message(went_on.question.message.clone()),
            Self::Permission(blocked) => ItemId::Session(blocked.session.clone()),
        }
    }

    /// The session that asks, when a session does.
    pub fn session(&self) -> Option<&SessionId> {
        match self {
            Self::Message(waiting) => waiting.session.as_ref(),
            Self::WentOn(went_on) => went_on.question.session.as_ref(),
            Self::Permission(blocked) => Some(&blocked.session),
        }
    }

    /// Since when it waits, or waited, for me.
    pub fn since(&self) -> Timestamp {
        match self {
            Self::Message(waiting) => waiting.sent_at,
            Self::WentOn(went_on) => went_on.question.sent_at,
            Self::Permission(blocked) => blocked.since,
        }
    }

    /// The question or the escalation that it is about.
    pub fn question(&self) -> Option<&Waiting> {
        match self {
            Self::Message(waiting) => Some(waiting),
            Self::WentOn(went_on) => Some(&went_on.question),
            Self::Permission(_) => None,
        }
    }

    /// Whether nothing of the text of its question is there, though it has one.
    pub fn lacks_its_text(&self) -> bool {
        let question = self.question();
        question.is_some_and(|it| it.cut.is_some() && it.body.as_str().is_empty())
    }

    pub fn decided(&self) -> Decided {
        match self {
            Self::Message(waiting) => decided(waiting),
            Self::WentOn(went_on) => decided(&went_on.question),
            Self::Permission(_) => Decided::Closer(Closer::Permission),
        }
    }

    /// Whether its agent says that something else waits for my answer too.
    pub(crate) fn holds_something_up(&self) -> bool {
        let asks = self.question().and_then(|it| it.asks.as_ref());
        asks.is_some_and(|it| it.holds_up.is_some())
    }
}

fn decided(waiting: &Waiting) -> Decided {
    let closer = match waiting.kind {
        Kind::Question => waiting
            .asks
            .as_deref()
            .map_or(Some(Closer::NothingToChooseFrom), closer),
        Kind::Escalation => Some(Closer::Escalation),
        // None of the others waits for me today.
        Kind::Note | Kind::Answer | Kind::TakenBack | Kind::WentOn | Kind::Unknown => {
            Some(Closer::NotUnderstood)
        }
    };
    closer.map_or(Decided::OnTheRow, Decided::Closer)
}

fn closer(asks: &Asks) -> Option<Closer> {
    match asks.undoing {
        Some(Undoing::Final) => return Some(Closer::Final),
        Some(Undoing::Unknown) => return Some(Closer::NotUnderstood),
        // `walkie-talkie.md`, "A question to me": an agent says neither only when nothing would have to be turned round,
        // and that it is final when in doubt.
        Some(Undoing::CanBeUndone) | None => {}
    }
    asks.options
        .is_empty()
        .then_some(Closer::NothingToChooseFrom)
}

impl Standing {
    pub(crate) fn of(session: Option<&Session>) -> Self {
        let Some(session) = session.filter(|it| may_run(it)) else {
            return Self::NotKnown;
        };
        let Some(agent) = &session.agent else {
            return Self::NotKnown;
        };
        match agent.status {
            AgentState::Working => Self::WorksOn,
            AgentState::Idle
            | AgentState::Done
            | AgentState::Blocked { .. }
            | AgentState::Error => Self::StandsStill { since: agent.since },
        }
    }
}

/// `session` as something that waits for me, when its agent asks for a permission.
pub(crate) fn blocked(session: &Session) -> Option<Blocked> {
    let agent = session.agent.as_ref().filter(|_| may_run(session))?;
    let asks = match agent.status {
        AgentState::Blocked { on } => on == Some(BlockedOn::Permission),
        AgentState::Idle | AgentState::Working | AgentState::Done | AgentState::Error => false,
    };
    asks.then(|| Blocked {
        session: session.id.clone(),
        place: session.place.clone(),
        name: session.name.clone(),
        since: agent.since,
    })
}

/// Whether its terminal runs, as far as anybody knows: what an agent did last says nothing of now once it is gone.
fn may_run(session: &Session) -> bool {
    match session.state {
        TerminalState::Live | TerminalState::Unknown => true,
        TerminalState::Down | TerminalState::Gone | TerminalState::Unreachable => false,
    }
}
