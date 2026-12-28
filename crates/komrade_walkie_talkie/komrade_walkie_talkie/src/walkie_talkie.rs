//! The mail of a daemon as a state machine.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{
    Address, MailMark, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use crate::addresses::{AddressBook, AddressesError, FindAddressError};
use crate::contracts::{
    Among, KeptSafehouse, ListFilter, MailBook, MailChanges, MailStoreError, NewMessage,
};
use crate::events::{Moved, MovedKind, WalkieTalkieEvent};
use crate::mailbox::{Entry, Mailbox, Read, Wants};
use crate::message::{Kind, Message, Safehouse, Writer};
use crate::requests::{
    Actor, Answer, CheckError, CheckMail, CheckedMail, HandedMessage, ListError, ListSafehouses,
    ListedSafehouse, ListedSafehouses, MyMail, MyMailError, Only, Reaches, ReadError,
    ReadSafehouse, Reference, Request, SendError, SendMessage, Sent, Then, Whose,
};
use crate::text::RequestId;

/// How much there may be of what. I am held by none of the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailConfig {
    /// The characters of one check at most, with those of komrade around each message.
    pub check_characters: usize,
    /// The characters of a body in a check, of which only the beginning is there when it has more.
    pub body_characters: usize,
    pub messages_in_a_safehouse: usize,
    pub entries_in_a_mailbox: usize,
    /// How many messages a session sends in [`sends_within`](Self::sends_within).
    pub sends: usize,
    pub sends_within: TimeDelta,
    /// How many safehouses one list has.
    pub listed: usize,
    /// How many of my safehouses in which nothing is left to do are in my mail, the newest ones.
    pub newest_of_mine: usize,
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            // An agent CLI keeps about 30,000 characters of what a command prints.
            check_characters: 24_000,
            body_characters: 8_000,
            messages_in_a_safehouse: 200,
            entries_in_a_mailbox: 500,
            sends: 60,
            sends_within: TimeDelta::minutes(10),
            listed: 200,
            newest_of_mine: 50,
        }
    }
}

/// What komrade writes around a message in a check, in characters, and rather more than less.
const AROUND_A_MESSAGE: usize = 200;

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
        request: Request,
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
        changes: MailChanges,
    },
    Answer {
        ticket: Ticket,
        answer: Answer,
    },
    Event(WalkieTalkieEvent),
}

/// What a request needs to know of the mail that is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// Answered with [`Loaded::ToSend`].
    ToSend {
        from: Address,
        request: RequestId,
        /// Whose mailbox: none when nobody was found.
        to: Option<Address>,
        within: Option<SafehouseId>,
    },
    /// Answered with [`Loaded::Mailbox`].
    Mailbox { address: Address },
    /// Answered with [`Loaded::Messages`], in this order.
    Messages { ids: Vec<MessageId> },
    /// Answered with [`Loaded::Safehouses`].
    Safehouses { filter: ListFilter },
    /// Answered with [`Loaded::Safehouse`].
    Safehouse { named: Reference },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    ToSend(Box<ToSend>),
    Mailbox(Mailbox),
    Messages(Vec<LoadedMessage>),
    Safehouses(Vec<KeptSafehouse>),
    Safehouse(Option<Box<Safehouse>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSend {
    pub book: Option<MailBook>,
    /// What the sender sent with the same request before.
    pub before: Option<Message>,
    pub mailbox: Option<Mailbox>,
    pub within: Option<Safehouse>,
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
    ToSend(Sending),
    KeepSent {
        sent: Sent,
        moved: Moved,
        sender: Option<SessionId>,
    },
    ToCheck(Checking),
    ToHandOver {
        checking: Checking,
        mailbox: Mailbox,
        again: Again,
    },
    KeepRead {
        checking: Checking,
        checked: CheckedMail,
    },
    ToList(Listing),
    List {
        listing: Listing,
        mailbox: Mailbox,
        among: Among,
    },
    ToRead {
        named: Reference,
        reader: Reader,
    },
    ToMine {
        addresses: AddressBook,
    },
    MineThatWait {
        mailbox: Mailbox,
    },
    MineToDo {
        mailbox: Mailbox,
        waits: Vec<Message>,
    },
    MineNewest {
        mailbox: Mailbox,
        waits: Vec<Message>,
        to_do: Vec<KeptSafehouse>,
    },
}

#[derive(Debug)]
struct Sending {
    message: SendMessage,
    from: Address,
    by: Writer,
    sender: Option<SessionId>,
    to: Result<Address, FindAddressError>,
    /// The senders whose workspace ended are found in it.
    addresses: AddressBook,
}

#[derive(Debug)]
struct Checking {
    check: CheckMail,
    address: Address,
    session: Option<SessionId>,
}

/// Whether a request was handed these messages before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    Before,
    New,
}

