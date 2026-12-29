//! Whether an agent whose turn is over is to begin one for its mail.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{Address, MessageId};

use crate::delivery::AgentProcess;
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

/// Who waits last to wake the agent of one session, and how often each message woke it.
#[derive(Debug)]
pub(crate) struct Waiter {
    wait: WaitToWake,
    woke: BTreeMap<MessageId, usize>,
}

impl Waiter {
    pub(crate) fn new(wait: WaitToWake) -> Self {
        Self {
            wait,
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
        }
        self.wait = wait.clone();
        true
    }

    /// Whether `wait` is the one that waits last.
    pub(crate) fn is_of(&self, wait: &WaitToWake) -> bool {
        self.wait == *wait
    }

    /// Whether one of `messages`, which wake an agent, did so less than `times` in this conversation. An agent may leave
    /// its mail alone, and is not woken for that for ever.
    pub(crate) fn wakes(&mut self, messages: &BTreeSet<&MessageId>, times: usize) -> bool {
        self.woke.retain(|id, _| messages.contains(id));
        let woke = |id: &MessageId| self.woke.get(id).copied().unwrap_or_default();
        if !messages.iter().any(|id| woke(id) < times) {
            return false;
        }
        for &id in messages {
            *self.woke.entry(id.clone()).or_default() += 1;
        }
        true
    }
}
