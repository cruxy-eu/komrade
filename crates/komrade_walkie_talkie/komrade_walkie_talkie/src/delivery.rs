//! What an agent is handed without asking for it, as it works.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{Address, MessageId, SessionId};

use crate::message::Holder;
use crate::requests::{CheckError, HandedMessage};
use crate::waking::Rests;
use crate::walkie_talkie::AddressesAsOf;

/// One start of an agent in a session, by the process that says something for it.
///
/// Whatever an agent runs has the token of its session too, another agent among them, so the token alone does not say
/// that it is the agent who asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProcess {
    pub run: String,
    pub process: u32,
}

/// Whether a process is the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Speaks {
    ForTheAgent,
    /// It is one that the agent runs, or one of an earlier start.
    ForAnother,
    NotKnown {
        reason: String,
    },
}

/// Who is the agent of a session, which other features know.
pub trait Agents: Send + Sync {
    fn speaks(
        &self,
        session: &SessionId,
        agent: &AgentProcess,
    ) -> impl Future<Output = Speaks> + Send;

    /// Whether `agent`, when it is the one of `session`, does nothing now since a turn of `conversation` ended, and may be
    /// woken.
    fn rests(
        &self,
        session: &SessionId,
        agent: &AgentProcess,
        conversation: &str,
    ) -> impl Future<Output = Rests> + Send;

    /// Whether an agent runs in `session`.
    fn runs(&self, session: &SessionId) -> impl Future<Output = AgentRuns> + Send;
}

/// Whether an agent that komrade started runs in a session. One that I started by hand is unknown to komrade, and no mail
/// reaches it by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRuns {
    Yes,
    No,
    NotKnown { reason: String },
}

/// From a prompt to the end of what the agent does with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub conversation: String,
    pub prompt: String,
}

/// What an agent is at when it can be handed mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// I sent it a prompt, which it did not read yet.
    Prompt,
    /// Its tools are done, and it goes on with what they brought.
    ToolBoundary,
    /// It is done, and read what it was given before. It is told that mail waits, and goes on to read it.
    TurnEnd,
}

/// Whether an agent reads what a [`TakeDelivery`] is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Mail,
    /// It only says that the agent went on after what it was handed before: what its hook prints reaches nobody, or its
    /// turn was held already.
    Nothing,
}

/// Asks for the mail of the agent that says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeDelivery {
    pub agent: AgentProcess,
    pub turn: Turn,
    pub moment: Moment,
    pub takes: Takes,
    /// When this was, by a clock that every process of the machine reads and that nobody sets. It names the delivery.
    pub order: u64,
    /// How much text the agent takes at once.
    pub characters: usize,
}

/// Says that a delivery was printed for the agent, which does not say that it read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryPrinted {
    pub agent: AgentProcess,
    /// The [`order`](TakeDelivery::order) with which it was taken.
    pub taken: u64,
    pub order: u64,
}

/// What an agent is answered that takes its mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    Mail(HandedMail),
    /// Its turn would end, and goes on for this.
    Unread(Unread),
}

/// What is known for an agent that takes its mail, without reading any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownDelivery {
    /// This is the answer: a refusal, or nothing, when nothing is unread and nothing that the agent was given waits to be
    /// confirmed.
    Known(Result<Delivery, DeliveryError>),
    /// Look, with addresses that are asked for after this.
    NotKnown { addresses: AddressesAsOf },
}

/// Mail that an agent is handed, or none. It is unread until the agent is seen to go on with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandedMail {
    pub address: Address,
    pub messages: Vec<HandedMessage>,
    /// Those that were printed for it before, as often as one is, and that it was never seen to go on with. They wait for a
    /// check.
    pub given_before: Vec<MessageId>,
    /// Those that this build cannot read.
    pub unreadable: Vec<MessageId>,
    pub rest: Rest,
    /// Why the mail to its workspace is not among this.
    pub workspace_not_known: Option<String>,
}

