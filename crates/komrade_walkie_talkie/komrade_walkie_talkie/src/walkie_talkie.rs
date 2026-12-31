//! The mail of a daemon as a state machine.

mod checking;
mod delivering;
mod hearing;
mod listing;
mod marking;
mod my_mail;
mod sending;
mod waiting;
mod waking;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{
    Address, MailMark, MessageId, RequestId, SafehouseId, SessionAddress, SessionId,
};

use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{
    Among, InList, KeptReplies, ListFilter, MailBook, MailChanges, MailOf, MailStoreError,
    ScopePage, Since,
};
use crate::delivery::{Delivery, DeliveryError, DeliveryLimits, Given, ToGive};
use crate::events::{Moved, WalkieTalkieEvent};
use crate::mailbox::Mailbox;
use crate::message::{Holder, Message, OpenToReply, Reader, Safehouse, Writer};
use crate::requests::{
    Actor, Answer, CheckError, CheckedMail, HearError, ListError, MarkError, MessageReference,
    MyMailError, ReadError, Reference, Request, SendError, Sent,
};
use crate::scope::{Filed, Scope};
use crate::waking::{NotWoken, Resting, Rests, WaitToWake, Waiter, Wake};
use checking::{Checking, Handing, Mailboxes, begin_check, begin_look, looked, looked_for_replies};
pub use delivering::AddressesAsOf;
use delivering::{Delivering, Leaves, begin_delivery};
use hearing::Hearing;
use listing::{Listing, Unread, begin_read, listed, read};
use marking::{Marking, begin_mark, mark, marked};
use my_mail::{MyMailbox, begin_mine, my_mail};
use sending::{
    Replying, Sending, Unsent, Writes, begin_send, refused, reply_to, send_new, sent_before, writer,
};
use waiting::LookedAt;
pub use waiting::WhoLooks;
use waking::{Sleeps, Waking, Weighing, begin_waking, begin_who_is_not_woken};

/// How much there may be of what. I am held by none of the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailConfig {
    /// The characters of one check at most, with those of komrade around each message.
    pub check_characters: usize,
    /// How many of the messages that cannot be read one check names. It counts the others.
    pub unreadable_named: usize,
    /// The characters of a body in a check, as it is printed, of which only the beginning is there when it has more.
    pub body_characters: usize,
    pub messages_in_a_safehouse: usize,
    /// Mine takes more: nobody but me makes room in it.
    pub unread_in_a_mailbox: usize,
    /// How many messages a session sends in [`sends_within`](Self::sends_within).
    pub sends: usize,
    pub sends_within: TimeDelta,
    /// How many safehouses one list has.
    pub listed: usize,
    /// How many of my safehouses in which nothing is unread are in my mail, the newest ones.
    pub newest_of_mine: usize,
    /// How many messages a listener is told at once at most.
    pub heard: usize,
    /// How long the bodies of those are together, but for the first one.
    pub heard_bytes: usize,
    /// The characters of the last message in a safehouse that a list of mine has.
    pub last_characters: usize,
    pub delivery: DeliveryLimits,
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            // An agent CLI keeps about 30,000 characters of what a command prints.
            check_characters: 24_000,
            unreadable_named: 10,
            body_characters: 8_000,
            messages_in_a_safehouse: 200,
            unread_in_a_mailbox: 500,
            sends: 60,
            sends_within: TimeDelta::minutes(10),
            listed: 200,
            newest_of_mine: 50,
            heard: 100,
            heard_bytes: 1024 * 1024,
            last_characters: 200,
            delivery: DeliveryLimits::default(),
        }
    }
}

