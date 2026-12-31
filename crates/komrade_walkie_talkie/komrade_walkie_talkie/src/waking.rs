//! Whether an agent whose turn is over is to begin one for its mail.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, SessionAddress, SessionId};

use crate::delivery::{AgentProcess, DeliveryError, DeliveryLimits};
use crate::walkie_talkie::AddressesAsOf;

/// Asks for an agent whose turn ended, by a process that waits for as long as the agent does nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitToWake {
    pub agent: AgentProcess,
    /// The one whose turn ended.
    pub conversation: String,
    /// When that process began, by a clock that every process of the machine reads and that nobody sets. It names the
    /// process.
    pub since: u64,
}

/// What whoever waits to wake an agent is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wake {
    /// The agent begins a turn now, and its next hook hands it the mail for `address`.
    Now {
        address: Address,
    },
    NotYet,
    /// Another one waits for the same agent, which began later.
    LetGo,
}

/// Whether a process is an agent that begins nothing by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rests {
    /// Its last turn came to its end, and it waits for nobody.
    Yes,
    /// It works or waits for me, or I stopped it or cleared its conversation. One that never had a turn does not rest
    /// either.
    No,
    ForAnother,
    NotKnown {
        reason: String,
    },
}

/// What is known without reading any mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownWake {
    /// This is the answer.
    Known(Result<Wake, DeliveryError>),
    /// Look, with addresses that are asked for after this.
    NotKnown { addresses: AddressesAsOf },
}

/// An agent that does nothing since its last turn came to its end, as the sessions say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resting {
    pub session: SessionId,
    pub address: SessionAddress,
    pub agent: AgentProcess,
    /// The one whose turn ended.
    pub conversation: String,
    pub since: DateTime<Utc>,
}

/// An agent that cannot be woken, for which nobody asks any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Silent {
    pub agent: Resting,
    pub since: DateTime<Utc>,
}

/// The agents that could not be woken for their mail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotWoken {
    /// Those for which mail waits that is worth a turn.
    pub all: Vec<Silent>,
    /// The sessions whose mail could not be read.
    pub not_known: BTreeSet<SessionId>,
}

/// Who waits last to wake the agent of one session, and how often each message woke it.
#[derive(Debug)]
pub(crate) struct Waiter {
    wait: WaitToWake,
    /// Who told the agent last to begin a turn, by its [`since`](WaitToWake::since), and when. None once it began.
    told: Option<(u64, DateTime<Utc>)>,
    /// When this asked last.
    asked: DateTime<Utc>,
    woke: BTreeMap<MessageId, usize>,
}

impl Waiter {
    pub(crate) fn new(wait: WaitToWake, now: DateTime<Utc>) -> Self {
        Self {
            wait,
            told: None,
            asked: now,
            woke: BTreeMap::new(),
        }
    }

    /// Whether `wait` is the last one that waits, after it was heard at `now`.
    pub(crate) fn is_last(&mut self, wait: &WaitToWake, now: DateTime<Utc>) -> bool {
        let is_same_agent = self.wait.agent == wait.agent;
        if is_same_agent && wait.since < self.wait.since {
            return false;
        }
        if !is_same_agent || self.wait.conversation != wait.conversation {
            self.woke.clear();
            self.told = None;
        }
        self.wait = wait.clone();
        self.asked = now;
        true
    }

    /// Whether `wait` is the one that waits last.
    pub(crate) fn is_of(&self, wait: &WaitToWake) -> bool {
        self.wait == *wait
    }

    /// When this asked last, if it does so for `agent`, and not for the conversation before.
    pub(crate) fn asked_for(&self, agent: &Resting) -> Option<DateTime<Utc>> {
        let is_its = self.wait.agent == agent.agent && self.wait.conversation == agent.conversation;
        is_its.then_some(self.asked)
    }

    /// The agent is in a turn.
    pub(crate) fn began(&mut self) {
        self.told = None;
    }

    /// Whether one of `messages`, which wake an agent, did so less often in this conversation than the `limits` say. An
    /// agent may leave its mail alone, and is not woken for that for ever.
    pub(crate) fn wakes(
        &mut self,
        messages: &BTreeSet<&MessageId>,
        limits: &DeliveryLimits,
        now: DateTime<Utc>,
    ) -> bool {
        self.woke.retain(|id, _| messages.contains(id));
        let woke = |id: &MessageId| self.woke.get(id).copied().unwrap_or_default();
        // The one of the turn before may have told it just now, as that turn ended. The same one did not hear its answer.
        let begins = self.told.is_some_and(|(by, at)| {
            by != self.wait.since && now.signed_duration_since(at) < limits.begins_within
        });
        if begins || !messages.iter().any(|id| woke(id) < limits.times) {
            return false;
        }
        self.told = Some((self.wait.since, now));
        for &id in messages {
            *self.woke.entry(id.clone()).or_default() += 1;
        }
        true
    }
}
