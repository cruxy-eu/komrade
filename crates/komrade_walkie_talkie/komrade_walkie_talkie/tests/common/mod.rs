//! A daemon's mail over a store in memory, with some addresses.

// Each test binary compiles this module, and none uses all of it.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{MailMark, MessageId, SafehouseId};
use komrade_walkie_talkie::{
    Actor, AddressBook, AddressesError, AgentProcess, Answer, Arrived, AskQuestion, Asks, Body,
    CheckError, CheckMail, CheckedMail, Choices, Delivery, DeliveryError, DeliveryPrinted, Ended,
    Filed, HandedMail, HearError, HearMail, HeardMail, Input, KnownMail, KnownProject,
    KnownWorkspace, KnownWorkspaces, ListError, ListSafehouses, ListedSafehouses, Loaded,
    LoadedMailbox, LoadedMessage, MailBook, MailConfig, MailOf, MailStore, MailStoreError,
    MarkError, MarkRead, MemoryMailStore, MessageReference, Moment, MyMail, MyMailError, Only,
    Output, Placed, ReadError, ReadSafehouse, Reference, ReplyBody, ReplyToMessage, Request,
    RequestId, Says, Scope, SendError, SendMessage, Sent, SettleQuestion, Settles, Sought, Speaks,
    Stands, Subject, TakeDelivery, Takes, Then, Ticket, ToSend, Turn, WalkieTalkie,
    WalkieTalkieEvent, Wanted, Whose, Why,
};

pub const API: &str = "claude@kp/0.19/api";
pub const MAIN: &str = "claude@kp/0.19/main";
pub const REVIEWER: &str = "reviewer@kp/0.19/main";

/// What a question says that gives two answers to choose from, and no more.
pub fn choosing(answers: [&str; 2]) -> Asks {
    Asks::choosing(Choices::new(&answers.map(|it| (it, None))).unwrap())
}

/// The ID of each session is the address that it has here, as [`agent`] has it.
pub fn workspace(address: &str, stands: Stands, sessions: &[&str]) -> KnownWorkspace {
    let sessions = sessions.iter().map(|name| {
        let id = format!("{name}@{address}");
        (name.parse().unwrap(), id.into())
    });
    KnownWorkspace {
        address: address.parse().unwrap(),
        placed: Placed::At(DateTime::UNIX_EPOCH),
        stands,
        sessions: sessions.collect(),
    }
}

pub fn project(name: &str, alias: &str, workspaces: KnownWorkspaces) -> KnownProject {
    KnownProject {
        name: name.parse().unwrap(),
        aliases: BTreeSet::from([alias.parse().unwrap()]),
        workspaces,
    }
}

/// `tom`, and the projects `kp` and `gadgets`. The main session of `kp/0.19/api` and that of `kp/0.19/main` are their
/// `claude`.
pub fn book() -> AddressBook {
    let (living, archived, removed) = (
        Stands::Living,
        Stands::Ended(Ended::Archived),
        Stands::Ended(Ended::Removed),
    );
    AddressBook {
        me: "tom".parse().unwrap(),
        projects: vec![
            project(
                "kp",
                "platform",
                KnownWorkspaces::Read(vec![
                    workspace("kp/0.19/api", living, &["claude"]),
                    workspace("kp/0.19/main", living, &["claude", "reviewer"]),
                    workspace("kp/0.20/main", living, &["claude"]),
                    workspace("kp/0.20/docs", living, &["writer"]),
                    workspace("kp/0.18/main", archived, &["claude"]),
                    workspace("kp/old", removed, &[]),
                ]),
            ),
            project(
                "gadgets",
                "gd",
                KnownWorkspaces::Read(vec![
                    workspace("gadgets/login", living, &["claude"]),
                    workspace("gadgets/docs", living, &["claude"]),
                ]),
            ),
        ],
        without_address: BTreeSet::new(),
        not_read: BTreeSet::new(),
        mains: BTreeMap::from([
            ("kp/0.19/api".parse().unwrap(), API.into()),
            ("kp/0.19/main".parse().unwrap(), MAIN.into()),
        ]),
    }
}

/// A project whose workspaces are not known now.
pub fn not_read() -> KnownProject {
    let reason = "its disk is not there".to_owned();
    project("far", "fr", KnownWorkspaces::NotRead { reason })
}

/// The agent of the session at `address`.
pub fn agent(address: &str) -> Actor {
    Actor::Session {
        id: address.into(),
        address: Some(address.parse().unwrap()),
    }
}

