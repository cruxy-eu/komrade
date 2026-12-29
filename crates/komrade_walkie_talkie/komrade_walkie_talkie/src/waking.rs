//! Whether an agent whose turn is over is to begin one for its mail.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{Address, MessageId, SessionAddress, SessionId};

use crate::delivery::{AgentProcess, DeliveryLimits};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownWake {
    LetGo,
    /// Nothing is unread.
    Nothing,
    /// Look, with addresses that are asked for after this.
    NotKnown {
        addresses: AddressesAsOf,
    },
}

/// An agent that was told to begin a turn for its mail, and for which nobody waited since. It began none, or that turn
/// failed: only one that ends well begins another who waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotWoken {
    pub session: SessionId,
    pub address: SessionAddress,
    /// Who told it. Whether the agent still does nothing since is for the sessions to say.
    pub wait: WaitToWake,
    pub since: DateTime<Utc>,
}

/// Who waits last to wake the agent of one session, and how often each message woke it.
#[derive(Debug)]
pub(crate) struct Waiter {
    wait: WaitToWake,
    /// Who told the agent last to begin a turn, by its [`since`](WaitToWake::since), and when. None once it began.
    told: Option<(u64, DateTime<Utc>)>,
    left: Option<Left>,
    woke: BTreeMap<MessageId, usize>,
}

/// That the last one that waited told the agent to begin a turn, and waits no more.
#[derive(Debug)]
struct Left {
    address: SessionAddress,
    since: DateTime<Utc>,
    /// When a hook of the agent was heard last.
    heard: DateTime<Utc>,
}

impl Waiter {
    pub(crate) fn new(wait: WaitToWake) -> Self {
        Self {
            wait,
            told: None,
            left: None,
            woke: BTreeMap::new(),
        }
    }

    /// Whether `wait` is the last one that waits, after it was heard.
    pub(crate) fn is_last(&mut self, wait: &WaitToWake) -> bool {
        let is_same_agent = self.wait.agent == wait.agent;
        if is_same_agent && wait.since < self.wait.since {
            return false;
        }
        if !is_same_agent || self.wait.conversation != wait.conversation {
            self.woke.clear();
            self.told = None;
        }
        if self.wait != *wait {
            self.left = None;
        }
        self.wait = wait.clone();
        true
    }

    /// Whether `wait` is the one that waits last.
    pub(crate) fn is_of(&self, wait: &WaitToWake) -> bool {
        self.wait == *wait
    }

    /// Whoever waits is told at `now` that the agent at `address` begins a turn, and leaves.
    pub(crate) fn leaves(&mut self, address: SessionAddress, now: DateTime<Utc>) {
        self.left.get_or_insert(Left {
            address,
            since: now,
            heard: now,
        });
    }

    /// A hook of the agent was heard at `now`.
    pub(crate) fn hears(&mut self, now: DateTime<Utc>) {
        if let Some(left) = &mut self.left {
            left.heard = now;
        }
    }

    /// The agent of `session`, when nobody waits for it since it was told to begin a turn, and nothing was heard of it
    /// `for_so_long`.
    pub(crate) fn not_woken(
        &self,
        session: &SessionId,
        for_so_long: TimeDelta,
        now: DateTime<Utc>,
    ) -> Option<NotWoken> {
        let left = self.left.as_ref()?;
        (now.signed_duration_since(left.heard) >= for_so_long).then(|| NotWoken {
            session: session.clone(),
            address: left.address.clone(),
            wait: self.wait.clone(),
            since: left.since,
        })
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
