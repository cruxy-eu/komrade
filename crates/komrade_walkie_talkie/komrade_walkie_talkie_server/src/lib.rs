//! The edge of the Walkie Talkie inside a daemon.
//!
//! One task owns the state machine, `komrade_walkie_talkie::WalkieTalkie`: it hands it one request at a time, reads and
//! keeps mail where it says so, and answers once that was kept. It binds the operations of
//! `komrade_walkie_talkie_api` to requests, and says who asks by the actor of the control plane alone.
//!
//! The live state is my own mailbox, which no session may follow. While somebody follows it, the task works it out again
//! after each request that changed something of it, and when the daemon says that [addresses](WalkieTalkieServer::addresses_changed)
//! are others: nobody waits any more in a workspace that ended.
//!
//! | Type | Is |
//! |---|---|
//! | [`WalkieTalkieContext`] | The parts the mail is handed: its store and its limits. |
//! | [`WalkieTalkieServer`] | The handle of the task: what the control server mounts. |
//! | [`WalkieTalkieEvents`] | What the mail tells without being asked, for the daemon to put on its bus. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio.
//! The mapping to the wire is sans-IO code.

mod wire;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::Utc;
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, MayFollow, Publisher, Reply, SnapshotError, SnapshotResult,
};
use komrade_kernel::MailMark;
use komrade_walkie_talkie::{
    AddressBook, Addresses, AddressesError, Answer, Input, Loaded, LoadedMessage, LoadedSummary,
    MailBook, MailConfig, MailOf, MailStore, MailStoreError, MailStores, Output, Reference,
    Request, Ticket, ToSend, WalkieTalkie, WalkieTalkieEvent, Wanted,
};
pub use komrade_walkie_talkie_api::WalkieTalkie as WalkieTalkieFeature;
use komrade_walkie_talkie_api::{MyMail, MyMailChange, WalkieTalkieOperation};
use tokio::sync::{mpsc, oneshot};

/// How long the other features have to say which addresses there are.
const ADDRESSES_WITHIN: Duration = Duration::from_secs(5);

/// The parts the mail of a daemon is handed.
pub trait WalkieTalkieContext: Send + Sync + 'static {
    /// The store of the mail: the archive of the daemon, of which the mail sees its own.
    type Stores: MailStores + 'static;

    fn stores(&self) -> &Self::Stores;

    fn config(&self) -> MailConfig {
        MailConfig::default()
    }
}

/// The mail inside a daemon: the handle of the task that owns it. A clone reaches the same task.
pub struct WalkieTalkieServer<A> {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<MyMailChange>>,
    is_followed: Arc<AtomicBool>,
    addresses: Arc<A>,
}

impl<A> Clone for WalkieTalkieServer<A> {
    fn clone(&self) -> Self {
        Self {
            messages: self.messages.clone(),
            publisher: Arc::clone(&self.publisher),
            is_followed: Arc::clone(&self.is_followed),
            addresses: Arc::clone(&self.addresses),
        }
    }
}

/// What the mail tells without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct WalkieTalkieEvents {
    events: mpsc::UnboundedReceiver<WalkieTalkieEvent>,
}

impl WalkieTalkieEvents {
    /// The next event. Waits until there is one, and is `None` once the mail is gone.
    pub async fn next(&mut self) -> Option<WalkieTalkieEvent> {
        self.events.recv().await
    }
}

/// What the task takes, one at a time.
enum Message {
    Request {
        actor: komrade_walkie_talkie::Actor,
        addresses: Result<AddressBook, AddressesError>,
        request: Box<Request>,
        reply: oneshot::Sender<Reply>,
    },
    Snapshot(oneshot::Sender<Option<Snapshot<MyMail>>>),
    /// My mailbox may be another one.
    Look,
}

impl<A: Addresses + 'static> WalkieTalkieServer<A> {
    /// Starts the task that owns the mail over `context`, on the runtime that the caller runs on.
    ///
    /// The `addresses` are not in the context, because other features know them. The first message that is ever kept gets
    /// the mark `fresh`, and those after it too. The snapshots of the live state name `run`, the run of the daemon.
    pub fn start<C: WalkieTalkieContext>(
        context: C,
        addresses: A,
        fresh: MailMark,
        run: RunId,
    ) -> (Self, WalkieTalkieEvents) {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        let is_followed = Arc::new(AtomicBool::new(false));
        let addresses = Arc::new(addresses);
        let task = Task {
            walkie_talkie: WalkieTalkie::new(context.config(), fresh),
            context,
            addresses: Arc::clone(&addresses),
            emitted,
            publisher: Arc::clone(&publisher),
            is_followed: Arc::clone(&is_followed),
            run,
            published: None,
            revision: Revision::INITIAL,
            tickets: 0,
        };
        tokio::spawn(task.run(inbox));
        let server = Self {
            messages,
            publisher,
            is_followed,
            addresses,
        };
        (server, WalkieTalkieEvents { events })
    }

    /// A workspace came or went, or a project: who waits for me may be others.
    pub fn addresses_changed(&self) {
        self.look();
    }

    fn look(&self) {
        if self.is_followed.load(Ordering::SeqCst) {
            // The task is gone when it failed, and then the publisher is closed.
            let _ = self.messages.send(Message::Look);
        }
    }
}