pub fn request_id(id: &str) -> RequestId {
    RequestId::new(&format!("request-{id}")).unwrap()
}

pub fn note(request: &str, to: &str, subject: &str) -> SendMessage {
    SendMessage {
        request: request_id(request),
        to: to.to_owned(),
        near: None,
        says: Says::Note,
        subject: Subject::new(subject).unwrap(),
        body: Body::default(),
        within: None,
    }
}

pub fn replying(request: &str, to: u64, body: &str) -> ReplyToMessage {
    ReplyToMessage {
        request: request_id(request),
        message: MessageReference::Id(message_id(to)),
        body: ReplyBody::new(body).unwrap(),
    }
}

pub fn taking_back(request: &str, question: u64, because: Option<&str>) -> SettleQuestion {
    SettleQuestion {
        request: request_id(request),
        question: MessageReference::Id(message_id(question)),
        settles: Settles::TakesBack {
            because: because.map(|it| Why::new(it).unwrap()),
        },
    }
}

pub fn went_on(request: &str, question: u64, with: &str) -> SettleQuestion {
    SettleQuestion {
        settles: Settles::WentOn {
            with: Why::new(with).unwrap(),
            took: None,
        },
        ..taking_back(request, question, None)
    }
}

pub fn checking(request: &str) -> CheckMail {
    CheckMail {
        request: request_id(request),
        sought: Sought::Unread,
        then: Then::MarkRead,
        characters: 24_000,
    }
}

pub fn process() -> AgentProcess {
    AgentProcess {
        run: "run-1".to_owned(),
        process: 4711,
    }
}

/// The mail that an agent is handed, when its turn is not held.
pub fn handed(delivery: Delivery) -> HandedMail {
    match delivery {
        Delivery::Mail(mail) => mail,
        Delivery::Unread(unread) => panic!("the turn is held: {unread:?}"),
    }
}

/// A hook that takes the mail of the agent, `order` after it started, in the turn of `prompt`.
pub fn at(moment: Moment, prompt: &str, order: u64) -> TakeDelivery {
    TakeDelivery {
        agent: process(),
        turn: Turn {
            conversation: "conversation-1".to_owned(),
            prompt: prompt.to_owned(),
        },
        moment,
        takes: Takes::Mail,
        order,
        characters: 9_000,
    }
}