/// Mail that waits for a check. The daemon may be unable to read some of it, which the check says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    /// Whose mail it is.
    pub address: Address,
    /// In the order in which they were kept.
    pub messages: Vec<UnreadMessage>,
}

/// It has no subject, which is what another agent wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadMessage {
    pub id: MessageId,
    /// What whoever wrote it was called then.
    pub from: Address,
}

impl Delivery {
    /// There is nothing for the agent at `address`.
    pub fn nothing(address: Address) -> Self {
        Self::Mail(HandedMail::nothing(address))
    }
}

impl HandedMail {
    pub(crate) fn nothing(address: Address) -> Self {
        Self {
            address,
            messages: Vec::new(),
            given_before: Vec::new(),
            unreadable: Vec::new(),
            rest: Rest::Nothing,
            workspace_not_known: None,
        }
    }
}

/// What is unread and in no delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    Nothing,
    /// The next delivery has it, or some of it.
    ComesNext {
        messages: usize,
    },
    /// The agent was given as much as one turn is. It is told so once in that turn.
    WaitsForACheck {
        messages: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeliveryError {
    #[error("only the agent of a session is handed its mail")]
    NotASession,
    #[error("this is not the agent of the session")]
    NotItsAgent,
    #[error("it is not known whether this is the agent of the session: {reason}")]
    AgentNotKnown { reason: String },
    #[error("{error}")]
    Mail { error: CheckError },
}

/// How much one agent is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryLimits {
    pub messages_in_a_turn: usize,
    /// It is looked at before each delivery, so the last one may go past it.
    pub characters_in_a_turn: usize,
    /// How often one message is printed for the agent in one conversation, and how often it keeps a turn from ending.
    pub times: usize,
    /// How long a delivery may be on its way. A prompt of mine makes none void that may be: the agent works then, and is
    /// about to read it.
    pub under_way: TimeDelta,
    /// How long an agent that was told to begin a turn has for that, before another one may tell it.
    pub begins_within: TimeDelta,
    /// Within how long whoever waits to wake an agent asks again.
    pub asks_within: TimeDelta,
}

impl Default for DeliveryLimits {
    fn default() -> Self {
        Self {
            messages_in_a_turn: 20,
            characters_in_a_turn: 27_000,
            times: 2,
            under_way: TimeDelta::seconds(2),
            begins_within: TimeDelta::seconds(10),
            // The hook gives up a question after 25 seconds, and pauses for a little more than five at most.
            asks_within: TimeDelta::seconds(35),
        }
    }
}

/// What the agent of one session was given, as far as that is not kept yet.
///
/// It is in memory alone: what a restart forgets was not read as far as anybody knows, and comes again.
#[derive(Debug)]
pub(crate) struct Given {
    agent: AgentProcess,
    turn: Turn,
    /// The order of the last hook that took something. One that began before it is late, and says nothing.
    last: u64,
    unconfirmed: Vec<Unconfirmed>,
    /// Whose mail it was given. Its session may read that of a workspace no more when it goes on with it.
    of: BTreeSet<Holder>,
    /// What the agent went on with, and is not kept as read yet. It is never given again.
    seen: BTreeSet<MessageId>,
    /// How often each message was printed in this conversation, as its hooks said. One that says nothing may have given up
    /// before the answer, and the agent never had the text: it rather comes once too often, as long as the turn has room.
    times: BTreeMap<MessageId, usize>,
    /// How often each kept a turn from ending in this conversation, for an agent that did not check its mail then.
    held_for: BTreeMap<MessageId, usize>,
    in_this_turn: InThisTurn,
}

#[derive(Debug)]
struct Unconfirmed {
    taken: u64,
    turn: Turn,
    at: DateTime<Utc>,
    /// The order of when its hook said that it printed it.
    printed: Option<u64>,
    messages: BTreeSet<MessageId>,
}

#[derive(Debug, Default)]
struct InThisTurn {
    messages: usize,
    characters: usize,
    /// The messages that were named without their text.
    named: BTreeSet<MessageId>,
    told_of_rest: bool,
    told_of_workspace: bool,
    was_held: bool,
}