impl<A: Addresses + 'static> FeatureServer for WalkieTalkieServer<A> {
    type Feature = WalkieTalkieFeature;

    async fn carry_out(&self, actor: Actor, operation: WalkieTalkieOperation) -> Reply {
        let request = match wire::asked(operation) {
            Ok(request) => Box::new(request),
            Err(refused) => return refused,
        };
        let (reply, answered) = oneshot::channel();
        let asked = Message::Request {
            actor: wire::actor(actor),
            addresses: addresses_now(&*self.addresses).await,
            request,
            reply,
        };
        if self.messages.send(asked).is_err() {
            return Reply::unavailable();
        }
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    /// It is my mailbox, and what an agent may know of it is what it sent.
    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => MayFollow::No,
        }
    }

    async fn snapshot(&self) -> SnapshotResult<MyMail> {
        let (answer, answered) = oneshot::channel();
        if self.messages.send(Message::Snapshot(answer)).is_err() {
            return Err(SnapshotError::Unavailable.into());
        }
        let snapshot = answered.await.ok().flatten();
        snapshot.ok_or_else(|| SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<MyMailChange> {
        &self.publisher
    }

    fn followers_changed(&self, followers: usize) {
        let was_followed = self.is_followed.swap(followers > 0, Ordering::SeqCst);
        // What changed between the snapshot of the first follower and now was not published.
        if !was_followed {
            self.look();
        }
    }
}

async fn addresses_now(addresses: &impl Addresses) -> Result<AddressBook, AddressesError> {
    let known = tokio::time::timeout(ADDRESSES_WITHIN, addresses.now()).await;
    known.unwrap_or_else(|_| {
        Err(AddressesError {
            reason: "the daemon could not say in time".to_owned(),
        })
    })
}

/// Whether my mail may be another one after a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mine {
    Changed,
    Untouched,
}

struct Task<C, A> {
    walkie_talkie: WalkieTalkie,
    context: C,
    addresses: Arc<A>,
    emitted: mpsc::UnboundedSender<WalkieTalkieEvent>,
    publisher: Arc<Publisher<MyMailChange>>,
    is_followed: Arc<AtomicBool>,
    run: RunId,
    /// The live state as it was last published: none before anybody asked for it.
    published: Option<MyMail>,
    revision: Revision,
    tickets: u64,
}

impl<C: WalkieTalkieContext, A: Addresses> Task<C, A> {
    async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Message>) {
        let publisher = Arc::clone(&self.publisher);
        let _closing = publisher.close_on_drop();
        while let Some(message) = inbox.recv().await {
            match message {
                Message::Request {
                    actor,
                    addresses,
                    request,
                    reply,
                } => {
                    let (answer, my_mail) = self.ask(actor, addresses, *request).await;
                    let answer = answer.and_then(wire::answered);
                    let _ = reply.send(answer.unwrap_or_else(Reply::unavailable));
                    if my_mail == Mine::Changed && self.is_followed.load(Ordering::SeqCst) {
                        self.look().await;
                    }
                }
                Message::Snapshot(answer) => {
                    let _ = answer.send(self.look().await);
                }
                Message::Look => {
                    self.look().await;
                }
            }
        }
    }

    /// Works out my mailbox, publishes what is another one in it, and returns it. None when it cannot be read: what was
    /// published last stands.
    async fn look(&mut self) -> Option<Snapshot<MyMail>> {
        let addresses = addresses_now(&*self.addresses).await;
        let me = komrade_walkie_talkie::Actor::Me;
        let (answer, _) = self.ask(me, addresses, Request::Mine).await;
        let mine = match answer {
            Some(Answer::Mine(Ok(mine))) => wire::my_mail(mine),
            Some(Answer::Mine(Err(error))) => {
                tracing::warn!(%error, "my mailbox is not known now");
                return None;
            }
            _ => return None,
        };
        if let Some(published) = &self.published {
            for change in published.changes_to(&mine) {
                self.revision = self.revision.next();
                self.publisher.publish(self.revision, change);
            }
        }
        self.published = Some(mine.clone());
        Some(Snapshot {
            run: self.run,
            revision: self.revision,
            state: mine,
        })
    }

    /// Carries out `request` to its end: reads and keeps what the mail says, until it answers.
    async fn ask(
        &mut self,
        actor: komrade_walkie_talkie::Actor,
        addresses: Result<AddressBook, AddressesError>,
        request: Request,
    ) -> (Option<Answer>, Mine) {
        self.tickets += 1;
        let asked = Input::Asked {
            ticket: Ticket(self.tickets),
            actor,
            addresses,
            request: Box::new(request),
        };
        let mut outputs = VecDeque::from(self.walkie_talkie.handle(asked, Utc::now()));
        let (mut answered, mut mine) = (None, Mine::Untouched);
        while let Some(output) = outputs.pop_front() {
            let input = match output {
                Output::Load { ticket, wanted } => Input::Loaded {
                    ticket,
                    loaded: load(self.context.stores().mail(), wanted)
                        .await
                        .inspect_err(|error| tracing::warn!(%error, "mail was not read")),
                },
                Output::Save { ticket, changes } => {
                    let saved = self.context.stores().mail().save(&changes).await;
                    if let Err(error) = &saved {
                        tracing::error!(%error, "mail was not kept");
                    }
                    Input::Saved { ticket, saved }
                }
                Output::Event(event) => {
                    // Nobody may take the events: the mail goes on.
                    let _ = self.emitted.send(event);
                    continue;
                }
                Output::MyMailChanged => {
                    mine = Mine::Changed;
                    continue;
                }
                Output::Answer { answer, .. } => {
                    answered = Some(answer);
                    continue;
                }
            };
            outputs.extend(self.walkie_talkie.handle(input, Utc::now()));
        }
        (answered, mine)
    }
}