pub fn message_id(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

pub fn safehouse_id(number: u64) -> SafehouseId {
    format!("sh-7f3a9c-{number}").parse().unwrap()
}

/// The numbers of the messages that were handed over.
pub fn numbers(checked: &CheckedMail) -> Vec<u64> {
    let messages = checked.messages.iter();
    messages.map(|it| it.message.id.number().get()).collect()
}

pub struct Mail {
    pub walkie_talkie: WalkieTalkie,
    pub store: MemoryMailStore,
    pub addresses: Result<AddressBook, AddressesError>,
    pub now: DateTime<Utc>,
    pub events: Vec<WalkieTalkieEvent>,
    /// Where each message was filed.
    pub filed: Vec<(u64, Filed)>,
    /// How often my mail was said to be another one.
    pub mine_changed: usize,
    /// Fails to read what this says.
    pub unreadable: fn(&Wanted) -> bool,
    /// What the store says of a save that went so.
    pub says_of_a_save: fn(Result<(), MailStoreError>) -> Result<(), MailStoreError>,
    /// Whether it is the agent of its session who takes its mail.
    pub speaks: Speaks,
    tickets: u64,
}

impl Mail {
    pub fn new() -> Self {
        Self::with(MailConfig::default())
    }

    pub fn with(config: MailConfig) -> Self {
        Self {
            walkie_talkie: WalkieTalkie::new(config, MailMark::new("7f3a9c").unwrap()),
            store: MemoryMailStore::new(),
            addresses: Ok(book()),
            now: DateTime::UNIX_EPOCH,
            events: Vec::new(),
            filed: Vec::new(),
            mine_changed: 0,
            unreadable: |_| false,
            says_of_a_save: |saved| saved,
            speaks: Speaks::ForTheAgent,
            tickets: 0,
        }
    }

    pub fn wait(&mut self, minutes: i64) {
        self.now += TimeDelta::minutes(minutes);
    }

    pub fn asked(&mut self, actor: Actor, request: Request) -> (Ticket, Vec<Output>) {
        self.tickets += 1;
        let ticket = Ticket(self.tickets);
        let input = Input::Asked {
            ticket,
            actor,
            addresses: self.addresses.clone(),
            request: Box::new(request),
        };
        (ticket, self.walkie_talkie.handle(input, self.now))
    }

    /// Reads and keeps what `outputs` say, and all that follows, and returns every answer.
    pub async fn carry_out(&mut self, outputs: Vec<Output>) -> Vec<(Ticket, Answer)> {
        let mut answers = Vec::new();
        let mut outputs = std::collections::VecDeque::from(outputs);
        while let Some(output) = outputs.pop_front() {
            let input = match output {
                Output::Load { ticket, wanted } if (self.unreadable)(&wanted) => Input::Loaded {
                    ticket,
                    loaded: Err(MailStoreError::Unavailable {
                        reason: "the disk is gone".to_owned(),
                    }),
                },
                Output::MyMailChanged => {
                    self.mine_changed += 1;
                    continue;
                }
                Output::Load { ticket, wanted } => Input::Loaded {
                    ticket,
                    loaded: load(&self.store, wanted).await,
                },
                Output::Save { ticket, changes } => Input::Saved {
                    ticket,
                    saved: (self.says_of_a_save)(self.store.save(&changes).await),
                },
                Output::Event(event) => {
                    self.events.push(event);
                    continue;
                }
                Output::Filed { position, filed } => {
                    self.filed.push((position, *filed));
                    continue;
                }
                Output::Answer { ticket, answer } => {
                    answers.push((ticket, answer));
                    continue;
                }
            };
            outputs.extend(self.walkie_talkie.handle(input, self.now));
        }
        answers
    }

    async fn ask(&mut self, actor: Actor, request: Request) -> Answer {
        let (_, outputs) = self.asked(actor, request);
        let mut answers = self.carry_out(outputs).await;
        assert_eq!(answers.len(), 1, "one request has one answer");
        answers.remove(0).1
    }

    pub async fn send(&mut self, actor: Actor, message: SendMessage) -> Result<Sent, SendError> {
        match self.ask(actor, Request::Send(Box::new(message))).await {
            Answer::Sent(sent) => sent,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn ask_question(
        &mut self,
        actor: Actor,
        question: AskQuestion,
    ) -> Result<Sent, SendError> {
        match self.ask(actor, Request::Ask(Box::new(question))).await {
            Answer::Sent(sent) => sent,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn reply(&mut self, actor: Actor, reply: ReplyToMessage) -> Result<Sent, SendError> {
        match self.ask(actor, Request::Reply(Box::new(reply))).await {
            Answer::Sent(sent) => sent,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn settle(
        &mut self,
        actor: Actor,
        settle: SettleQuestion,
    ) -> Result<Sent, SendError> {
        match self.ask(actor, Request::Settle(Box::new(settle))).await {
            Answer::Sent(sent) => sent,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn check(
        &mut self,
        actor: Actor,
        check: CheckMail,
    ) -> Result<CheckedMail, CheckError> {
        match self.ask(actor, Request::Check(check)).await {
            Answer::Checked(checked) => checked,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn look_for(&mut self, actor: Actor, sought: Sought) -> Result<Arrived, CheckError> {
        match self.ask(actor, Request::LookFor(sought)).await {
            Answer::LookedFor(looked) => looked,
            other => panic!("another answer: {other:?}"),
        }
    }

    /// Takes the mail of an agent with addresses as they are now.
    pub async fn take(
        &mut self,
        actor: Actor,
        take: TakeDelivery,
    ) -> Result<Delivery, DeliveryError> {
        let addresses = match &actor {
            Actor::Session { id, .. } => match self.walkie_talkie.mail_of(id) {
                KnownMail::NotKnown { addresses } => addresses,
                KnownMail::Nothing => panic!("nothing is unread, so nobody has to look"),
            },
            Actor::Me => Default::default(),
        };
        let request = Request::Take {
            take,
            speaks: self.speaks.clone(),
            addresses,
        };
        match self.ask(actor, request).await {
            Answer::Delivered(delivered) => delivered,
            other => panic!("another answer: {other:?}"),
        }
    }

    /// The hook that took a delivery with `taken` printed it by `order`.
    pub async fn printed(&mut self, actor: Actor, taken: u64, order: u64) {
        let printed = DeliveryPrinted {
            agent: process(),
            taken,
            order,
        };
        match self.ask(actor, Request::Printed(printed)).await {
            Answer::PrintedNoted => {}
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn list(
        &mut self,
        actor: Actor,
        of: Option<&str>,
        only: &[Only],
    ) -> Result<ListedSafehouses, ListError> {
        let list = ListSafehouses {
            of: of.map_or(Whose::Own, |address| Whose::Of {
                address: address.to_owned(),
                near: None,
            }),
            only: only.iter().copied().collect(),
            most: 2,
        };
        match self.ask(actor, Request::List(list)).await {
            Answer::Listed(listed) => listed,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn list_within(
        &mut self,
        actor: Actor,
        scope: Scope,
        only: &[Only],
    ) -> Result<ListedSafehouses, ListError> {
        let list = ListSafehouses {
            of: Whose::Within(scope),
            only: only.iter().copied().collect(),
            most: 10,
        };
        match self.ask(actor, Request::List(list)).await {
            Answer::Listed(listed) => listed,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn hear(&mut self, actor: Actor, hear: HearMail) -> Result<HeardMail, HearError> {
        match self.ask(actor, Request::Hear(hear)).await {
            Answer::Heard(heard) => heard,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn mark(&mut self, actor: Actor, mark: MarkRead) -> Result<(), MarkError> {
        match self.ask(actor, Request::Mark(mark)).await {
            Answer::Marked(marked) => marked,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn mine(&mut self) -> Result<MyMail, MyMailError> {
        match self.ask(Actor::Me, Request::Mine).await {
            Answer::Mine(mine) => mine,
            other => panic!("another answer: {other:?}"),
        }
    }

    pub async fn read(
        &mut self,
        actor: Actor,
        named: Reference,
    ) -> Result<ReadSafehouse, ReadError> {
        match self.ask(actor, Request::Read(named)).await {
            Answer::Read(read) => read,
            other => panic!("another answer: {other:?}"),
        }
    }
}

async fn load(store: &MemoryMailStore, wanted: Wanted) -> Result<Loaded, MailStoreError> {
    Ok(match wanted {
        Wanted::Page { scope, since, most } => Loaded::Page(store.page(&scope, since, most).await?),
        Wanted::SentBefore { by, request } => {
            Loaded::SentBefore(store.sent_with(&by, &request).await?.map(Box::new))
        }
        Wanted::ToSend {
            to,
            asked,
            within,
            reader,
        } => Loaded::ToSend(Box::new(ToSend {
            book: store.book().await?,
            mailbox: store.mailbox(&to).await?,
            asked: match asked {
                Some(asked) => Some(store.mailbox(&asked).await?),
                None => None,
            },
            within: match within {
                Some(id) => store.safehouse(&id, &reader).await?,
                None => None,
            },
        })),
        Wanted::Mailbox { holder } => Loaded::Mailbox(store.mailbox(&holder).await?),
        Wanted::Mailboxes { of } => {
            let holders = match of {
                MailOf::Holders(holders) => holders.into_iter().collect(),
                MailOf::Address { address, now } => {
                    let mut holders = store.holders_at(&address).await?;
                    holders.extend(now);
                    holders
                }
            };
            let mut mailboxes = Vec::new();
            for holder in holders {
                mailboxes.push(match store.mailbox(&holder).await {
                    Ok(mailbox) => LoadedMailbox::Read(mailbox),
                    Err(error @ MailStoreError::Unreadable { .. }) => {
                        let reason = error.to_string();
                        LoadedMailbox::Unreadable { holder, reason }
                    }
                    Err(error) => return Err(error),
                });
            }
            Loaded::Mailboxes(mailboxes)
        }
        Wanted::Messages { ids } => {
            let mut messages = Vec::new();
            for id in ids {
                messages.push(match store.message(&id).await {
                    Ok(Some(message)) => LoadedMessage::Read(Box::new(message)),
                    _ => LoadedMessage::Unreadable { id },
                });
            }
            Loaded::Messages(messages)
        }
        Wanted::Safehouses { filter } => Loaded::Safehouses(store.list(&filter).await?),
        Wanted::Safehouse { named, reader } => {
            let message = match named {
                Reference::Safehouse(id) => {
                    let safehouse = store.safehouse(&id, &reader).await?;
                    return Ok(Loaded::Safehouse(safehouse.map(Box::new)));
                }
                Reference::Message(id) => Some(id),
                Reference::Number(number) => {
                    let book = store.book().await?;
                    book.map(|MailBook { mark, .. }| komrade_kernel::MessageId::new(mark, number))
                }
            };
            let safehouse = match message {
                Some(id) => store.safehouse_of(&id, &reader).await?,
                None => None,
            };
            let safehouse = match safehouse {
                Some(id) => store.safehouse(&id, &reader).await?,
                None => None,
            };
            Loaded::Safehouse(safehouse.map(Box::new))
        }
    })
}