/// Names a request until it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Asked {
        ticket: Ticket,
        actor: Actor,
        /// The addresses as they are at this moment.
        addresses: Result<AddressBook, AddressesError>,
        request: Box<Request>,
    },
    /// What [`Output::Load`] asked for.
    Loaded {
        ticket: Ticket,
        loaded: Result<Loaded, MailStoreError>,
    },
    /// How [`Output::Save`] went.
    Saved {
        ticket: Ticket,
        saved: Result<(), MailStoreError>,
    },
    /// Whoever asked with `ticket` left, and nobody hears the answer.
    ///
    /// A [`Request::Wake`] is answered with [`Wake::NotYet`] then, and counts for nothing: the agent does not hear of it. A
    /// [`Request::WhoIsNotWoken`] is answered with nobody. Every other one is carried out all the same.
    AskerLeft { ticket: Ticket },
    /// The agent of `session` takes its mail. Answered with [`Answer::KnownDelivery`].
    ///
    /// It reads and keeps no mail, so it does not wait for a request that does.
    TakesDelivery {
        ticket: Ticket,
        session: SessionId,
        address: Option<SessionAddress>,
    },
    /// Somebody waits to wake the agent of `session`, which `rests` or not. Answered with [`Answer::KnownWake`].
    ///
    /// It reads and keeps no mail, so it does not wait for a request that does.
    WaitsToWake {
        ticket: Ticket,
        session: SessionId,
        wait: WaitToWake,
        rests: Rests,
    },
    /// Which of the `resting` agents cannot be woken, asked of a daemon that is `up_for` so long, by a clock that stands
    /// still while the machine sleeps. Answered with [`Answer::CannotBeWoken`], and as soon as
    /// [`WaitsToWake`](Self::WaitsToWake) is.
    ///
    /// The answer is remembered: [`WalkieTalkieEvent::AgentWentOn`] is told of those in it alone.
    WhoCannotBeWoken {
        ticket: Ticket,
        resting: Vec<Resting>,
        up_for: TimeDelta,
    },
    /// The agent of `session` may do something else than before.
    AgentChanged { session: SessionId },
    /// Who reads the mail of whom may be another one.
    AddressesChanged,
    /// Its record is gone. What is only remembered of it goes, and the addresses changed.
    SessionEnded { session: SessionId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Read this. [`Input::Loaded`] brings it.
    Load {
        ticket: Ticket,
        wanted: Wanted,
    },
    /// Keep this, whole or not at all. [`Input::Saved`] says how it went.
    Save {
        ticket: Ticket,
        changes: Box<MailChanges>,
    },
    Answer {
        ticket: Ticket,
        answer: Answer,
    },
    Event(WalkieTalkieEvent),
    /// A message was kept at `position`. Whoever follows a scope that holds it has something to read.
    Filed {
        position: u64,
        filed: Box<Filed>,
    },
    /// Those of `who` that wait look again, and nobody else has to: for mail, or to wake an agent. A message that they
    /// look for may be there although its save failed.
    LookAgain {
        who: WhoLooks,
    },
    /// What [`Request::Mine`] is answered may be another one now.
    MyMailChanged,
}

