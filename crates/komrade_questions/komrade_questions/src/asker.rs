use std::collections::BTreeSet;
use std::fmt;

use chrono::{DateTime, Utc};
use komrade_kernel::{SessionAddress, SessionId};
use komrade_text::{is_blank, several_lines};

use crate::asked::QuestionRef;

/// One start of an agent, by an ID that no other start has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentStart(String);

impl AgentStart {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What an agent does while its question is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It asked in a dialog, and does nothing until that ends.
    StandsStill,
    /// It asked and works on, or ended its turn. So nothing that it does ends its question.
    WorksOn,
}

/// Who asks, and when. It names no address: a free session has none, and asks too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub session: SessionId,
    pub start: AgentStart,
    pub standing: Standing,
    /// The process of the agent, which tells it from one that it runs itself.
    pub process: Option<u32>,
    /// The helper of the agent that asks, which works by itself: what its agent does says nothing of it.
    pub helper: Option<String>,
    /// The prompt that its turn began with, by the ID that the agent CLI gives it.
    pub prompt: Option<String>,
    /// When it asked, by the clock that the hooks of a machine share, and the same each time that it asks again. What the
    /// agent did after it is told by this one.
    pub order: u64,
}

impl Asker {
    /// Whether both are said by the same agent, or by helpers of it.
    pub(crate) fn is_of_the_agent_of(&self, other: &Self) -> bool {
        self.session == other.session && self.start == other.start && self.process == other.process
    }

    /// Whether both are said in the same turn of the same agent, or of the same helper of it.
    pub(crate) fn speaks_as(&self, other: &Self) -> bool {
        self.standing == other.standing
            && self.is_of_the_agent_of(other)
            && self.helper == other.helper
            && self.prompt == other.prompt
    }
}

/// Whether somebody still waits for the answer to what they asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StillAsks {
    Asks,
    /// The same speaker did something after it asked that it cannot do while it waits for me.
    WentOn,
    /// I interrupted the same speaker, which did nothing between that and what it asked.
    Interrupted,
    /// The agent runs no more, or its session ended.
    Gone,
    /// It closes nothing.
    NotKnown,
}

/// What an agent cannot go on without me for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StandsStillOn {
    Question,
    Permission,
    /// It has to be logged in again.
    Login,
    /// It has mail that is worth a turn, and began none for it.
    Mail,
    /// Its agent CLI does not say.
    NotSaid,
}

/// That an agent, or a helper of it, waits for me in its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InTerminal {
    pub session: SessionId,
    /// What its session is called. A free one has no address.
    pub address: Option<SessionAddress>,
    pub helper: Option<String>,
    pub on: StandsStillOn,
    /// What it asks me to allow, when it says that.
    pub wants: Option<WantsToRun>,
    pub since: DateTime<Utc>,
}

/// The command that an agent wants to run, or the tool that it wants to use and on what, without the characters that show as
/// nothing. It is never kept. A command may hold a secret, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct WantsToRun(String);

impl WantsToRun {
    /// `None` when there is nothing to see in it.
    pub fn new(text: &str) -> Option<Self> {
        let text = several_lines(text);
        (!is_blank(&text)).then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WantsToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WantsToRun({} bytes)", self.0.len())
    }
}

/// Who stands still, as far as that could be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenInTerminals {
    pub all: Vec<InTerminal>,
    /// Of the agents of these it is not known. Whoever stood still there may do so still.
    pub not_read: BTreeSet<SessionId>,
    /// The sessions whose agent rests and of which the mail did not say whether it can be woken. One that could not be
    /// may be so still.
    pub mail_not_known: BTreeSet<SessionId>,
}

/// Why it is not known who stands still.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("what the agents do is not known: {reason}")]
pub struct AskersError {
    pub reason: String,
}

/// What is known of those who ask. Whoever hosts the questions fills it from the sessions.
pub trait Askers: Send + Sync + 'static {
    /// By what that speaker did since the [`order`](Asker::order) of `asker`, and never by what it does now: it may ask
    /// something else by then.
    ///
    /// One that [works on](Standing::WorksOn) is gone with its session, and not with its agent: the next one there may
    /// be the same conversation.
    fn still_asks(&self, asker: &Asker) -> impl Future<Output = StillAsks> + Send;

    /// What a question of the session at `address` refers to, as far as that is known now, without a look at a forge or at
    /// another machine.
    fn refs(
        &self,
        address: Option<&SessionAddress>,
    ) -> impl Future<Output = Vec<QuestionRef>> + Send;

    /// Every agent, and every helper of one, that waits for me now.
    fn in_terminals(&self) -> impl Future<Output = Result<SeenInTerminals, AskersError>> + Send;
}
