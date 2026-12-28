//! The mail of a daemon as a state machine.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{
    Address, MailMark, MessageId, SafehouseId, SessionAddress, SessionId, WorkspaceAddress,
};

use crate::addresses::{AddressBook, AddressesError, FindAddressError, SessionStands};
use crate::contracts::{
    Among, InList, KeptSafehouse, ListFilter, MailBook, MailChanges, MailOf, MailStoreError,
    NewMessage,
};
use crate::events::{Moved, MovedKind, WalkieTalkieEvent};
use crate::mailbox::{Entry, Mailbox, Read, Wants};
use crate::message::{
    Comes, Draft, Holder, Kind, Message, MessageSummary, Reader, Safehouse, Says, Writer,
    is_question_to,
};
use crate::requests::{
    Actor, Answer, AskQuestion, CheckError, CheckMail, CheckedMail, HandedMessage, ListError,
    ListSafehouses, ListedSafehouse, ListedSafehouses, MyMail, MyMailError, Only, Reaches,
    ReadError, ReadSafehouse, Reference, ReplyToMessage, Request, SendError, SendMessage, Sent,
    Then, Whose,
};
use crate::text::{RequestId, printed};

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
    /// Answered with [`Loaded::Summaries`], in this order.
    Summaries { ids: Vec<MessageId> },
    /// Answered with [`Loaded::Safehouses`].
    Safehouses { filter: ListFilter },
    /// The safehouse, or that of the message, as far as it is there for `reader`: one of somebody else is not, also when
    /// it cannot be read. Answered with [`Loaded::Safehouse`].
    Safehouse { named: Reference, reader: Reader },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    SentBefore(Option<Box<Message>>),
    ToSend(Box<ToSend>),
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
    /// The one of whoever it goes to.
    pub mailbox: Mailbox,
    pub asked: Option<Mailbox>,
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
    Read(Box<MessageSummary>),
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
    /// Which safehouse the message is in that is replied to.
    ToReply(Replying),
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
        handing: Handing,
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
    writes: Writes,
    actor: Actor,
    addresses: Result<AddressBook, AddressesError>,
}

/// What somebody wants to send.
#[derive(Debug)]
enum Writes {
    Message(SendMessage),
    Reply(ReplyToMessage),
}

impl Writes {
    fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::Reply(reply) => &reply.request,
        }
    }
}

#[derive(Debug)]
struct Replying {
    reply: ReplyToMessage,
    from: Address,
    by: Writer,
    addresses: AddressBook,
}

/// What is sent, once it is known what it goes on from.
#[derive(Debug)]
enum Written {
    Message(SendMessage),
    Reply {
        reply: ReplyToMessage,
        to: MessageId,
        safehouse: Box<Safehouse>,
        /// Who was asked, when it answers a question.
        asked: Option<Holder>,
    },
}

impl Written {
    fn request(&self) -> &RequestId {
        match self {
            Self::Message(message) => &message.request,
            Self::Reply { reply, .. } => &reply.request,
        }
    }
}