async fn load(store: &impl MailStore, wanted: Wanted) -> Result<Loaded, MailStoreError> {
    Ok(match wanted {
        Wanted::SentBefore { by, request } => {
            Loaded::SentBefore(store.sent_with(&by, &request).await?.map(Box::new))
        }
        Wanted::ToSend { to, within } => Loaded::ToSend(Box::new(ToSend {
            book: store.book().await?,
            mailbox: match to {
                Some(to) => Some(store.mailbox(&to).await?),
                None => None,
            },
            within: match within {
                Some(id) => store.safehouse(&id).await?,
                None => None,
            },
        })),
        Wanted::HoldersAt { address } => Loaded::Holders(store.holders_at(&address).await?),
        Wanted::Mailbox { holder } => Loaded::Mailbox(store.mailbox(&holder).await?),
        Wanted::Mailboxes { of } => {
            let holders = match of {
                MailOf::Holder(holder) => vec![holder],
                MailOf::Address { address, now } => {
                    let mut holders = store.holders_at(&address).await?;
                    holders.extend(now.filter(|now| !holders.contains(now)));
                    holders
                }
            };
            let mut mailboxes = Vec::with_capacity(holders.len());
            for holder in holders {
                mailboxes.push(store.mailbox(&holder).await?);
            }
            Loaded::Mailboxes(mailboxes)
        }
        Wanted::Messages { ids } => {
            let mut messages = Vec::with_capacity(ids.len());
            for id in ids {
                messages.push(match store.message(&id).await {
                    Ok(Some(message)) => LoadedMessage::Read(Box::new(message)),
                    Ok(None) => {
                        tracing::warn!(message = %id, "a message in a mailbox is not there");
                        LoadedMessage::Unreadable { id }
                    }
                    Err(error @ MailStoreError::Unreadable { .. }) => {
                        tracing::warn!(message = %id, %error, "a message in a mailbox cannot be read");
                        LoadedMessage::Unreadable { id }
                    }
                    Err(error @ MailStoreError::Unavailable { .. }) => return Err(error),
                });
            }
            Loaded::Messages(messages)
        }
        Wanted::Summaries { ids } => {
            let mut summaries = Vec::with_capacity(ids.len());
            for id in ids {
                summaries.push(match store.summary(&id).await {
                    Ok(Some(summary)) => LoadedSummary::Read(summary),
                    Ok(None) => {
                        tracing::warn!(message = %id, "a message in a mailbox is not there");
                        LoadedSummary::Unreadable { id }
                    }
                    Err(error @ MailStoreError::Unreadable { .. }) => {
                        tracing::warn!(message = %id, %error, "a message in a mailbox cannot be read");
                        LoadedSummary::Unreadable { id }
                    }
                    Err(error @ MailStoreError::Unavailable { .. }) => return Err(error),
                });
            }
            Loaded::Summaries(summaries)
        }
        Wanted::Safehouses { filter } => Loaded::Safehouses(store.list(&filter).await?),
        Wanted::Safehouse { named } => {
            let message = match named {
                Reference::Safehouse(id) => {
                    let safehouse = store.safehouse(&id).await?;
                    return Ok(Loaded::Safehouse(safehouse.map(Box::new)));
                }
                Reference::Message(id) => Some(id),
                Reference::Number(number) => {
                    let book = store.book().await?;
                    book.map(|MailBook { mark, .. }| komrade_kernel::MessageId::new(mark, number))
                }
            };
            let message = match message {
                Some(id) => store.message(&id).await?,
                None => None,
            };
            let safehouse = match message {
                Some(message) => store.safehouse(&message.safehouse).await?,
                None => None,
            };
            Loaded::Safehouse(safehouse.map(Box::new))
        }
    })
}