/// What of the unread mail an agent is given now.
#[derive(Debug, Default)]
pub(crate) struct ToGive {
    pub(crate) messages: Vec<MessageId>,
    pub(crate) given_before: Vec<MessageId>,
    /// Those for which there is no room in this turn.
    pub(crate) waiting: usize,
}

impl Given {
    pub(crate) fn new(agent: AgentProcess, turn: Turn) -> Self {
        Self {
            agent,
            turn,
            last: 0,
            unconfirmed: Vec::new(),
            of: BTreeSet::new(),
            seen: BTreeSet::new(),
            times: BTreeMap::new(),
            held_for: BTreeMap::new(),
            in_this_turn: InThisTurn::default(),
        }
    }

    /// Whether `take` began before one that was heard already.
    pub(crate) fn is_late(&self, take: &TakeDelivery) -> bool {
        self.agent == take.agent && take.order <= self.last
    }

    /// Works out what `take` says of the deliveries before it.
    pub(crate) fn hear(
        &mut self,
        take: &TakeDelivery,
        limits: &DeliveryLimits,
        now: DateTime<Utc>,
    ) {
        if self.agent != take.agent || self.turn.conversation != take.turn.conversation {
            self.unconfirmed.clear();
            self.times.clear();
            self.held_for.clear();
        }
        self.agent = take.agent.clone();
        self.last = take.order;
        if self.turn != take.turn {
            self.turn = take.turn.clone();
            self.in_this_turn = InThisTurn::default();
        }
        let goes_on = match take.moment {
            Moment::ToolBoundary | Moment::TurnEnd => true,
            // I may have stopped it before it read anything.
            Moment::Prompt => false,
        };
        for delivery in std::mem::take(&mut self.unconfirmed) {
            let is_read = goes_on
                && delivery.turn == take.turn
                && delivery.printed.is_some_and(|it| it < take.order);
            let is_open = delivery.printed.is_some() && delivery.turn == take.turn;
            if is_read {
                self.seen.extend(delivery.messages);
            } else if is_open || now - delivery.at < limits.under_way {
                self.unconfirmed.push(delivery);
            }
        }
    }

    pub(crate) fn printed(&mut self, printed: &DeliveryPrinted) {
        if self.agent != printed.agent {
            return;
        }
        let delivery = self.unconfirmed.iter_mut();
        for delivery in delivery.filter(|it| it.taken == printed.taken && it.printed.is_none()) {
            delivery.printed = Some(printed.order);
            for id in &delivery.messages {
                *self.times.entry(id.clone()).or_default() += 1;
            }
        }
    }

    /// Lets go of what is not `unread` any more: the agent checked its mail itself.
    pub(crate) fn keep_unread(&mut self, unread: &BTreeSet<&MessageId>) {
        self.seen.retain(|it| unread.contains(it));
        self.times.retain(|it, _| unread.contains(it));
        self.held_for.retain(|it, _| unread.contains(it));
        for delivery in &mut self.unconfirmed {
            delivery.messages.retain(|it| unread.contains(it));
        }
        self.unconfirmed.retain(|it| !it.messages.is_empty());
        if unread.is_empty() {
            self.in_this_turn.told_of_rest = false;
        }
    }

    pub(crate) fn seen(&self) -> &BTreeSet<MessageId> {
        &self.seen
    }

    /// `read` is kept as read now.
    pub(crate) fn kept(&mut self, read: &[MessageId]) {
        for id in read {
            self.seen.remove(id);
            self.times.remove(id);
            self.held_for.remove(id);
        }
    }

    /// Whether its agent has `message` in front of it, as far as is known: it was printed.
    pub(crate) fn was_printed(&self, message: &MessageId) -> bool {
        let mut printed = self.unconfirmed.iter().filter(|it| it.printed.is_some());
        self.seen.contains(message) || printed.any(|it| it.messages.contains(message))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.seen.is_empty() && self.unconfirmed.is_empty()
    }