#[derive(Debug)]
struct Sending {
    written: Written,
    from: Address,
    by: Writer,
    to: Recipient,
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

/// What one check hands over, as far as it was read.
#[derive(Debug)]
struct Handing {
    again: Again,
    /// The characters of the messages.
    taken: usize,
    messages: Vec<HandedMessage>,
    unreadable: Vec<MessageId>,
    /// Those after them, which are read while there is room.
    next: Vec<MessageId>,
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
                writes: Writes::Message(*message),
                actor,
                addresses,
            }),
            Request::Ask(question) => match actor {
                Actor::Me => Step::done(Answer::Sent(Err(SendError::NotASession))),
                Actor::Session { .. } => begin_send(Unsent {
                    writes: Writes::Message(as_message(*question)),
                    actor,
                    addresses,
                }),
            },
            Request::Reply(reply) => begin_send(Unsent {
                writes: Writes::Reply(*reply),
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
                Some(before) => Step::done(Answer::Sent(sent_before(&before, &unsent))),
                None => send_new(unsent).unwrap_or_else(refused),
            },
            (Stage::ToReply(replying), Loaded::Safehouse(safehouse)) => {
                reply_in(replying, safehouse).unwrap_or_else(refused)
            }
            (Stage::ToSend(sending), Loaded::ToSend(found)) => {
                let step = self.send(sending, *found, now);
                step.unwrap_or_else(refused)
            }
            (Stage::ToCheck(checking), Loaded::Mailbox(mailbox)) => {
                self.hand_over(checking, mailbox)
            }
            (
                Stage::ToHandOver {
                    checking,
                    mailbox,
                    handing,
                },
                Loaded::Messages(messages),
            ) => self.handed_over(checking, mailbox, handing, messages),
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
            written,
            from,
            by,
            to,
            addresses,
        } = sending;
        let sender = Holder::from(&by);
        if to.holder == sender {
            return Err(SendError::ToYourself {
                address: to.address,
            });
        }
        let (writes, goes_on) = match written {
            Written::Message(message) => {
                let goes_on = match &message.within {
                    None => None,
                    Some(id) => {
                        let last = found.within.and_then(|safehouse| {
                            let last = safehouse
                                .messages()
                                .rev()
                                .find(|it| Reader::from(&by).sees(it));
                            let last = last?.id.clone();
                            Some((safehouse, last))
                        });
                        Some(last.ok_or_else(|| SendError::NoSuchSafehouse {
                            safehouse: id.clone(),
                        })?)
                    }
                };
                (Writes::Message(message), goes_on)
            }
            Written::Reply {
                reply,
                to,
                safehouse,
                ..
            } => (Writes::Reply(reply), Some((*safehouse, to))),
        };
        let within = goes_on.as_ref().map(|(safehouse, _)| safehouse);
        let mut mailbox = found.mailbox;
        let before = within.map_or(0, Safehouse::count);
        let is_mine = sender == Holder::Me
            || to.holder == Holder::Me
            || within
                .is_some_and(|safehouse| safehouse.messages().any(|it| it.concerns(&Holder::Me)));
        let book = match found.book {
            Some(book) => book.next(),
            None => MailBook {
                mark: self.fresh.clone(),
                last: NonZeroU64::MIN,
            },
        };
        let draft = |request, typed_to, body| Draft {
            id: MessageId::new(book.mark.clone(), book.last),
            from,
            by: by.clone(),
            to: to.address,
            holder: to.holder,
            typed_to,
            body,
            request,
            sent_at: now,
        };
        let message = match (writes, goes_on) {
            (Writes::Message(message), goes_on) => {
                let draft = draft(message.request, Some(message.to), message.body);
                match goes_on {
                    None => Safehouse::open(draft, message.says, message.subject),
                    Some((safehouse, last)) => safehouse
                        .go_on(&last, draft, message.says, message.subject)
                        .map_err(|error| SendError::NoSuchSafehouse {
                            safehouse: error.safehouse,
                        })?,
                }
            }
            (Writes::Reply(reply), Some((safehouse, to))) => safehouse
                .answer(&to, draft(reply.request, None, reply.body.into()))
                .map_err(|_| SendError::NoSuchMessage {
                    message: reply.message,
                })?,
            (Writes::Reply(reply), None) => {
                return Err(SendError::NoSuchMessage {
                    message: reply.message,
                });
            }
        };
        if let Writer::Session { id } = &by {
            // Whoever took a question gets its answer: without it, the question would stay open for ever.
            let closes = matches!(
                message.kind,
                Kind::Answer {
                    comes: Comes::First
                }
            );
            let most = self.config.messages_in_a_safehouse;
            if before >= most && !closes {
                return Err(SendError::SafehouseFull { most });
            }
            self.check_sends(id, now)?;
            let most = self.config.entries_in_a_mailbox;
            if mailbox.entries().len() >= most {
                mailbox.drop_questions_of(|asker| addresses.is_gone(asker));
            }
            let is_full = mailbox.entries().len() >= most;
            if is_full && message.holder != Holder::Me && !closes {
                return Err(SendError::MailboxFull {
                    address: message.to,
                    most,
                });
            }
        }
        mailbox.receive(Entry {
            message: message.id.clone(),
            safehouse: message.safehouse.clone(),
            from: message.from.clone(),
            position: book.last.get(),
            read: Read::Unread,
            wants: wants(&message.kind),
        });
        let mut mailboxes = vec![mailbox];
        let sent = sent(&message, &addresses);
        if let (Some(question), Some(mut asked)) = (&sent.closes, found.asked) {
            asked.close(question);
            mailboxes.push(asked);
        }
        let stage = Stage::KeepSent {
            request: message.request.clone(),
            sent,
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
            mailboxes,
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
                let unread = mailbox.unread().map(|it| it.message.clone());
                (unread.collect(), Again::New)
            }
        };
        let handing = Handing {
            again,
            taken: 0,
            messages: Vec::new(),
            unreadable: Vec::new(),
            next: ids,
        };
        self.hand_over_next(checking, mailbox, handing)
    }

    /// Reads the next messages, or answers when there are none.
    fn hand_over_next(&self, checking: Checking, mailbox: Mailbox, mut handing: Handing) -> Step {
        if handing.next.is_empty() {
            return self.handed_all(checking, mailbox, handing);
        }
        let ids = match handing.again {
            Again::Before => std::mem::take(&mut handing.next),
            Again::New => {
                // More than these are never handed over, however short they are.
                let most = self.characters(&checking.check) / AROUND_A_MESSAGE + 1;
                let after = handing.next.split_off(most.min(handing.next.len()));
                std::mem::replace(&mut handing.next, after)
            }
        };
        let stage = Stage::ToHandOver {
            checking,
            mailbox,
            handing,
        };
        Step::Load(Box::new(stage), Wanted::Messages { ids })
    }

    fn characters(&self, check: &CheckMail) -> usize {
        check.characters.min(self.config.check_characters)
    }

    fn handed_over(
        &self,
        checking: Checking,
        mailbox: Mailbox,
        mut handing: Handing,
        loaded: Vec<LoadedMessage>,
    ) -> Step {
        let room = self.characters(&checking.check);
        for loaded in loaded {
            let message = match loaded {
                LoadedMessage::Read(message) => *message,
                LoadedMessage::Unreadable { id } => {
                    handing.unreadable.push(id);
                    continue;
                }
            };
            let handed = self.shortened(message);
            handing.taken += characters_of(&handed);
            let is_full = handing.taken > room && !handing.messages.is_empty();
            if handing.again == Again::New && is_full {
                return self.handed_all(checking, mailbox, handing);
            }
            handing.messages.push(handed);
        }
        // Those that cannot be read stay in front, and never keep the ones after them from coming.
        self.hand_over_next(checking, mailbox, handing)
    }

    /// Answers a check with what there is to hand over, once it was kept that it was.
    fn handed_all(&self, checking: Checking, mut mailbox: Mailbox, handing: Handing) -> Step {
        let Handing {
            again,
            messages,
            mut unreadable,
            ..
        } = handing;
        let ids: BTreeSet<_> = messages.iter().map(|it| &it.message.id).collect();
        let unread: BTreeSet<_> = unreadable.iter().collect();
        let is_left = |id: &MessageId| !ids.contains(id) && !unread.contains(id);
        let left = mailbox.unread().filter(|it| is_left(&it.message)).count();
        let ids: Vec<_> = messages.iter().map(|it| it.message.id.clone()).collect();
        let named = self.config.unreadable_named;
        let more_unreadable = unreadable.len().saturating_sub(named);
        unreadable.truncate(named);
        let checked = CheckedMail {
            address: checking.address.clone(),
            messages,
            unreadable,
            more_unreadable,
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
        let not_read = |request, reason| match error {
            // It is read before anything is kept, and is as damaged the next time.
            MailStoreError::Unreadable { .. } => SendError::NotRead { reason },
            MailStoreError::Unavailable { .. } => SendError::NotKept { request, reason },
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

fn refused(error: SendError) -> Step {
    Step::done(Answer::Sent(Err(error)))
}

/// The message that `question` is.
fn as_message(question: AskQuestion) -> SendMessage {
    SendMessage {
        request: question.request,
        to: question.to,
        near: None,
        says: Says::Question {
            options: question.options,
        },
        subject: question.question.subject,
        body: question.question.body,
        within: None,
    }
}

fn begin_send(unsent: Unsent) -> Step {
    let wanted = Wanted::SentBefore {
        by: writer(&unsent.actor),
        request: unsent.writes.request().clone(),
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
fn sent_before(before: &Message, unsent: &Unsent) -> Result<Sent, SendError> {
    let is_the_same = match &unsent.writes {
        Writes::Message(message) => is_the_same(before, message),
        Writes::Reply(reply) => is_the_same_reply(before, reply),
    };
    if !is_the_same {
        return Err(SendError::RequestUsed {
            request: unsent.writes.request().clone(),
        });
    }
    Ok(match &unsent.addresses {
        Ok(addresses) => sent(before, addresses),
        Err(_) => sent_to_whoever_was_there(before),
    })
}

fn send_new(unsent: Unsent) -> Result<Step, SendError> {
    let Unsent {
        writes,
        actor,
        addresses,
    } = unsent;
    let from = address_of(&actor, &addresses).map_err(|no| match no {
        NoSender::NoAddress => SendError::NoAddress,
        NoSender::AddressesNotKnown { reason } => SendError::AddressesNotKnown { reason },
    })?;
    let addresses = addresses.map_err(|error| SendError::AddressesNotKnown {
        reason: error.reason,
    })?;
    let by = writer(&actor);
    let message = match writes {
        Writes::Message(message) => message,
        Writes::Reply(reply) => {
            let wanted = Wanted::Safehouse {
                named: reply.message.clone().into(),
                reader: Reader::from(&by),
            };
            let replying = Replying {
                reply,
                from,
                by,
                addresses,
            };
            return Ok(Step::Load(Box::new(Stage::ToReply(replying)), wanted));
        }
    };
    let near = workspace_of(&from).or_else(|| message.near.clone());
    let to = recipient(&addresses, &message.to, near.as_ref())
        .map_err(|error| SendError::Address { error })?;
    Ok(load_to_send(Sending {
        written: Written::Message(message),
        from,
        by,
        to,
        addresses,
    }))
}

/// Sends a reply to a message of `safehouse`, to whoever wrote that, or to whom the replier wrote it themselves.
fn reply_in(replying: Replying, safehouse: Option<Box<Safehouse>>) -> Result<Step, SendError> {
    let Replying {
        reply,
        from,
        by,
        addresses,
    } = replying;
    let no_such_message = || SendError::NoSuchMessage {
        message: reply.message.clone(),
    };
    let safehouse = safehouse.ok_or_else(no_such_message)?;
    let reader = Reader::from(&by);
    let message = (safehouse.messages())
        .find(|it| reply.message.names(&it.id) && reader.sees(it))
        .ok_or_else(no_such_message)?;
    let (holder, last) = if message.by == by {
        (message.holder.clone(), &message.to)
    } else {
        (Holder::from(&message.by), &message.from)
    };
    let address = addresses
        .last_of(&holder, last)
        .map_err(|error| SendError::Address { error })?;
    let asked = is_question_to(message, &by).then(|| message.holder.clone());
    let written = Written::Reply {
        to: message.id.clone(),
        asked,
        reply,
        safehouse,
    };
    Ok(load_to_send(Sending {
        written,
        from,
        by,
        to: Recipient { holder, address },
        addresses,
    }))
}

fn load_to_send(sending: Sending) -> Step {
    let (asked, within) = match &sending.written {
        Written::Message(message) => (None, message.within.clone()),
        Written::Reply { asked, .. } => (asked.clone(), None),
    };
    let wanted = Wanted::ToSend {
        to: sending.to.holder.clone(),
        asked,
        within,
        reader: Reader::from(&sending.by),
    };
    Step::Load(Box::new(Stage::ToSend(sending)), wanted)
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
    let Some(typed_to) = &before.typed_to else {
        // It was a reply.
        return false;
    };
    let is_to_the_same =
        *typed_to == message.to || message.to.parse().is_ok_and(|to: Address| before.to == to);
    let opened = SafehouseId::opened_by(&before.id);
    before.subject.as_ref() == Some(&message.subject)
        && before.body == message.body
        && before.kind == Kind::from(message.says.clone())
        && before.safehouse == *message.within.as_ref().unwrap_or(&opened)
        && is_to_the_same
}

fn is_the_same_reply(before: &Message, reply: &ReplyToMessage) -> bool {
    let replied_to = before.in_reply_to.as_ref();
    before.typed_to.is_none()
        && replied_to.is_some_and(|it| reply.message.names(it))
        && before.body == *reply.body.as_body()
}

/// What is answered about `message`, by the `addresses` of now.
fn sent(message: &Message, addresses: &AddressBook) -> Sent {
    let sent = sent_to_whoever_was_there(message);
    let (Reaches::Session(session), Holder::Session { id }) = (&sent.reaches, &message.holder)
    else {
        return sent;
    };
    let reaches = match addresses.standing_of(id, session) {
        SessionStands::AtAnAddress | SessionStands::NotKnown => return sent,
        SessionStands::WithoutAddress => Reaches::SessionWithoutAddress(session.clone()),
        SessionStands::Ended => Reaches::SessionEnded(session.clone()),
    };
    Sent { reaches, ..sent }
}

/// What is answered about `message` when nobody knows whether its recipient is still there.
fn sent_to_whoever_was_there(message: &Message) -> Sent {
    Sent {
        closes: match message.kind {
            Kind::Answer {
                comes: Comes::First,
            } => message.in_reply_to.clone(),
            _ => None,
        },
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
    let asked_by = (message.asked_by()).map_or(0, |it| it.to_string().len());
    let names = message.from.to_string().len() + message.to.to_string().len() + asked_by;
    let subject = (message.subject.as_ref()).map_or(0, |it| printed(it.as_str()));
    // Its own ID stands there again when it is cut, and it may name the one that it answers, whose ID is as long.
    let around = AROUND_A_MESSAGE + names + 4 * id;
    around + subject + printed(message.body.as_str()) + options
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
            LoadedSummary::Read(summary) => waits.messages.push(*summary),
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
        reader: reader.clone(),
    };
    Step::Load(Box::new(stage), Wanted::Safehouse { named, reader })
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
    let messages = safehouse.messages().filter(|it| reader.sees(it));
    let messages: Vec<_> = messages.cloned().collect();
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