/// What a request needs to know of the mail that is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// What was sent with a request before. Answered with [`Loaded::SentBefore`].
    SentBefore { by: Writer, request: RequestId },
    /// Answered with [`Loaded::ToSend`].
    ToSend {
        /// Whose mailbox.
        to: Holder,
        within: Option<SafehouseId>,
        /// The one who sends.
        reader: Reader,
    },
    /// Answered with [`Loaded::Mailbox`].
    Mailbox { holder: Holder },
    /// The mailbox of everybody whose mail this is. Answered with [`Loaded::Mailboxes`].
    Mailboxes { of: MailOf },
    /// Answered with [`Loaded::Messages`], in this order.
    Messages { ids: Vec<MessageId> },
    /// Answered with [`Loaded::Safehouses`].
    Safehouses { filter: ListFilter },
    /// Answered with [`Loaded::Replies`].
    Replies { to: MessageId },
    /// The message, as far as it is there for `reader`: that of somebody else is not, also when it cannot be read. Answered
    /// with [`Loaded::OpenToReply`].
    OpenToReply {
        named: MessageReference,
        reader: Reader,
    },
    /// The safehouse, or that of the message, as far as it is there for `reader`: one of somebody else is not, also when
    /// it cannot be read. Answered with [`Loaded::Safehouse`].
    Safehouse { named: Reference, reader: Reader },
    /// Answered with [`Loaded::Page`].
    Page {
        scope: Scope,
        since: Since,
        most: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    SentBefore(Option<Box<Message>>),
    ToSend(Box<ToSend>),
    Mailbox(Mailbox),
    /// One for each holder, in the order of the holders: that of a session is before those of workspaces.
    Mailboxes(Vec<LoadedMailbox>),
    Messages(Vec<LoadedMessage>),
    Safehouses(Vec<InList>),
    OpenToReply(Option<Box<OpenToReply>>),
    Safehouse(Option<Box<Safehouse>>),
    /// None when that message is not there.
    Replies(Option<KeptReplies>),
    Page(ScopePage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSend {
    pub book: Option<MailBook>,
    /// The one of whoever it goes to.
    pub mailbox: Mailbox,
    pub within: Option<Safehouse>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadedMailbox {
    Read(Mailbox),
    /// It is nothing that this build reads.
    Unreadable {
        holder: Holder,
        reason: String,
    },
}

impl LoadedMailbox {
    fn holder(&self) -> &Holder {
        match self {
            Self::Read(mailbox) => mailbox.holder(),
            Self::Unreadable { holder, .. } => holder,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadedMessage {
    Read(Box<Message>),
    /// It is not there, or it is nothing that this build reads.
    Unreadable {
        id: MessageId,
    },
}

/// The mail of one daemon: `handle` takes what happened and says what to do.
///
/// It reads what one request needs and holds no mail. It carries out one request at a time, so of two that check the
/// same mailbox at once the second finds nothing.
#[derive(Debug)]
pub struct WalkieTalkie {
    config: MailConfig,
    /// The mark of the first message, when none was kept yet.
    fresh: MailMark,
    /// When each session sent its last messages.
    sends: BTreeMap<SessionId, VecDeque<DateTime<Utc>>>,
    /// What the agent of each session was given and is not known to have read.
    given: BTreeMap<SessionId, Given>,
    /// Who waits last to wake the agent of each session.
    waiters: BTreeMap<SessionId, Waiter>,
    /// When a hook of the agent of each session was heard last.
    heard: BTreeMap<SessionId, DateTime<Utc>>,
    /// The agents that could not be woken when that was asked last, each with since when.
    cannot_be_woken: BTreeMap<SessionId, DateTime<Utc>>,
    sleeps: Sleeps,
    /// The sessions for whom nothing is unread, each with whose mail it reads.
    nothing_for: BTreeMap<SessionId, BTreeSet<Holder>>,
    looked_at: BTreeMap<SessionId, LookedAt>,
    addresses: AddressesAsOf,
    waiting: VecDeque<Asked>,
    doing: Option<(Ticket, Box<Stage>)>,
}

#[derive(Debug)]
struct Asked {
    ticket: Ticket,
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    request: Request,
}

/// What the request that is carried out waits for.
#[derive(Debug)]
enum Stage {
    /// Whether it was sent before is looked at first: nothing that fails later may say that nothing was sent.
    BeforeSending(Unsent),
    /// Whose message it is that is replied to.
    ToReply(Replying),
    ToSend(Sending),
    KeepSent {
        request: RequestId,
        sent: Sent,
        moved: Moved,
        position: u64,
        filed: Box<Filed>,
        by: Writer,
        mine: Mine,
    },
    ToCheck(Checking),
    ToHandOverReplies {
        message: MessageId,
        checking: Checking,
        mailboxes: Mailboxes,
    },
    ToLook {
        by: Writer,
    },
    ToWeigh(Weighing),
    ToLookForReplies {
        message: MessageId,
        by: Writer,
    },
    ToHandOver {
        checking: Checking,
        mailboxes: Mailboxes,
        handing: Handing,
    },
    KeepRead {
        checking: Checking,
        checked: CheckedMail,
        /// Those that were unread: a reply may have been read before.
        first: BTreeSet<MessageId>,
    },
    ToDeliver(Delivering),
    ToWake(Waking),
    ToDeliverMessages {
        delivering: Delivering,
        mailboxes: Mailboxes,
        give: ToGive,
    },
    KeepDelivered {
        delivering: Delivering,
        delivery: Delivery,
        read: Vec<MessageId>,
        leaves: Leaves,
    },
    ToList(Listing),
    List {
        listing: Listing,
        unread: Unread,
        among: Among,
    },
    ToRead {
        named: Reference,
        reader: Reader,
        /// Why more may be there for the one who reads.
        not_known: Option<String>,
    },
    ToHear(Hearing),
    ToMark(Marking),
    KeepMarked {
        me: Address,
        read: Vec<MessageId>,
    },
    ToMine {
        addresses: AddressBook,
    },
    MineUnread {
        mine: MyMailbox,
    },
    MineNewest {
        mine: MyMailbox,
        unread: Vec<InList>,
    },
}

/// Whether a request changed what my mail is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mine {
    Changed,
    Untouched,
}

/// How a request goes on.
enum Step {
    Load(Box<Stage>, Wanted),
    Save(Box<Stage>, Box<MailChanges>),
    /// With what is said before the answer.
    Done(Answer, Vec<Output>),
}

impl Step {
    fn done(answer: Answer) -> Self {
        Self::Done(answer, Vec::new())
    }
}

/// Why it is not known as whom somebody asks.
enum NoSender {
    NoAddress,
    AddressesNotKnown { reason: String },
}

impl WalkieTalkie {
    /// A daemon whose first message ever gets the mark `fresh`.
    pub fn new(config: MailConfig, fresh: MailMark) -> Self {
        Self {
            config,
            fresh,
            sends: BTreeMap::new(),
            given: BTreeMap::new(),
            waiters: BTreeMap::new(),
            heard: BTreeMap::new(),
            cannot_be_woken: BTreeMap::new(),
            sleeps: Sleeps::default(),
            nothing_for: BTreeMap::new(),
            looked_at: BTreeMap::new(),
            addresses: AddressesAsOf::default(),
            waiting: VecDeque::new(),
            doing: None,
        }
    }

    pub fn handle(&mut self, input: Input, now: DateTime<Utc>) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::Asked {
                ticket,
                actor,
                addresses,
                request,
            } => self.waiting.push_back(Asked {
                ticket,
                actor,
                addresses,
                request: *request,
            }),
            Input::Loaded { ticket, loaded } => {
                if let Some(stage) = self.stage_of(ticket) {
                    let step = match loaded {
                        Ok(loaded) => self.loaded(stage, loaded, now),
                        Err(error) => Step::done(stage.failed(&error)),
                    };
                    self.take(ticket, step, &mut outputs);
                }
            }
            Input::Saved { ticket, saved } => {
                if let Some(stage) = self.stage_of(ticket) {
                    let step = self.saved(stage, saved, now);
                    self.take(ticket, step, &mut outputs);
                }
            }
            Input::AskerLeft { ticket } => self.asker_left(ticket, &mut outputs),
            Input::TakesDelivery {
                ticket,
                session,
                address,
            } => {
                let answer = Answer::KnownDelivery(self.takes_delivery(&session, address));
                outputs.push(Output::Answer { ticket, answer });
            }
            Input::WaitsToWake {
                ticket,
                session,
                wait,
                rests,
            } => {
                let known = self.waits_to_wake(&session, &wait, rests, now);
                let answer = Answer::KnownWake(known);
                outputs.push(Output::Answer { ticket, answer });
            }
            Input::WhoCannotBeWoken {
                ticket,
                resting,
                up_for,
            } => {
                let answer = Answer::CannotBeWoken(self.cannot_be_woken(resting, up_for, now));
                outputs.push(Output::Answer { ticket, answer });
            }
            Input::AgentChanged { session } => outputs.push(Output::LookAgain {
                who: WhoLooks::These(vec![Writer::Session { id: session }]),
            }),
            Input::SessionEnded { session } => {
                self.given.remove(&session);
                self.waiters.remove(&session);
                self.heard.remove(&session);
                self.cannot_be_woken.remove(&session);
                self.sends.remove(&session);
                outputs.extend(self.other_addresses());
            }
            Input::AddressesChanged => outputs.extend(self.other_addresses()),
        }
        while self.doing.is_none()
            && let Some(asked) = self.waiting.pop_front()
        {
            let ticket = asked.ticket;
            let step = self.begin(asked, now, &mut outputs);
            self.take(ticket, step, &mut outputs);
        }
        outputs
    }

    fn asker_left(&mut self, ticket: Ticket, outputs: &mut Vec<Output>) {
        let woken = || Answer::Woken(Ok(Wake::NotYet));
        let nobody = || Answer::NotWoken(NotWoken::default());
        let mut asked = self.waiting.iter().enumerate();
        let waited = asked.find_map(|(at, it)| match it.request {
            Request::Wake { .. } if it.ticket == ticket => Some((at, woken())),
            Request::WhoIsNotWoken { .. } if it.ticket == ticket => Some((at, nobody())),
            _ => None,
        });
        let looking = self.doing.take_if(|(doing, stage)| {
            *doing == ticket && matches!(**stage, Stage::ToWake(_) | Stage::ToWeigh(_))
        });
        let answer = match (waited, looking.map(|(_, stage)| *stage)) {
            (Some((at, answer)), _) => {
                self.waiting.remove(at);
                Some(answer)
            }
            (None, Some(Stage::ToWeigh(_))) => Some(nobody()),
            (None, Some(_)) => Some(woken()),
            (None, None) => None,
        };
        outputs.extend(answer.map(|answer| Output::Answer { ticket, answer }));
    }

    /// What the request of `ticket` waits for, when it is the one that is carried out.
    fn stage_of(&mut self, ticket: Ticket) -> Option<Stage> {
        let doing = self.doing.take_if(|(doing, _)| *doing == ticket);
        doing.map(|(_, stage)| *stage)
    }

    fn take(&mut self, ticket: Ticket, step: Step, outputs: &mut Vec<Output>) {
        match step {
            Step::Load(stage, wanted) => {
                self.doing = Some((ticket, stage));
                outputs.push(Output::Load { ticket, wanted });
            }
            Step::Save(stage, changes) => {
                // Before it is known how that goes: what is said to have failed may be kept all the same.
                self.forget_nothing_for(&changes.mailboxes);
                self.doing = Some((ticket, stage));
                outputs.push(Output::Save { ticket, changes });
            }
            Step::Done(answer, said) => {
                outputs.extend(said);
                outputs.push(Output::Answer { ticket, answer });
            }
        }
    }

    fn begin(&mut self, asked: Asked, now: DateTime<Utc>, outputs: &mut Vec<Output>) -> Step {
        let Asked {
            actor,
            addresses,
            request,
            ..
        } = asked;
        match request {
            Request::Send(message) => begin_send(Unsent {
                writes: Writes::Message(*message),
                actor,
                addresses,
            }),
            Request::Reply(reply) => begin_send(Unsent {
                writes: Writes::Reply(*reply),
                actor,
                addresses,
            }),
            Request::Check(check) => begin_check(actor, addresses, check),
            Request::LookFor(sought) => {
                self.looks_at(&actor, &addresses);
                let nothing_for = match &actor {
                    Actor::Me => None,
                    Actor::Session { id, .. } => self.nothing_for.get(id),
                };
                begin_look(actor, addresses, sought, nothing_for)
            }
            Request::Take {
                take,
                speaks,
                addresses: as_of,
            } => {
                outputs.extend(self.hears(&actor, &take, &speaks, now));
                // Whoever waits to wake this agent does not look itself when this finds nothing.
                self.looks_at(&actor, &addresses);
                begin_delivery(actor, addresses, take, speaks, as_of, &self.given)
            }
            Request::Printed(printed) => self.printed(&actor, &printed),
            Request::Wake {
                wait,
                addresses: as_of,
            } => {
                self.looks_at(&actor, &addresses);
                begin_waking(actor, addresses, wait, as_of)
            }
            Request::WhoIsNotWoken { silent } => begin_who_is_not_woken(silent, &addresses),
            Request::List(list) => self.begin_list(actor, addresses, list),
            Request::Read(named) => begin_read(actor, addresses, named),
            Request::Hear(hear) => self.begin_hear(actor, addresses, hear),
            Request::Mark(mark) => begin_mark(&actor, &addresses, mark),
            Request::Mine => begin_mine(addresses),
        }
    }

    fn loaded(&mut self, stage: Stage, loaded: Loaded, now: DateTime<Utc>) -> Step {
        match (stage, loaded) {
            (Stage::BeforeSending(unsent), Loaded::SentBefore(before)) => match before {
                Some(before) => Step::done(Answer::Sent(sent_before(&before, &unsent))),
                None => send_new(unsent).unwrap_or_else(refused),
            },
            (Stage::ToReply(replying), Loaded::OpenToReply(message)) => {
                reply_to(replying, message).unwrap_or_else(refused)
            }
            (Stage::ToSend(sending), Loaded::ToSend(found)) => {
                let step = self.send(sending, *found, now);
                step.unwrap_or_else(refused)
            }
            (Stage::ToCheck(mut checking), Loaded::Mailboxes(mailboxes)) => {
                match checking.take(mailboxes) {
                    Ok(mailboxes) => self.hand_over(checking, mailboxes),
                    Err(error) => Step::done(Answer::Checked(Err(error))),
                }
            }
            (
                Stage::ToHandOverReplies {
                    message,
                    checking,
                    mailboxes,
                },
                Loaded::Replies(replies),
            ) => self.hand_over_replies(message, checking, mailboxes, replies),
            (Stage::ToDeliver(delivering), Loaded::Mailboxes(mailboxes)) => {
                self.deliver(delivering, mailboxes, now)
            }
            (
                Stage::ToDeliverMessages {
                    delivering,
                    mailboxes,
                    give,
                },
                Loaded::Messages(messages),
            ) => self.delivered(delivering, mailboxes, give, messages, now),
            (Stage::ToWake(waking), Loaded::Mailboxes(mailboxes)) => {
                self.wake(waking, mailboxes, now)
            }
            (Stage::ToWeigh(weighing), Loaded::Mailboxes(mailboxes)) => {
                Step::done(Answer::NotWoken(self.weighed(weighing, &mailboxes)))
            }
            (Stage::ToLook { by }, Loaded::Mailboxes(mailboxes)) => {
                let given = match &by {
                    Writer::Me => None,
                    Writer::Session { id } => self.given.get(id),
                };
                Step::done(Answer::LookedFor(looked(&by, &mailboxes, given)))
            }
            (Stage::ToLookForReplies { message, by }, Loaded::Replies(replies)) => {
                let looked = looked_for_replies(message, &by, replies);
                Step::done(Answer::LookedFor(looked))
            }
            (
                Stage::ToHandOver {
                    checking,
                    mailboxes,
                    handing,
                },
                Loaded::Messages(messages),
            ) => self.handed_over(checking, mailboxes, handing, messages),
            (Stage::ToList(mut listing), Loaded::Mailboxes(mailboxes)) => {
                match listing.take(mailboxes) {
                    Ok(mailboxes) => self.list(listing, &mailboxes),
                    Err(error) => Step::done(Answer::Listed(Err(error))),
                }
            }
            (
                Stage::List {
                    listing,
                    unread,
                    among,
                },
                Loaded::Safehouses(safehouses),
            ) => Step::done(Answer::Listed(listed(listing, &unread, &among, safehouses))),
            (
                Stage::ToRead {
                    named,
                    reader,
                    not_known,
                },
                Loaded::Safehouse(safehouse),
            ) => {
                let read = read(&named, &reader, safehouse);
                Step::done(Answer::Read(read.map_err(|error| match not_known {
                    Some(reason) => ReadError::AddressesNotKnown { reason },
                    None => error,
                })))
            }
            (Stage::ToHear(hearing), Loaded::Page(page)) => {
                Step::done(Answer::Heard(self.heard(hearing, page)))
            }
            (Stage::ToMark(marking), Loaded::Mailbox(mailbox)) => mark(marking, mailbox),
            (Stage::ToMine { addresses }, Loaded::Mailbox(mailbox)) => {
                self.mine_unread(MyMailbox { addresses, mailbox })
            }
            (Stage::MineUnread { mine }, Loaded::Safehouses(unread)) => {
                self.mine_newest(mine, unread)
            }
            (Stage::MineNewest { mine, unread }, Loaded::Safehouses(newest)) => {
                let mine = my_mail(mine, unread, newest);
                Step::done(Answer::Mine(Ok(mine)))
            }
            (stage, _) => Step::done(stage.failed(&MailStoreError::Unavailable {
                reason: "something else was read than what was asked for".to_owned(),
            })),
        }
    }

    fn saved(
        &mut self,
        stage: Stage,
        saved: Result<(), MailStoreError>,
        now: DateTime<Utc>,
    ) -> Step {
        let mine = stage.mine();
        let look_again = if let Stage::KeepSent { filed, .. } = &stage {
            let [_, to] = &filed.ends;
            let who = WhoLooks::These(self.who_reads(to));
            Some(Output::LookAgain { who })
        } else {
            None
        };
        let step = match (stage, saved) {
            (
                Stage::KeepSent {
                    sent,
                    moved,
                    position,
                    filed,
                    by,
                    ..
                },
                Ok(()),
            ) => {
                if let Writer::Session { id } = by {
                    self.sends.entry(id).or_default().push_back(now);
                }
                let said = vec![
                    Output::Event(WalkieTalkieEvent::MessageSent(moved.clone())),
                    Output::Event(WalkieTalkieEvent::MessageArrived(moved)),
                    Output::Filed { position, filed },
                ];
                Step::Done(Answer::Sent(Ok(sent)), said)
            }
            (
                Stage::KeepRead {
                    checking,
                    checked,
                    first,
                },
                Ok(()),
            ) => {
                let session = match &checking.by {
                    Writer::Me => None,
                    Writer::Session { id } => Some(id),
                };
                let events = checked.messages.iter();
                let events = events.filter(|handed| first.contains(&handed.message.id));
                let events = events.map(|handed| {
                    Output::Event(WalkieTalkieEvent::MessageHandedOver {
                        message: handed.message.id.clone(),
                        to: checked.address.clone(),
                        session: session.cloned(),
                        at: now,
                    })
                });
                let said = events.collect();
                Step::Done(Answer::Checked(Ok(checked)), said)
            }
            (
                Stage::KeepDelivered {
                    delivering,
                    delivery,
                    read,
                    leaves,
                },
                Ok(()),
            ) => self.kept_delivered(&delivering, delivery, read, leaves, now),
            (Stage::KeepMarked { me, read }, Ok(())) => marked(&me, read, now),
            // What the agent read is not given again, and is tried to be kept with its next delivery.
            (Stage::KeepDelivered { delivery, .. }, Err(_)) => {
                Step::done(Answer::Delivered(Ok(delivery)))
            }
            // The mail was read all the same, and it comes again.
            (Stage::KeepRead { checked, .. }, Err(error)) => {
                let checked = CheckedMail {
                    not_marked: Some(error.to_string()),
                    ..checked
                };
                Step::done(Answer::Checked(Ok(checked)))
            }
            (stage, Err(error)) => Step::done(stage.failed(&error)),
            (stage, Ok(())) => Step::done(stage.failed(&MailStoreError::Unavailable {
                reason: "something was kept that nobody asked to keep".to_owned(),
            })),
        };
        match step {
            // Also when the save failed: it may have been kept all the same, and the next try then finds nothing to change.
            Step::Done(answer, mut said) => {
                said.extend(look_again);
                if mine == Mine::Changed {
                    said.push(Output::MyMailChanged);
                }
                Step::Done(answer, said)
            }
            step => step,
        }
    }
}

impl Stage {
    /// Whether what it has kept changes what my mail is.
    fn mine(&self) -> Mine {
        match self {
            Self::KeepSent { mine, .. } => *mine,
            Self::KeepRead { checking, .. } if checking.by == Writer::Me => Mine::Changed,
            Self::KeepMarked { .. } => Mine::Changed,
            Self::KeepRead { .. } | Self::KeepDelivered { .. } => Mine::Untouched,
            // These save nothing.
            Self::BeforeSending(_)
            | Self::ToReply(_)
            | Self::ToSend(_)
            | Self::ToCheck(_)
            | Self::ToHandOverReplies { .. }
            | Self::ToLook { .. }
            | Self::ToWeigh(_)
            | Self::ToLookForReplies { .. }
            | Self::ToHandOver { .. }
            | Self::ToDeliver(_)
            | Self::ToWake(_)
            | Self::ToDeliverMessages { .. }
            | Self::ToList(_)
            | Self::List { .. }
            | Self::ToRead { .. }
            | Self::ToHear(_)
            | Self::ToMark(_)
            | Self::ToMine { .. }
            | Self::MineUnread { .. }
            | Self::MineNewest { .. } => Mine::Untouched,
        }
    }

    /// What is answered when the mail cannot be read or kept.
    fn failed(self, error: &MailStoreError) -> Answer {
        let reason = error.to_string();
        let not_read = |request, reason| match error {
            // It is read before anything is kept, and is as damaged the next time.
            MailStoreError::Unreadable { .. } => SendError::NotRead { reason },
            MailStoreError::Unavailable { .. } => SendError::NotKept { request, reason },
        };
        let not_checked = |reason| match error {
            MailStoreError::Unreadable { .. } => CheckError::NotRead { reason },
            MailStoreError::Unavailable { .. } => CheckError::NotReadNow { reason },
        };
        match self {
            Self::BeforeSending(Unsent { writes, .. }) => {
                let request = writes.request().clone();
                Answer::Sent(Err(match error {
                    MailStoreError::Unreadable { .. } => {
                        SendError::EarlierDamaged { request, reason }
                    }
                    MailStoreError::Unavailable { .. } => {
                        SendError::EarlierNotRead { request, reason }
                    }
                }))
            }
            Self::ToReply(Replying { reply, .. }) => {
                Answer::Sent(Err(not_read(reply.request, reason)))
            }
            Self::ToSend(Sending { written, .. }) => {
                Answer::Sent(Err(not_read(written.request().clone(), reason)))
            }
            Self::KeepSent { request, .. } => {
                Answer::Sent(Err(SendError::NotKept { request, reason }))
            }
            Self::ToCheck(_)
            | Self::ToHandOverReplies { .. }
            | Self::ToHandOver { .. }
            | Self::KeepRead { .. } => Answer::Checked(Err(not_checked(reason))),
            Self::ToDeliver(_) | Self::ToDeliverMessages { .. } | Self::KeepDelivered { .. } => {
                Answer::Delivered(Err(DeliveryError::Mail {
                    error: not_checked(reason),
                }))
            }
            Self::ToWake(_) => Answer::Woken(Err(DeliveryError::Mail {
                error: not_checked(reason),
            })),
            Self::ToLook { .. } | Self::ToLookForReplies { .. } => {
                Answer::LookedFor(Err(not_checked(reason)))
            }
            Self::ToWeigh(weighing) => Answer::NotWoken(weighing.not_read()),
            Self::ToList(_) | Self::List { .. } => {
                Answer::Listed(Err(ListError::NotRead { reason }))
            }
            Self::ToRead { .. } => Answer::Read(Err(ReadError::NotRead { reason })),
            Self::ToHear(_) => Answer::Heard(Err(HearError::NotRead { reason })),
            Self::ToMark(_) | Self::KeepMarked { .. } => Answer::Marked(Err(match error {
                MailStoreError::Unreadable { .. } => MarkError::NotRead { reason },
                MailStoreError::Unavailable { .. } => MarkError::NotMarked { reason },
            })),
            Self::ToMine { .. } | Self::MineUnread { .. } | Self::MineNewest { .. } => {
                Answer::Mine(Err(MyMailError::NotRead { reason }))
            }
        }
    }
}

/// The address that `actor` speaks as. The book is asked for mine alone.
fn address_of(
    actor: &Actor,
    addresses: &Result<AddressBook, AddressesError>,
) -> Result<Address, NoSender> {
    match actor {
        Actor::Session { address, .. } => {
            let address = address.clone().ok_or(NoSender::NoAddress)?;
            Ok(address.into())
        }
        Actor::Me => match addresses {
            Ok(book) => Ok(book.my_address()),
            Err(error) => Err(NoSender::AddressesNotKnown {
                reason: error.reason.clone(),
            }),
        },
    }
}
