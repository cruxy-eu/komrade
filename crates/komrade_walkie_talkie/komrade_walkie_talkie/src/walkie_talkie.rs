//! The mail of a daemon as a state machine.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{
    Address, MailMark, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use crate::addresses::{AddressBook, AddressesError, FindAddressError};
use crate::contracts::{
    Among, InList, KeptSafehouse, ListFilter, MailBook, MailChanges, MailOf, MailStoreError,
    NewMessage,
};
use crate::events::{Moved, MovedKind, WalkieTalkieEvent};
use crate::mailbox::{Entry, Mailbox, Read, Wants};
use crate::message::{Draft, Holder, Kind, Message, MessageSummary, Safehouse, Writer};
use crate::requests::{
    Actor, Answer, CheckError, CheckMail, CheckedMail, HandedMessage, ListError, ListSafehouses,
    ListedSafehouse, ListedSafehouses, MyMail, MyMailError, Only, Reaches, ReadError,
    ReadSafehouse, Reference, Request, SendError, SendMessage, Sent, Then, Whose,
};
use crate::text::{RequestId, printed};

/// How much there may be of what. I am held by none of the counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailConfig {
    /// The characters of one check at most, with those of komrade around each message.
    pub check_characters: usize,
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

/// What komrade writes around a message in a check but its names, in characters: as text, or as JSON, which is longer.
const AROUND_A_MESSAGE: usize = 400;