    /// Whose mail its agent has, or may have, that its session reads no more: it `reads` these alone.
    pub(crate) fn left(&self, reads: &[Holder]) -> Vec<Holder> {
        if self.is_empty() {
            return Vec::new();
        }
        let left = self.of.iter().filter(|it| !reads.contains(it));
        left.cloned().collect()
    }

    /// Whether its agent has `message`, or may have it.
    fn is_given(&self, message: &MessageId) -> bool {
        let mut given = self.unconfirmed.iter();
        self.seen.contains(message) || given.any(|it| it.messages.contains(message))
    }

    /// What of `unread` keeps the turn of the agent at `address` from ending, once in a turn. It names all that waits, and
    /// is there only while a message is in it that did not do so too often yet: an agent may leave its mail alone.
    ///
    /// No delivery is on its way at the end of a turn, so one that nobody said was printed did not reach the agent.
    pub(crate) fn hold(
        &mut self,
        address: &Address,
        unread: &[(&MessageId, &Address)],
        limits: &DeliveryLimits,
    ) -> Option<Unread> {
        let waits = unread.iter().filter(|(id, _)| !self.was_printed(id));
        let waits: Vec<_> = waits.copied().collect();
        let held_for = |id: &MessageId| self.held_for.get(id).copied().unwrap_or_default();
        let is_new = waits.iter().any(|(id, _)| held_for(id) < limits.times);
        if !is_new || std::mem::replace(&mut self.in_this_turn.was_held, true) {
            return None;
        }
        for &(id, _) in &waits {
            *self.held_for.entry(id.clone()).or_default() += 1;
        }
        let messages = waits.into_iter().map(|(id, from)| UnreadMessage {
            id: id.clone(),
            from: from.clone(),
        });
        Some(Unread {
            address: address.clone(),
            messages: messages.collect(),
        })
    }

    pub(crate) fn to_give(&self, unread: &[&MessageId], limits: &DeliveryLimits) -> ToGive {
        let mut give = ToGive::default();
        let turn = &self.in_this_turn;
        let room = match turn.characters < limits.characters_in_a_turn {
            true => limits.messages_in_a_turn.saturating_sub(turn.messages),
            false => 0,
        };
        for &id in unread {
            if self.is_given(id) || turn.named.contains(id) {
                continue;
            }
            if self.times.get(id).is_some_and(|it| *it >= limits.times) {
                give.given_before.push(id.clone());
            } else if give.messages.len() < room {
                give.messages.push(id.clone());
            } else {
                give.waiting += 1;
            }
        }
        give
    }

    /// Remembers that `delivery` from the mail `of` these, of so many `characters`, answers `take`, and leaves out what the
    /// agent was told before.
    pub(crate) fn give(
        &mut self,
        take: &TakeDelivery,
        of: &[Holder],
        delivery: &mut HandedMail,
        characters: usize,
        now: DateTime<Utc>,
    ) {
        let messages = delivery.messages.iter().map(|it| it.message.id.clone());
        let messages: BTreeSet<_> = messages.collect();
        let turn = &mut self.in_this_turn;
        turn.messages += messages.len();
        turn.characters += characters;
        let named = delivery.given_before.iter().chain(&delivery.unreadable);
        turn.named.extend(named.cloned());
        if let Rest::WaitsForACheck { .. } = delivery.rest
            && std::mem::replace(&mut turn.told_of_rest, true)
        {
            delivery.rest = Rest::Nothing;
        }
        if delivery.workspace_not_known.is_some()
            && std::mem::replace(&mut turn.told_of_workspace, true)
        {
            delivery.workspace_not_known = None;
        }
        if !messages.is_empty() {
            if self.is_empty() {
                self.of.clear();
            }
            self.of.extend(of.iter().cloned());
            self.unconfirmed.push(Unconfirmed {
                taken: take.order,
                turn: take.turn.clone(),
                at: now,
                printed: None,
                messages,
            });
        }
    }
}
