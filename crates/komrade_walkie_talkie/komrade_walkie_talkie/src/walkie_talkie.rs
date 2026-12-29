//! The mail of a daemon as a state machine.

mod checking;
mod delivering;
mod hearing;
mod listing;
mod marking;
mod my_mail;
mod sending;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{Address, MailMark, MessageId, SafehouseId, SessionId};

use crate::addresses::{AddressBook, AddressesError};
use crate::contracts::{
    Among, InList, ListFilter, MailBook, MailChanges, MailOf, MailStoreError, ScopePage, Since,
};
use crate::delivery::{Delivery, DeliveryError, DeliveryLimits, Given, ToGive};
use crate::events::{Moved, WalkieTalkieEvent};
use crate::mailbox::Mailbox;
use crate::message::{Holder, Message, Reader, Safehouse, Writer};
use crate::requests::{
    Actor, Answer, CheckError, CheckedMail, HearError, ListError, MarkError, MyMailError,
    ReadError, Reference, Request, SendError, Sent,
};
use crate::scope::{Filed, Scope};
use crate::text::RequestId;
use checking::{
    Checking, Handing, Mailboxes, begin_check, begin_look, hand_on, looked, looked_for_answers,
};
pub use delivering::{AddressesAsOf, KnownMail};
use delivering::{Delivering, Leaves, begin_delivery};
use hearing::Hearing;
use listing::{Left, Listing, begin_read, listed, read};
use marking::{Marking, begin_mark, mark, marked};
use my_mail::{MyMailbox, Waits, begin_mine, mine_that_wait, my_mail};
use sending::{
    GoesOn, GoingOn, Sending, Unsent, Writes, as_writes, begin_send, go_on_in, refused, send_new,
    sent_before, writer,
};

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
    pub entries_in_a_mailbox: usize,
    /// How many messages a session sends in [`sends_within`](Self::sends_within).
    pub sends: usize,
    pub sends_within: TimeDelta,
    /// How many safehouses one list has.
    pub listed: usize,
    /// How many of my safehouses in which nothing is left to do are in my mail, the newest ones.
    pub newest_of_mine: usize,
    /// How many messages a listener is told at once at most.
    pub heard: usize,
    /// How long the bodies of those are together, but for the first one.
    pub heard_bytes: usize,
    /// The characters of the last message in a safehouse that a list of mine has.
    pub last_characters: usize,
    /// The characters of the body of a message that waits for me that my mail has.
    pub waiting_characters: usize,
    /// The characters of all those bodies together, as they are read, with those of the questions that went on without me
    /// after them. They are filled from the oldest on, and once one does not fit, it and every later one is cut to nothing.
    pub all_waiting_characters: usize,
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
            entries_in_a_mailbox: 500,
            sends: 60,
            sends_within: TimeDelta::minutes(10),
            listed: 200,
            newest_of_mine: 50,
            heard: 100,
            heard_bytes: 1024 * 1024,
            last_characters: 200,
            waiting_characters: 4_000,
            all_waiting_characters: 200_000,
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
        /// Whose mailbox holds the question that this may close.
        asked: Option<Holder>,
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
    /// In the order in which they were asked for.
    Mailboxes(Vec<LoadedMailbox>),
    Messages(Vec<LoadedMessage>),
    Safehouses(Vec<InList>),
    Safehouse(Option<Box<Safehouse>>),
    Page(ScopePage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSend {
    pub book: Option<MailBook>,
    /// The one of whoever it goes to.
    pub mailbox: Mailbox,
    pub asked: Option<Mailbox>,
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
    /// The sessions for whom nothing is unread, each with whose mail it reads.
    nothing_for: BTreeMap<SessionId, BTreeSet<Holder>>,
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
    /// Which safehouse the message is in that something goes on from.
    ToGoOn(GoingOn),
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
    ToHandOverAnswers {
        question: MessageId,
        checking: Checking,
        mailboxes: Mailboxes,
    },
    ToLook {
        by: Writer,
        addresses: Option<AddressBook>,
    },
    ToLookForAnswers {
        question: MessageId,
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
        /// Those that were unread: an answer may have been read before.
        first: BTreeSet<MessageId>,
    },
    ToDeliver(Delivering),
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
        left: Left,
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
    MineThatWait {
        mine: MyMailbox,
    },
    MineWentOn {
        waits: Waits,
        mine: MyMailbox,
        /// What says that somebody went on, each without its question yet.
        went_on: Vec<Message>,
    },
    MineToDo {
        waits: Waits,
        mine: MyMailbox,
    },
    MineNewest {
        waits: Waits,
        mine: MyMailbox,
        to_do: Vec<InList>,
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
            nothing_for: BTreeMap::new(),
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
            Input::SessionEnded { session } => {
                self.given.remove(&session);
                self.sends.remove(&session);
                self.other_addresses();
            }
            Input::AddressesChanged => self.other_addresses(),
        }
        while self.doing.is_none()
            && let Some(asked) = self.waiting.pop_front()
        {
            let ticket = asked.ticket;
            let step = self.begin(asked);
            self.take(ticket, step, &mut outputs);
        }
        outputs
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

    fn begin(&mut self, asked: Asked) -> Step {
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
            Request::Ask(question) => match actor {
                Actor::Me => Step::done(Answer::Sent(Err(SendError::NotASession))),
                Actor::Session { .. } => begin_send(Unsent {
                    writes: as_writes(*question),
                    actor,
                    addresses,
                }),
            },
            Request::Reply(reply) => begin_send(Unsent {
                writes: Writes::GoesOn(GoesOn::Reply(*reply)),
                actor,
                addresses,
            }),
            Request::Settle(settle) => begin_send(Unsent {
                writes: Writes::GoesOn(GoesOn::Settle(*settle)),
                actor,
                addresses,
            }),
            Request::Check(check) => begin_check(actor, addresses, check),
            Request::LookFor(sought) => begin_look(actor, addresses, sought),
            Request::Take {
                take,
                speaks,
                addresses: as_of,
            } => begin_delivery(actor, addresses, take, speaks, as_of),
            Request::Printed(printed) => self.printed(&actor, &printed),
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
            (Stage::ToGoOn(going_on), Loaded::Safehouse(safehouse)) => {
                go_on_in(going_on, safehouse).unwrap_or_else(refused)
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
                Stage::ToHandOverAnswers {
                    question,
                    checking,
                    mailboxes,
                },
                Loaded::Safehouse(safehouse),
            ) => self.hand_over_answers(&question, checking, mailboxes, safehouse.as_deref()),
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
            (Stage::ToLook { by, addresses }, Loaded::Mailboxes(mut mailboxes)) => {
                hand_on(&mut mailboxes, addresses.as_ref());
                let given = match &by {
                    Writer::Me => None,
                    Writer::Session { id } => self.given.get(id),
                };
                Step::done(Answer::LookedFor(looked(&by, &mailboxes, given)))
            }
            (Stage::ToLookForAnswers { question, by }, Loaded::Safehouse(safehouse)) => {
                let looked = looked_for_answers(&question, &by, safehouse.as_deref());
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
                    left,
                    among,
                },
                Loaded::Safehouses(safehouses),
            ) => Step::done(Answer::Listed(listed(listing, &left, &among, safehouses))),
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
                mine_that_wait(addresses, mailbox)
            }
            (Stage::MineThatWait { mine }, Loaded::Messages(messages)) => {
                self.mine_that_went_on(mine, messages)
            }
            (
                Stage::MineWentOn {
                    mine,
                    waits,
                    went_on,
                },
                Loaded::Messages(questions),
            ) => self.mine_to_do(mine, waits, went_on, questions),
            (Stage::MineToDo { mine, waits }, Loaded::Safehouses(to_do)) => {
                self.mine_newest(mine, waits, to_do)
            }
            (Stage::MineNewest { mine, waits, to_do }, Loaded::Safehouses(newest)) => {
                let mine = my_mail(mine, waits, to_do, newest, self.config.newest_of_mine);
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
        match (step, mine) {
            // Also when the save failed: it may have been kept all the same, and the next try then finds nothing to change.
            (Step::Done(answer, mut said), Mine::Changed) => {
                said.push(Output::MyMailChanged);
                Step::Done(answer, said)
            }
            (step, _) => step,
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
            | Self::ToGoOn(_)
            | Self::ToSend(_)
            | Self::ToCheck(_)
            | Self::ToHandOverAnswers { .. }
            | Self::ToLook { .. }
            | Self::ToLookForAnswers { .. }
            | Self::ToHandOver { .. }
            | Self::ToDeliver(_)
            | Self::ToDeliverMessages { .. }
            | Self::ToList(_)
            | Self::List { .. }
            | Self::ToRead { .. }
            | Self::ToHear(_)
            | Self::ToMark(_)
            | Self::ToMine { .. }
            | Self::MineThatWait { .. }
            | Self::MineWentOn { .. }
            | Self::MineToDo { .. }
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
            Self::ToGoOn(GoingOn { writes, .. }) => {
                Answer::Sent(Err(not_read(writes.request().clone(), reason)))
            }
            Self::ToSend(Sending { written, .. }) => {
                Answer::Sent(Err(not_read(written.request().clone(), reason)))
            }
            Self::KeepSent { request, .. } => {
                Answer::Sent(Err(SendError::NotKept { request, reason }))
            }
            Self::ToCheck(_)
            | Self::ToHandOverAnswers { .. }
            | Self::ToHandOver { .. }
            | Self::KeepRead { .. } => Answer::Checked(Err(not_checked(reason))),
            Self::ToDeliver(_) | Self::ToDeliverMessages { .. } | Self::KeepDelivered { .. } => {
                Answer::Delivered(Err(DeliveryError::Mail {
                    error: not_checked(reason),
                }))
            }
            Self::ToLook { .. } | Self::ToLookForAnswers { .. } => {
                Answer::LookedFor(Err(not_checked(reason)))
            }
            Self::ToList(_) | Self::List { .. } => {
                Answer::Listed(Err(ListError::NotRead { reason }))
            }
            Self::ToRead { .. } => Answer::Read(Err(ReadError::NotRead { reason })),
            Self::ToHear(_) => Answer::Heard(Err(HearError::NotRead { reason })),
            Self::ToMark(_) | Self::KeepMarked { .. } => Answer::Marked(Err(match error {
                MailStoreError::Unreadable { .. } => MarkError::NotRead { reason },
                MailStoreError::Unavailable { .. } => MarkError::NotMarked { reason },
            })),
            Self::ToMine { .. }
            | Self::MineThatWait { .. }
            | Self::MineWentOn { .. }
            | Self::MineToDo { .. }
            | Self::MineNewest { .. } => Answer::Mine(Err(MyMailError::NotRead { reason })),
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