/// The same around an answer to choose from.
const AROUND_AN_OPTION: usize = 16;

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
        /// Whose mailbox: none when nobody was found.
        to: Option<Holder>,
        within: Option<SafehouseId>,
    },
    /// Everybody who had an address before. Answered with [`Loaded::Holders`].
    HoldersAt { address: Address },
    /// Answered with [`Loaded::Mailbox`].
    Mailbox { holder: Holder },
    /// The mailbox of everybody whose mail this is. Answered with [`Loaded::Mailboxes`].
    Mailboxes { of: MailOf },
    /// Answered with [`Loaded::Messages`], in this order.
    Messages { ids: Vec<MessageId> },
    /// Answered with [`Loaded::Summaries`], in this order.
    Summaries { ids: Vec<MessageId> },
    /// Answered with [`Loaded::Safehouses`].
    Safehouses { filter: ListFilter },
    /// Answered with [`Loaded::Safehouse`].
    Safehouse { named: Reference },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    SentBefore(Option<Box<Message>>),
    ToSend(Box<ToSend>),
    /// The one of the newest message last.
    Holders(Vec<Holder>),
    Mailbox(Mailbox),
    Mailboxes(Vec<Mailbox>),
    Messages(Vec<LoadedMessage>),
    Summaries(Vec<LoadedSummary>),
    Safehouses(Vec<InList>),
    Safehouse(Option<Box<Safehouse>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToSend {
    pub book: Option<MailBook>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadedSummary {
    Read(MessageSummary),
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
    /// Whether it was sent before is looked at first: nothing that fails later may say that nothing was sent.
    BeforeSending(Unsent),
    /// Nobody has the address now. Whoever had it last may be called something else.
    ToFind(Sending),
    ToSend(Sending),
    KeepSent {
        request: RequestId,
        sent: Sent,
        moved: Moved,
        by: Writer,
        mine: Mine,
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
        left: Left,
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
        mine: MyMailbox,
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

/// The messages that wait for me, and the safehouses of those that cannot be read.
#[derive(Debug)]
struct Waits {
    messages: Vec<MessageSummary>,
    unreadable: BTreeSet<SafehouseId>,
}

/// My mailbox, with what I am called.
#[derive(Debug)]
struct MyMailbox {
    me: Address,
    mailbox: Mailbox,
}

/// What is left to do in each safehouse.
type Left = BTreeMap<SafehouseId, LeftIn>;

#[derive(Debug, Default)]
struct LeftIn {
    unread: usize,
    /// The oldest one, with its position.
    open_question: Option<(u64, MessageId)>,
    waits: bool,
}

#[derive(Debug)]
struct Unsent {
    message: SendMessage,
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
}

#[derive(Debug)]
struct Sending {
    message: SendMessage,
    from: Address,
    by: Writer,
    to: Result<Recipient, FindAddressError>,
    /// The senders whose workspace ended are found in it.
    addresses: AddressBook,
}

/// Whom a message goes to, and what they are called now.
#[derive(Debug)]
struct Recipient {
    holder: Holder,
    address: Address,
}

#[derive(Debug)]
struct Checking {
    check: CheckMail,
    address: Address,
    holder: Holder,
}

/// Whether a request was handed these messages before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    Before,
    New,
}

#[derive(Debug)]
struct Listing {
    /// What was asked for, in full.
    address: Address,
    of: MailOf,
    only: BTreeSet<Only>,
    most: usize,
    /// Why nobody has the address now. It may have mail all the same.
    missing: Option<FindAddressError>,
}

#[derive(Debug)]
enum Reader {
    /// I read everything that this daemon keeps.
    Everything,
    One(Holder),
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
            Step::Done(answer, said) => {
                outputs.extend(said);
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
            Request::Send(message) => begin_send(Unsent {
                message: *message,
                actor,
                addresses,
            }),
            Request::Check(check) => begin_check(actor, addresses, check),
            Request::List(list) => self.begin_list(actor, addresses, list),
            Request::Read(named) => begin_read(actor, addresses, named),
            Request::Mine => begin_mine(addresses),
        }
    }

    fn loaded(&mut self, stage: Stage, loaded: Loaded, now: DateTime<Utc>) -> Step {
        match (stage, loaded) {
            (Stage::BeforeSending(unsent), Loaded::SentBefore(before)) => match before {
                Some(before) => Step::done(Answer::Sent(sent_before(&before, &unsent.message))),
                None => send_new(unsent),
            },
            (Stage::ToFind(sending), Loaded::Holders(before)) => find_renamed(sending, &before),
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
            (Stage::ToList(listing), Loaded::Mailboxes(mailboxes)) => list(listing, &mailboxes),
            (
                Stage::List {
                    listing,
                    left,
                    among,
                },
                Loaded::Safehouses(safehouses),
            ) => Step::done(Answer::Listed(listed(listing, &left, &among, safehouses))),
            (Stage::ToRead { named, reader }, Loaded::Safehouse(safehouse)) => {
                Step::done(Answer::Read(read(&named, &reader, safehouse)))
            }
            (Stage::ToMine { addresses }, Loaded::Mailbox(mailbox)) => {
                mine_that_wait(&addresses, mailbox)
            }
            (Stage::MineThatWait { mine }, Loaded::Summaries(summaries)) => {
                mine_to_do(mine, summaries)
            }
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
        match (stage, saved) {
            (
                Stage::KeepSent {
                    sent,
                    moved,
                    by,
                    mine,
                    ..
                },
                Ok(()),
            ) => {
                if let Writer::Session { id } = by {
                    self.sends.entry(id).or_default().push_back(now);
                }
                let mut said = vec![
                    Output::Event(WalkieTalkieEvent::MessageSent(moved.clone())),
                    Output::Event(WalkieTalkieEvent::MessageArrived(moved)),
                ];
                if mine == Mine::Changed {
                    said.push(Output::MyMailChanged);
                }
                Step::Done(Answer::Sent(Ok(sent)), said)
            }
            (Stage::KeepRead { checking, checked }, Ok(())) => {
                let session = match &checking.holder {
                    Holder::Me => None,
                    Holder::Session { id } => Some(id),
                };
                let events = checked.messages.iter();
                let events = events.map(|handed| {
                    Output::Event(WalkieTalkieEvent::MessageHandedOver {
                        message: handed.message.id.clone(),
                        to: checked.address.clone(),
                        session: session.cloned(),
                        at: now,
                    })
                });
                let mut said: Vec<_> = events.collect();
                if checking.holder == Holder::Me {
                    said.push(Output::MyMailChanged);
                }
                Step::Done(Answer::Checked(Ok(checked)), said)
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

    /// Decides on a message that was not sent before.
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
            to,
            addresses,
        } = sending;
        let to = to.map_err(|error| SendError::Address { error })?;
        let sender = Holder::from(&by);
        if to.holder == sender {
            return Err(SendError::ToYourself {
                address: to.address,
            });
        }
        let goes_on = match &message.within {
            None => None,
            Some(id) => {
                let last = found.within.as_ref().and_then(|safehouse| {
                    let mut messages = safehouse.messages().rev();
                    let last = messages.find(|it| by == Writer::Me || it.concerns(&sender))?;
                    Some((safehouse, last.id.clone()))
                });
                Some(last.ok_or_else(|| SendError::NoSuchSafehouse {
                    safehouse: id.clone(),
                })?)
            }
        };
        let mut mailbox = (found.mailbox).unwrap_or_else(|| Mailbox::empty(to.holder.clone()));
        if let Writer::Session { id } = &by {
            let most = self.config.messages_in_a_safehouse;
            if (found.within.as_ref()).is_some_and(|safehouse| safehouse.count() >= most) {
                return Err(SendError::SafehouseFull { most });
            }
            self.check_sends(id, now)?;
            let most = self.config.entries_in_a_mailbox;
            if mailbox.entries().len() >= most {
                mailbox.drop_questions_of(|asker| addresses.is_gone(asker));
            }
            if to.holder != Holder::Me && mailbox.entries().len() >= most {
                return Err(SendError::MailboxFull {
                    address: to.address,
                    most,
                });
            }
        }
        let is_mine = sender == Holder::Me
            || to.holder == Holder::Me
            || (found.within.as_ref())
                .is_some_and(|safehouse| safehouse.messages().any(|it| it.concerns(&Holder::Me)));
        let book = match found.book {
            Some(book) => book.next(),
            None => MailBook {
                mark: self.fresh.clone(),
                last: NonZeroU64::MIN,
            },
        };
        let draft = Draft {
            id: MessageId::new(book.mark.clone(), book.last),
            from,
            by: by.clone(),
            to: to.address,
            holder: to.holder,
            typed_to: Some(message.to),
            body: message.body,
            request: message.request,
            sent_at: now,
        };
        let message = match goes_on {
            None => Safehouse::open(draft, message.says, message.subject),
            Some((safehouse, last)) => safehouse
                .go_on(&last, draft, message.says, message.subject)
                .map_err(|error| SendError::NoSuchSafehouse {
                    safehouse: error.safehouse,
                })?,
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
            request: message.request.clone(),
            sent: sent(&message),
            moved: moved(&message),
            by,
            mine: if is_mine {
                Mine::Changed
            } else {
                Mine::Untouched
            },
        };
        let changes = MailChanges {
            sent: Some(NewMessage { book, message }),
            mailboxes: vec![mailbox],
        };
        Ok(Step::Save(Box::new(stage), Box::new(changes)))
    }

    /// Whether `session` may send one more now.
    fn check_sends(&mut self, session: &SessionId, now: DateTime<Utc>) -> Result<(), SendError> {
        let within = self.config.sends_within;
        self.sends.retain(|_, sends| {
            // A clock that was set back leaves moments that are still to come: they would hold the session for as long.
            sends.retain(|sent| *sent <= now && now.signed_duration_since(sent) < within);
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
            taken += characters_of(&handed);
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
        Step::Save(
            Box::new(Stage::KeepRead { checking, checked }),
            Box::new(changes),
        )
    }

    /// `message` with as much of its body as one check has of it.
    fn shortened(&self, message: Message) -> HandedMessage {
        let beginning = message.body.beginning(self.config.body_characters);
        let characters = message.body.characters();
        HandedMessage {
            cut_of: (beginning.characters() < characters).then_some(characters),
            message: Message {
                body: beginning,
                ..message
            },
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
                let of = listing.of.clone();
                Step::Load(Box::new(Stage::ToList(listing)), Wanted::Mailboxes { of })
            }
            Err(error) => Step::done(Answer::Listed(Err(error))),
        }
    }

    fn mine_newest(&self, mine: MyMailbox, waits: Waits, to_do: Vec<InList>) -> Step {
        let filter = ListFilter {
            of: MailOf::Holder(Holder::Me),
            among: Among::All,
            // Those with something to do may be among the newest.
            most: self.config.newest_of_mine.saturating_add(to_do.len()),
        };
        let stage = Stage::MineNewest { mine, waits, to_do };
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
        let holder = holder(&actor);
        let (address, of, missing) = match list.of {
            Whose::Own => (own, MailOf::Holder(holder), None),
            Whose::Of { address, near } => {
                let book = addresses.map_err(|error| ListError::AddressesNotKnown {
                    reason: error.reason,
                })?;
                let near = workspace_of(&own).or(near);
                let (address, missing) = match book.find(&address, near.as_ref()) {
                    Ok(address) => (address, None),
                    Err(error) => match book.in_full(&address) {
                        Some(address) => (address, Some(error)),
                        None => return Err(ListError::Address { error }),
                    },
                };
                if address == own {
                    (address, MailOf::Holder(holder), None)
                } else if holder == Holder::Me {
                    let now = book.holder_at(&address);
                    let of = MailOf::Address {
                        address: address.clone(),
                        now,
                    };
                    (address, of, missing)
                } else {
                    return Err(ListError::NotYours { address });
                }
            }
        };
        Ok(Listing {
            address,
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
            Self::BeforeSending(Unsent { message, .. }) => {
                Answer::Sent(Err(SendError::EarlierNotRead {
                    request: message.request,
                    reason,
                }))
            }
            Self::ToFind(Sending {
                message: SendMessage { request, .. },
                ..
            })
            | Self::ToSend(Sending {
                message: SendMessage { request, .. },
                ..
            })
            | Self::KeepSent { request, .. } => {
                Answer::Sent(Err(SendError::NotKept { request, reason }))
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

fn holder(actor: &Actor) -> Holder {
    Holder::from(&writer(actor))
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

fn begin_send(unsent: Unsent) -> Step {
    let wanted = Wanted::SentBefore {
        by: writer(&unsent.actor),
        request: unsent.message.request.clone(),
    };
    Step::Load(Box::new(Stage::BeforeSending(unsent)), wanted)
}

fn writer(actor: &Actor) -> Writer {
    match actor {
        Actor::Me => Writer::Me,
        Actor::Session { id, .. } => Writer::Session { id: id.clone() },
    }
}

/// The first answer to a request that comes again, whatever became of the sender, the recipient and the limits since.
fn sent_before(before: &Message, message: &SendMessage) -> Result<Sent, SendError> {
    if is_the_same(before, message) {
        Ok(sent(before))
    } else {
        Err(SendError::RequestUsed {
            request: message.request.clone(),
        })
    }
}

fn send_new(unsent: Unsent) -> Step {
    let Unsent {
        message,
        actor,
        addresses,
    } = unsent;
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
    let absent = match &to {
        Ok(_) => None,
        Err(_) => addresses.absent(&message.to, near.as_ref()),
    };
    let sending = Sending {
        message,
        from,
        by: writer(&actor),
        to,
        addresses,
    };
    match absent {
        Some(address) => Step::Load(
            Box::new(Stage::ToFind(sending)),
            Wanted::HoldersAt { address },
        ),
        None => load_to_send(sending),
    }
}

fn load_to_send(sending: Sending) -> Step {
    let wanted = Wanted::ToSend {
        to: sending.to.as_ref().ok().map(|to| to.holder.clone()),
        within: sending.message.within.clone(),
    };
    Step::Load(Box::new(Stage::ToSend(sending)), wanted)
}

/// Sends to the last one of those who had the address `before`, when that session is called something else now.
fn find_renamed(sending: Sending, before: &[Holder]) -> Step {
    let renamed = before.last().and_then(|holder| {
        let address = sending.addresses.address_of(holder)?;
        let holder = holder.clone();
        Some(Recipient { holder, address })
    });
    load_to_send(Sending {
        to: renamed.map_or(sending.to, Ok),
        ..sending
    })
}

/// Whom mail to `typed` is for. A workspace has no session yet that gets its mail.
fn recipient(
    addresses: &AddressBook,
    typed: &str,
    near: Option<&WorkspaceAddress>,
) -> Result<Recipient, FindAddressError> {
    let address = addresses.find(typed, near)?;
    match addresses.holder_at(&address) {
        Some(holder) => Ok(Recipient { holder, address }),
        None => Err(FindAddressError::Unknown {
            address: typed.to_owned(),
            nearest: workspace_of(&address)
                .map(|workspace| addresses.sessions_in(&workspace))
                .unwrap_or_default(),
        }),
    }
}

/// Whether `message` is the one that was sent `before` with the same request.
///
/// The recipient is not looked up again: a short form can mean somebody else by now, or nobody.
fn is_the_same(before: &Message, message: &SendMessage) -> bool {
    let is_to_the_same = before.typed_to.as_ref() == Some(&message.to)
        || message.to.parse().is_ok_and(|to: Address| before.to == to);
    let opened = SafehouseId::opened_by(&before.id);
    before.subject == message.subject
        && before.body == message.body
        && before.kind == Kind::from(message.says.clone())
        && before.safehouse == *message.within.as_ref().unwrap_or(&opened)
        && is_to_the_same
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
        Kind::Note | Kind::Answer { .. } => Wants::Nothing,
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
            Kind::Answer { .. } => MovedKind::Answer,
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
    let holder = holder(&actor);
    let checking = Checking {
        check,
        address,
        holder: holder.clone(),
    };
    Step::Load(
        Box::new(Stage::ToCheck(checking)),
        Wanted::Mailbox { holder },
    )
}

/// As many characters as a message takes at most in what is printed of a check.
fn characters_of(handed: &HandedMessage) -> usize {
    let message = &handed.message;
    let options = match &message.kind {
        Kind::Question {
            options: Some(options),
        } => (options.iter().map(|it| AROUND_AN_OPTION + printed(it))).sum(),
        Kind::Question { options: None } | Kind::Note | Kind::Answer { .. } | Kind::Escalation => 0,
    };
    let id = message.id.to_string().len();
    let names = message.from.to_string().len() + message.to.to_string().len();
    // Its own ID stands there again when it is cut, and it may name the one that it answers, whose ID is as long.
    let around = AROUND_A_MESSAGE + names + 4 * id;
    around + printed(message.subject.as_str()) + printed(message.body.as_str()) + options
}

/// What is left to do in the safehouses of `mailboxes`.
fn left_in<'a>(mailboxes: impl IntoIterator<Item = &'a Mailbox>) -> Left {
    let mut left = Left::new();
    for entry in mailboxes.into_iter().flat_map(Mailbox::entries) {
        let left = left.entry(entry.safehouse.clone()).or_default();
        left.unread += usize::from(entry.read == Read::Unread);
        left.waits |= entry.waits();
        let is_older = (left.open_question.as_ref()).is_none_or(|(at, _)| entry.position < *at);
        if entry.wants == Wants::AnAnswer && is_older {
            left.open_question = Some((entry.position, entry.message.clone()));
        }
    }
    left
}

fn list(listing: Listing, mailboxes: &[Mailbox]) -> Step {
    let left = left_in(mailboxes);
    let holds = |only: &Only, left: &LeftIn| match only {
        Only::Unread => left.unread > 0,
        Only::Waiting => left.waits,
    };
    let among = if listing.only.is_empty() {
        Among::All
    } else {
        let asked = left.iter();
        let asked = asked.filter(|(_, left)| listing.only.iter().all(|only| holds(only, left)));
        Among::Only(asked.map(|(id, _)| id.clone()).collect())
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
        left,
        among,
    };
    Step::Load(Box::new(stage), Wanted::Safehouses { filter })
}

fn listed(
    listing: Listing,
    left: &Left,
    among: &Among,
    kept: Vec<InList>,
) -> Result<ListedSafehouses, ListError> {
    if kept.is_empty()
        && let Some(error) = listing.missing
    {
        return Err(ListError::Address { error });
    }
    let mut kept: Vec<_> = kept
        .into_iter()
        .filter(|it| match among {
            Among::All => true,
            Among::Only(ids) => ids.contains(id_of(it)),
        })
        .collect();
    let more = kept.len() > listing.most;
    kept.truncate(listing.most);
    let mut safehouses = Vec::new();
    let mut unreadable = Vec::new();
    for place in kept {
        match place {
            InList::Safehouse(safehouse) => safehouses.push(with_left(left, safehouse)),
            InList::Unreadable { id } => unreadable.push(id),
        }
    }
    Ok(ListedSafehouses {
        of: listing.address,
        safehouses,
        unreadable,
        more,
    })
}

fn id_of(place: &InList) -> &SafehouseId {
    match place {
        InList::Safehouse(safehouse) => &safehouse.id,
        InList::Unreadable { id } => id,
    }
}

/// `safehouse` with what is `left` to do in it.
fn with_left(left: &Left, safehouse: KeptSafehouse) -> ListedSafehouse {
    let left = left.get(&safehouse.id);
    let open = left.and_then(|it| it.open_question.as_ref());
    ListedSafehouse {
        unread: left.map_or(0, |it| it.unread),
        open_question: open.map(|(_, message)| message.clone()),
        safehouse,
    }
}

fn begin_mine(addresses: Result<AddressBook, AddressesError>) -> Step {
    match addresses {
        Ok(addresses) => Step::Load(
            Box::new(Stage::ToMine { addresses }),
            Wanted::Mailbox { holder: Holder::Me },
        ),
        Err(AddressesError { reason }) => {
            Step::done(Answer::Mine(Err(MyMailError::AddressesNotKnown { reason })))
        }
    }
}

fn mine_that_wait(addresses: &AddressBook, mailbox: Mailbox) -> Step {
    let entries = mailbox.entries().iter();
    let waits = entries.filter(|it| it.waits() && !addresses.is_gone(&it.from));
    let ids = waits.map(|it| it.message.clone()).collect();
    let mine = MyMailbox {
        me: addresses.my_address(),
        mailbox,
    };
    Step::Load(
        Box::new(Stage::MineThatWait { mine }),
        Wanted::Summaries { ids },
    )
}

fn mine_to_do(mine: MyMailbox, summaries: Vec<LoadedSummary>) -> Step {
    let mut waits = Waits {
        messages: Vec::new(),
        unreadable: BTreeSet::new(),
    };
    for summary in summaries {
        match summary {
            LoadedSummary::Read(summary) => waits.messages.push(summary),
            LoadedSummary::Unreadable { id } => {
                let mut entries = mine.mailbox.entries().iter();
                let entry = entries.find(|it| it.message == id);
                waits
                    .unreadable
                    .extend(entry.map(|it| it.safehouse.clone()));
            }
        }
    }
    let entries = mine.mailbox.entries().iter();
    let ids: BTreeSet<_> = entries.map(|it| it.safehouse.clone()).collect();
    let filter = ListFilter {
        of: MailOf::Holder(Holder::Me),
        most: ids.len(),
        among: Among::Only(ids),
    };
    Step::Load(
        Box::new(Stage::MineToDo { mine, waits }),
        Wanted::Safehouses { filter },
    )
}

fn my_mail(
    mine: MyMailbox,
    waits: Waits,
    to_do: Vec<InList>,
    newest: Vec<InList>,
    most: usize,
) -> MyMail {
    let ids: BTreeSet<_> = to_do.iter().map(|it| id_of(it).clone()).collect();
    let others = newest.into_iter().filter(|it| !ids.contains(id_of(it)));
    let left = left_in([&mine.mailbox]);
    let mut mine = MyMail {
        unread: mine.mailbox.unread().count(),
        me: mine.me,
        waits: waits.messages,
        safehouses: Vec::new(),
        unreadable: waits.unreadable,
    };
    for place in to_do.into_iter().chain(others.take(most)) {
        match place {
            InList::Safehouse(safehouse) => mine.safehouses.push(with_left(&left, safehouse)),
            InList::Unreadable { id } => drop(mine.unreadable.insert(id)),
        }
    }
    mine
}

fn begin_read(
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
    named: Reference,
) -> Step {
    let reader = match actor {
        Actor::Me => Reader::Everything,
        Actor::Session { .. } => match address_of(&actor, &addresses) {
            Ok(_) => Reader::One(holder(&actor)),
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
        Reader::One(holder) => message.concerns(holder),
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