#[derive(Debug)]
struct Listing {
    of: Address,
    only: BTreeSet<Only>,
    most: usize,
    /// Why nobody has the address now. It may have mail all the same.
    missing: Option<FindAddressError>,
}

#[derive(Debug)]
enum Reader {
    /// I read everything that this daemon keeps.
    Everything,
    One(Address),
}

/// How a request goes on.
enum Step {
    Load(Box<Stage>, Wanted),
    Save(Box<Stage>, MailChanges),
    Done(Answer, Vec<WalkieTalkieEvent>),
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
                request,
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
                self.doing = Some((ticket, stage));
                outputs.push(Output::Save { ticket, changes });
            }
            Step::Done(answer, events) => {
                outputs.extend(events.into_iter().map(Output::Event));
                outputs.push(Output::Answer { ticket, answer });
            }
        }
    }

    fn begin(&self, asked: Asked) -> Step {
        let Asked {
            actor,
            addresses,
            request,
            ..
        } = asked;
        match request {
            Request::Send(message) => begin_send(actor, addresses, *message),
            Request::Check(check) => begin_check(actor, addresses, check),
            Request::List(list) => self.begin_list(actor, addresses, list),
            Request::Read(named) => begin_read(actor, addresses, named),
            Request::Mine => begin_mine(addresses),
        }
    }

    fn loaded(&mut self, stage: Stage, loaded: Loaded, now: DateTime<Utc>) -> Step {
        match (stage, loaded) {
            (Stage::ToSend(sending), Loaded::ToSend(found)) => {
                match self.send(sending, *found, now) {
                    Ok(step) => step,
                    Err(error) => Step::done(Answer::Sent(Err(error))),
                }
            }
            (Stage::ToCheck(checking), Loaded::Mailbox(mailbox)) => {
                self.hand_over(checking, mailbox)
            }
            (
                Stage::ToHandOver {
                    checking,
                    mailbox,
                    again,
                },
                Loaded::Messages(messages),
            ) => self.handed_over(checking, mailbox, again, messages),
            (Stage::ToList(listing), Loaded::Mailbox(mailbox)) => list(listing, mailbox),
            (
                Stage::List {
                    listing,
                    mailbox,
                    among,
                },
                Loaded::Safehouses(safehouses),
            ) => Step::done(Answer::Listed(listed(
                listing, &mailbox, &among, safehouses,
            ))),
            (Stage::ToRead { named, reader }, Loaded::Safehouse(safehouse)) => {
                Step::done(Answer::Read(read(&named, &reader, safehouse)))
            }
            (Stage::ToMine { addresses }, Loaded::Mailbox(mailbox)) => {
                mine_that_wait(&addresses, mailbox)
            }
            (Stage::MineThatWait { mailbox }, Loaded::Messages(messages)) => {
                let waits = messages.into_iter().filter_map(|loaded| match loaded {
                    LoadedMessage::Read(message) => Some(*message),
                    LoadedMessage::Unreadable { .. } => None,
                });
                mine_to_do(mailbox, waits.collect())
            }
            (Stage::MineToDo { mailbox, waits }, Loaded::Safehouses(to_do)) => {
                self.mine_newest(mailbox, waits, to_do)
            }
            (
                Stage::MineNewest {
                    mailbox,
                    waits,
                    to_do,
                },
                Loaded::Safehouses(newest),
            ) => {
                let mine = my_mail(&mailbox, waits, to_do, newest, self.config.newest_of_mine);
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
        match (stage, saved) {
            (
                Stage::KeepSent {
                    sent,
                    moved,
                    sender,
                },
                Ok(()),
            ) => {
                if let Some(session) = sender {
                    self.sends.entry(session).or_default().push_back(now);
                }
                let events = vec![
                    WalkieTalkieEvent::MessageSent(moved.clone()),
                    WalkieTalkieEvent::MessageArrived(moved),
                ];
                Step::Done(Answer::Sent(Ok(sent)), events)
            }
            (Stage::KeepRead { checking, checked }, Ok(())) => {
                let events = checked.messages.iter();
                let events = events.map(|handed| WalkieTalkieEvent::MessageHandedOver {
                    message: handed.message.id.clone(),
                    to: checked.address.clone(),
                    session: checking.session.clone(),
                    at: now,
                });
                let events = events.collect();
                Step::Done(Answer::Checked(Ok(checked)), events)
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
        }
    }

    /// Decides on a message, in the order that lets a request that comes again have its first answer, whatever became
    /// of the recipient and of the limits since.
    fn send(
        &mut self,
        sending: Sending,
        found: ToSend,
        now: DateTime<Utc>,
    ) -> Result<Step, SendError> {
        let Sending {
            message,
            from,
            by,
            sender,
            to,
            addresses,
        } = sending;
        if let Some(before) = found.before {
            return if is_the_same(&before, &message, to.as_ref().ok()) {
                Ok(Step::done(Answer::Sent(Ok(sent(&before)))))
            } else {
                Err(SendError::RequestUsed {
                    request: message.request,
                })
            };
        }
        let to = to.map_err(|error| SendError::Address { error })?;
        if to == from {
            return Err(SendError::ToYourself { address: to });
        }
        let answers = match &message.within {
            None => None,
            Some(id) => {
                let last = found.within.as_ref().and_then(|safehouse| {
                    let mut messages = safehouse.messages().rev();
                    messages.find(|it| by == Writer::Me || it.concerns(&from))
                });
                let last = last.ok_or_else(|| SendError::NoSuchSafehouse {
                    safehouse: id.clone(),
                })?;
                Some(last.id.clone())
            }
        };
        let mut mailbox = found.mailbox.unwrap_or_else(|| Mailbox::empty(to.clone()));
        if let Some(session) = &sender {
            let most = self.config.messages_in_a_safehouse;
            if (found.within.as_ref()).is_some_and(|safehouse| safehouse.count() >= most) {
                return Err(SendError::SafehouseFull { most });
            }
            self.check_sends(session, now)?;
            let most = self.config.entries_in_a_mailbox;
            if mailbox.entries().len() >= most {
                mailbox.drop_questions_of(|asker| addresses.is_gone(asker));
            }
            if mailbox.entries().len() >= most {
                return Err(SendError::MailboxFull { address: to, most });
            }
        }
        let book = match found.book {
            Some(book) => book.next(),
            None => MailBook {
                mark: self.fresh.clone(),
                last: NonZeroU64::MIN,
            },
        };
        let id = MessageId::new(book.mark.clone(), book.last);
        let message = Message {
            safehouse: (message.within).unwrap_or_else(|| SafehouseId::opened_by(&id)),
            id,
            from,
            by,
            to,
            kind: message.says.into(),
            subject: message.subject,
            body: message.body,
            in_reply_to: answers,
            request: message.request,
            sent_at: now,
        };
        mailbox.receive(Entry {
            message: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            position: book.last.get(),
            read: Read::Unread,
            wants: wants(&message.kind),
        });
        let stage = Stage::KeepSent {
            sent: sent(&message),
            moved: moved(&message),
            sender,
        };
        let changes = MailChanges {
            sent: Some(NewMessage { book, message }),
            mailboxes: vec![mailbox],
        };
        Ok(Step::Save(Box::new(stage), changes))
    }

    /// Whether `session` may send one more now.
    fn check_sends(&mut self, session: &SessionId, now: DateTime<Utc>) -> Result<(), SendError> {
        let within = self.config.sends_within;
        self.sends.retain(|_, sends| {
            sends.retain(|sent| now.signed_duration_since(sent) < within);
            !sends.is_empty()
        });
        let most = self.config.sends;
        match self.sends.get(session) {
            Some(sends) if sends.len() >= most => Err(SendError::TooMany {
                most,
                again_at: sends[sends.len() - most] + within,
            }),
            _ => Ok(()),
        }
    }

    fn hand_over(&self, checking: Checking, mailbox: Mailbox) -> Step {
        let (ids, again) = match mailbox.handed_to(&checking.check.request) {
            Some(handed) => (handed.messages.clone(), Again::Before),
            None => {
                // More than these are never handed over, however short they are.
                let most = self.characters(&checking.check) / AROUND_A_MESSAGE + 1;
                let unread = mailbox.unread().take(most);
                (unread.map(|it| it.message.clone()).collect(), Again::New)
            }
        };
        if ids.is_empty() {
            return Step::done(Answer::Checked(Ok(CheckedMail {
                address: checking.address,
                messages: Vec::new(),
                unreadable: Vec::new(),
                left: mailbox.unread().count(),
                not_marked: None,
            })));
        }
        let stage = Stage::ToHandOver {
            checking,
            mailbox,
            again,
        };
        Step::Load(Box::new(stage), Wanted::Messages { ids })
    }

    fn characters(&self, check: &CheckMail) -> usize {
        check.characters.min(self.config.check_characters)
    }

    fn handed_over(
        &self,
        checking: Checking,
        mut mailbox: Mailbox,
        again: Again,
        loaded: Vec<LoadedMessage>,
    ) -> Step {
        let room = self.characters(&checking.check);
        let mut taken = 0;
        let mut messages = Vec::new();
        let mut unreadable = Vec::new();
        for loaded in loaded {
            let message = match loaded {
                LoadedMessage::Read(message) => *message,
                LoadedMessage::Unreadable { id } => {
                    unreadable.push(id);
                    continue;
                }
            };
            let handed = self.shortened(message);
            taken += characters_of(&handed.message);
            if again == Again::New && taken > room && !messages.is_empty() {
                break;
            }
            messages.push(handed);
        }
        let ids: BTreeSet<_> = messages.iter().map(|it| &it.message.id).collect();
        let is_left = |id: &MessageId| !ids.contains(id) && !unreadable.contains(id);
        let left = mailbox.unread().filter(|it| is_left(&it.message)).count();
        let ids: Vec<_> = messages.iter().map(|it| it.message.id.clone()).collect();
        let checked = CheckedMail {
            address: checking.address.clone(),
            messages,
            unreadable,
            left,
            not_marked: None,
        };
        let marks = checking.check.then == Then::MarkRead && again == Again::New;
        if !marks || ids.is_empty() {
            return Step::done(Answer::Checked(Ok(checked)));
        }
        mailbox.hand_over(checking.check.request.clone(), ids);
        let changes = MailChanges {
            sent: None,
            mailboxes: vec![mailbox],
        };
        Step::Save(Box::new(Stage::KeepRead { checking, checked }), changes)
    }

    /// `message` with as much of its body as one check has of it.
    fn shortened(&self, message: Message) -> HandedMessage {
        let (characters, most) = (message.body.characters(), self.config.body_characters);
        if characters <= most {
            return HandedMessage {
                message,
                cut_of: None,
            };
        }
        HandedMessage {
            message: Message {
                body: message.body.beginning(most),
                ..message
            },
            cut_of: Some(characters),
        }
    }

    fn begin_list(
        &self,
        actor: Actor,
        addresses: Result<AddressBook, AddressesError>,
        list: ListSafehouses,
    ) -> Step {
        match self.listing(actor, addresses, list) {
            Ok(listing) => {
                let address = listing.of.clone();
                Step::Load(
                    Box::new(Stage::ToList(listing)),
                    Wanted::Mailbox { address },
                )
            }
            Err(error) => Step::done(Answer::Listed(Err(error))),
        }
    }

    fn mine_newest(
        &self,
        mailbox: Mailbox,
        waits: Vec<Message>,
        to_do: Vec<KeptSafehouse>,
    ) -> Step {
        let filter = ListFilter {
            of: mailbox.address().clone(),
            among: Among::All,
            // Those with something to do may be among the newest.
            most: self.config.newest_of_mine.saturating_add(to_do.len()),
        };
        let stage = Stage::MineNewest {
            mailbox,
            waits,
            to_do,
        };
        Step::Load(Box::new(stage), Wanted::Safehouses { filter })
    }

    fn listing(
        &self,
        actor: Actor,
        addresses: Result<AddressBook, AddressesError>,
        list: ListSafehouses,
    ) -> Result<Listing, ListError> {
        let own = address_of(&actor, &addresses).map_err(|no| match no {
            NoSender::NoAddress => ListError::NoAddress,
            NoSender::AddressesNotKnown { reason } => ListError::AddressesNotKnown { reason },
        })?;
        let (of, missing) = match list.of {
            Whose::Own => (own, None),
            Whose::Of { address, near } => {
                let book = addresses.map_err(|error| ListError::AddressesNotKnown {
                    reason: error.reason,
                })?;
                let near = workspace_of(&own).or(near);
                let (of, missing) = match book.find(&address, near.as_ref()) {
                    Ok(of) => (of, None),
                    Err(error) => match book.in_full(&address) {
                        Some(of) => (of, Some(error)),
                        None => return Err(ListError::Address { error }),
                    },
                };
                match actor {
                    Actor::Session { .. } if of != own => {
                        return Err(ListError::NotYours { address: of });
                    }
                    Actor::Session { .. } | Actor::Me => (of, missing),
                }
            }
        };
        Ok(Listing {
            of,
            only: list.only,
            most: list.most.min(self.config.listed),
            missing,
        })
    }
}

impl Stage {
    /// What is answered when the mail cannot be read or kept.
    fn failed(self, error: &MailStoreError) -> Answer {
        let reason = error.to_string();
        match self {
            Self::ToSend(_) | Self::KeepSent { .. } => {
                Answer::Sent(Err(SendError::NotKept { reason }))
            }
            Self::ToCheck(_) | Self::ToHandOver { .. } | Self::KeepRead { .. } => {
                Answer::Checked(Err(CheckError::NotRead { reason }))
            }
            Self::ToList(_) | Self::List { .. } => {
                Answer::Listed(Err(ListError::NotRead { reason }))
            }
            Self::ToRead { .. } => Answer::Read(Err(ReadError::NotRead { reason })),
            Self::ToMine { .. }
            | Self::MineThatWait { .. }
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

fn session_of(actor: Actor) -> Option<SessionId> {
    match actor {
        Actor::Me => None,
        Actor::Session { id, .. } => Some(id),
    }
}

/// The workspace that the short forms of `address` start from.
fn workspace_of(address: &Address) -> Option<WorkspaceAddress> {
    match address {
        Address::Name { .. } => None,
        Address::Workspace { workspace } | Address::Session { workspace, .. } => {
            Some(workspace.clone())
        }
    }
}

fn begin_send(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    message: SendMessage,
) -> Step {
    let refused = |error| Step::done(Answer::Sent(Err(error)));
    let from = match address_of(&actor, &addresses) {
        Ok(from) => from,
        Err(NoSender::NoAddress) => return refused(SendError::NoAddress),
        Err(NoSender::AddressesNotKnown { reason }) => {
            return refused(SendError::AddressesNotKnown { reason });
        }
    };
    let addresses = match addresses {
        Ok(addresses) => addresses,
        Err(AddressesError { reason }) => return refused(SendError::AddressesNotKnown { reason }),
    };
    let near = workspace_of(&from).or_else(|| message.near.clone());
    let to = recipient(&addresses, &message.to, near.as_ref());
    let wanted = Wanted::ToSend {
        from: from.clone(),
        request: message.request.clone(),
        to: to.as_ref().ok().cloned(),
        within: message.within.clone(),
    };
    let by = match actor {
        Actor::Me => Writer::Me,
        Actor::Session { .. } => Writer::Session,
    };
    let sending = Sending {
        message,
        from,
        by,
        sender: session_of(actor),
        to,
        addresses,
    };
    Step::Load(Box::new(Stage::ToSend(sending)), wanted)
}

/// Whom mail to `typed` is for. A workspace has no session yet that gets its mail.
fn recipient(
    addresses: &AddressBook,
    typed: &str,
    near: Option<&WorkspaceAddress>,
) -> Result<Address, FindAddressError> {
    match addresses.find(typed, near)? {
        Address::Workspace { workspace } => Err(FindAddressError::Unknown {
            address: typed.to_owned(),
            nearest: addresses.sessions_in(&workspace),
        }),
        address => Ok(address),
    }
}

/// Whether `message` is the one that was sent `before` with the same request. The recipient may be gone since.
fn is_the_same(before: &Message, message: &SendMessage, to: Option<&Address>) -> bool {
    let opened = SafehouseId::opened_by(&before.id);
    before.subject == message.subject
        && before.body == message.body
        && before.kind == Kind::from(message.says.clone())
        && before.safehouse == *message.within.as_ref().unwrap_or(&opened)
        && to.is_none_or(|to| before.to == *to)
}

fn sent(message: &Message) -> Sent {
    Sent {
        id: message.id.clone(),
        safehouse: message.safehouse.clone(),
        to: message.to.clone(),
        reaches: match &message.to {
            Address::Name { .. } => Reaches::Me,
            Address::Session { session, workspace } => Reaches::Session(SessionAddress {
                session: session.clone(),
                workspace: workspace.clone(),
            }),
            Address::Workspace { .. } => Reaches::NobodyYet,
        },
    }
}

fn wants(kind: &Kind) -> Wants {
    match kind {
        Kind::Note | Kind::Answer => Wants::Nothing,
        Kind::Question { .. } => Wants::AnAnswer,
        Kind::Escalation => Wants::Action,
    }
}

fn moved(message: &Message) -> Moved {
    Moved {
        message: message.id.clone(),
        safehouse: message.safehouse.clone(),
        from: message.from.clone(),
        to: message.to.clone(),
        kind: match message.kind {
            Kind::Note => MovedKind::Note,
            Kind::Question { .. } => MovedKind::Question,
            Kind::Answer => MovedKind::Answer,
            Kind::Escalation => MovedKind::Escalation,
        },
        at: message.sent_at,
    }
}

fn begin_check(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    check: CheckMail,
) -> Step {
    let refused = |error| Step::done(Answer::Checked(Err(error)));
    let address = match address_of(&actor, &addresses) {
        Ok(address) => address,
        Err(NoSender::NoAddress) => return refused(CheckError::NoAddress),
        Err(NoSender::AddressesNotKnown { reason }) => {
            return refused(CheckError::AddressesNotKnown { reason });
        }
    };
    let checking = Checking {
        check,
        address: address.clone(),
        session: session_of(actor),
    };
    Step::Load(
        Box::new(Stage::ToCheck(checking)),
        Wanted::Mailbox { address },
    )
}

/// How much of a check `message` takes.
fn characters_of(message: &Message) -> usize {
    let options = match &message.kind {
        Kind::Question {
            options: Some(options),
        } => options.iter().map(|it| it.chars().count()).sum(),
        Kind::Question { options: None } | Kind::Note | Kind::Answer | Kind::Escalation => 0,
    };
    let subject = message.subject.as_str().chars().count();
    AROUND_A_MESSAGE + subject + message.body.characters() + options
}

fn list(listing: Listing, mailbox: Mailbox) -> Step {
    let holds = |only: &Only, id: &SafehouseId| {
        let mut entries = mailbox.entries().iter().filter(|it| it.safehouse == *id);
        entries.any(|entry| match only {
            Only::Unread => entry.read == Read::Unread,
            Only::Waiting => entry.waits(),
        })
    };
    let among = if listing.only.is_empty() {
        Among::All
    } else {
        let ids = mailbox.entries().iter().map(|it| &it.safehouse);
        let ids = ids.filter(|id| listing.only.iter().all(|only| holds(only, id)));
        Among::Only(ids.cloned().collect())
    };
    let is_none = matches!(&among, Among::Only(ids) if ids.is_empty());
    let filter = if is_none {
        // Whether the address ever had mail says whether somebody mistyped it.
        ListFilter {
            of: listing.of.clone(),
            among: Among::All,
            most: 1,
        }
    } else {
        ListFilter {
            of: listing.of.clone(),
            among: among.clone(),
            most: listing.most.saturating_add(1),
        }
    };
    let stage = Stage::List {
        listing,
        mailbox,
        among,
    };
    Step::Load(Box::new(stage), Wanted::Safehouses { filter })
}

fn listed(
    listing: Listing,
    mailbox: &Mailbox,
    among: &Among,
    kept: Vec<KeptSafehouse>,
) -> Result<ListedSafehouses, ListError> {
    if kept.is_empty()
        && let Some(error) = listing.missing
    {
        return Err(ListError::Address { error });
    }
    let mut safehouses: Vec<_> = kept
        .into_iter()
        .filter(|it| match among {
            Among::All => true,
            Among::Only(ids) => ids.contains(&it.id),
        })
        .map(|safehouse| in_mailbox(mailbox, safehouse))
        .collect();
    let more = safehouses.len() > listing.most;
    safehouses.truncate(listing.most);
    Ok(ListedSafehouses {
        of: listing.of,
        safehouses,
        more,
    })
}

/// `safehouse` as whoever has `mailbox` has it.
fn in_mailbox(mailbox: &Mailbox, safehouse: KeptSafehouse) -> ListedSafehouse {
    let entries = || {
        let entries = mailbox.entries().iter();
        entries.filter(|it| it.safehouse == safehouse.id)
    };
    let unread = entries().filter(|it| it.read == Read::Unread).count();
    let open = entries().find(|it| it.wants == Wants::AnAnswer);
    ListedSafehouse {
        unread,
        open_question: open.map(|it| it.message.clone()),
        safehouse,
    }
}

fn begin_mine(addresses: Result<AddressBook, AddressesError>) -> Step {
    match addresses {
        Ok(addresses) => {
            let address = addresses.my_address();
            Step::Load(
                Box::new(Stage::ToMine { addresses }),
                Wanted::Mailbox { address },
            )
        }
        Err(AddressesError { reason }) => {
            Step::done(Answer::Mine(Err(MyMailError::AddressesNotKnown { reason })))
        }
    }
}

fn mine_that_wait(addresses: &AddressBook, mailbox: Mailbox) -> Step {
    let entries = mailbox.entries().iter();
    let waits = entries.filter(|it| it.waits() && !addresses.is_gone(&it.from));
    let ids = waits.map(|it| it.message.clone()).collect();
    Step::Load(
        Box::new(Stage::MineThatWait { mailbox }),
        Wanted::Messages { ids },
    )
}

fn mine_to_do(mailbox: Mailbox, waits: Vec<Message>) -> Step {
    let entries = mailbox.entries().iter();
    let ids: BTreeSet<_> = entries.map(|it| it.safehouse.clone()).collect();
    let filter = ListFilter {
        of: mailbox.address().clone(),
        most: ids.len(),
        among: Among::Only(ids),
    };
    Step::Load(
        Box::new(Stage::MineToDo { mailbox, waits }),
        Wanted::Safehouses { filter },
    )
}

fn my_mail(
    mailbox: &Mailbox,
    waits: Vec<Message>,
    to_do: Vec<KeptSafehouse>,
    newest: Vec<KeptSafehouse>,
    most: usize,
) -> MyMail {
    let ids: BTreeSet<_> = to_do.iter().map(|it| it.id.clone()).collect();
    let others = newest.into_iter().filter(|it| !ids.contains(&it.id));
    let safehouses = to_do.into_iter().chain(others.take(most));
    MyMail {
        me: mailbox.address().clone(),
        unread: mailbox.unread().count(),
        waits,
        safehouses: safehouses.map(|it| in_mailbox(mailbox, it)).collect(),
    }
}

fn begin_read(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    named: Reference,
) -> Step {
    let reader = match actor {
        Actor::Me => Reader::Everything,
        Actor::Session { .. } => match address_of(&actor, &addresses) {
            Ok(address) => Reader::One(address),
            Err(NoSender::NoAddress) => {
                return Step::done(Answer::Read(Err(ReadError::NoAddress)));
            }
            Err(NoSender::AddressesNotKnown { reason }) => {
                let error = ReadError::AddressesNotKnown { reason };
                return Step::done(Answer::Read(Err(error)));
            }
        },
    };
    let stage = Stage::ToRead {
        named: named.clone(),
        reader,
    };
    Step::Load(Box::new(stage), Wanted::Safehouse { named })
}

/// The messages of `safehouse` that `reader` sees, and nothing when the message that was `named` is none of them.
fn read(
    named: &Reference,
    reader: &Reader,
    safehouse: Option<Box<Safehouse>>,
) -> Result<ReadSafehouse, ReadError> {
    let not_found = || ReadError::NotFound {
        named: named.to_string(),
    };
    let safehouse = safehouse.ok_or_else(not_found)?;
    let sees = |message: &&Message| match reader {
        Reader::Everything => true,
        Reader::One(address) => message.concerns(address),
    };
    let messages: Vec<_> = safehouse.messages().filter(sees).cloned().collect();
    let is_there = match named {
        Reference::Safehouse(_) => !messages.is_empty(),
        Reference::Message(id) => messages.iter().any(|it| it.id == *id),
        Reference::Number(number) => messages.iter().any(|it| it.id.number() == *number),
    };
    if !is_there {
        return Err(not_found());
    }
    Ok(ReadSafehouse {
        id: safehouse.id().clone(),
        messages,
    })
}
