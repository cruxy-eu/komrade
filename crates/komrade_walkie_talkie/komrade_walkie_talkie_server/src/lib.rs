//! The edge of the Walkie Talkie inside a daemon.
//!
//! One task owns the state machine, `komrade_walkie_talkie::WalkieTalkie`: it hands it every request as it comes, reads
//! and keeps mail where it says so, and answers whoever waits for a ticket. The state machine holds the only queue, so
//! nothing that is asked waits for anything but the requests before it. The task binds the operations of
//! `komrade_walkie_talkie_api` to requests, and says who asks by the actor of the control plane alone.
//!
//! The live state is my own mailbox, which no session may follow. While somebody follows it, the task works it out again
//! after each request that changed something of it, and when the daemon says that [addresses](WalkieTalkieServer::addresses_changed)
//! are others: I may be called something else.
//!
//! The subject `messages` says where the newest message of a scope is, to me alone. The task publishes that once a message
//! was kept, under a revision that is its position.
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

use std::collections::{BTreeMap, BTreeSet};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, MayFollow, Publisher, Reply, SnapshotError, SnapshotResult, SubjectPublisher,
    SubjectServer, SubjectSnapshotError, SubjectSnapshotResult,
};
use komrade_kernel::{MailMark, SessionAddress, SessionId};
use komrade_walkie_talkie::{
    AddressBook, Addresses, AddressesError, AgentProcess, Agents, Answer, Arrived, Delivery,
    DeliveryError, DeliveryPrinted, HearError, HearMail, Input, KnownMail, KnownWake, Loaded,
    LoadedMailbox, LoadedMessage, MailBook, MailConfig, MailOf, MailStore, MailStoreError,
    MailStores, Output, Reference, Request, Resting, Rests, SendError, SendMessage, Sent, Since,
    Sought, Speaks, TakeDelivery, Ticket, ToHear, ToSend, WaitToWake, Wake, WalkieTalkie,
    WalkieTalkieEvent, Wanted, Writer,
};
pub use komrade_walkie_talkie_api::WalkieTalkie as WalkieTalkieFeature;
use komrade_walkie_talkie_api::{
    Messages, MyMail, MyMailChange, Newest, NewestChange, Scope, WAITS_WITHIN,
    WalkieTalkieOperation,
};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::Instant;

/// How long the other features have to say which addresses there are, and who is an agent.
const ADDRESSES_WITHIN: Duration = Duration::from_secs(5);

/// How long the other features have to say whether an agent runs where a message went, which is kept by then. Whoever sent it
/// waits for the answer.
const AGENT_RUNS_WITHIN: Duration = Duration::from_secs(2);

/// How much news waits for one who waits. Whoever misses some looks again.
const NEWS: usize = 64;

/// The parts the mail of a daemon is handed.
pub trait WalkieTalkieContext: Send + Sync + 'static {
    /// The store of the mail: the archive of the daemon, of which the mail sees its own.
    type Stores: MailStores + 'static;

    fn stores(&self) -> &Self::Stores;

    fn config(&self) -> MailConfig {
        MailConfig::default()
    }

    /// How long one request waits for mail at most, which is no longer than [`WAITS_WITHIN`]. A client asks again.
    fn waits_within(&self) -> Duration {
        WAITS_WITHIN
    }
}

/// The mail inside a daemon: the handle of the task that owns it. A clone reaches the same task.
pub struct WalkieTalkieServer<A> {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<MyMailChange>>,
    is_followed: Arc<AtomicBool>,
    heard: SubjectPublisher<Messages>,
    listened_to: ListenedTo,
    addresses: Arc<A>,
    /// Who of those who wait for mail has to look again. It ends with the task.
    news: broadcast::Receiver<LookAgain>,
    waits_within: Duration,
    run: RunId,
}

impl<A> Clone for WalkieTalkieServer<A> {
    fn clone(&self) -> Self {
        Self {
            messages: self.messages.clone(),
            publisher: Arc::clone(&self.publisher),
            is_followed: Arc::clone(&self.is_followed),
            heard: self.heard.clone(),
            listened_to: self.listened_to.clone(),
            addresses: Arc::clone(&self.addresses),
            news: self.news.resubscribe(),
            waits_within: self.waits_within,
            run: self.run,
        }
    }
}

/// Who has to look again.
#[derive(Debug, Clone)]
enum LookAgain {
    Everybody,
    These(Vec<Writer>),
}

/// How a pause between two looks ended.
enum Paused {
    LookAgain,
    TimeIsOver,
    MailIsGone,
}

/// Pauses until there is `news` for `who`, or until the time is `over`.
async fn pause(news: &mut broadcast::Receiver<LookAgain>, who: &Writer, over: Instant) -> Paused {
    loop {
        match tokio::time::timeout_at(over, news.recv()).await {
            Ok(Ok(LookAgain::These(those))) if !those.contains(who) => {}
            Ok(Ok(LookAgain::These(_) | LookAgain::Everybody) | Err(RecvError::Lagged(_))) => {
                return Paused::LookAgain;
            }
            Ok(Err(RecvError::Closed)) => return Paused::MailIsGone,
            Err(_) => return Paused::TimeIsOver,
        }
    }
}

/// The agents that could not be woken for their mail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotWoken {
    /// Each with since when.
    pub all: Vec<(Resting, DateTime<Utc>)>,
    /// The sessions whose mail could not be read.
    pub not_known: BTreeSet<SessionId>,
}

/// A session that asks for its own mail, which its token proved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionAsks {
    pub id: SessionId,
    /// The one it has now, when it is in a workspace.
    pub address: Option<SessionAddress>,
}

/// The scopes that somebody follows. A clone holds the same ones.
#[derive(Clone, Default)]
struct ListenedTo(Arc<Mutex<BTreeSet<Scope>>>);

impl ListenedTo {
    fn scopes(&self) -> MutexGuard<'_, BTreeSet<Scope>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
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

/// What the task takes.
enum Message {
    Request {
        actor: komrade_walkie_talkie::Actor,
        addresses: Box<Result<AddressBook, AddressesError>>,
        request: Box<Request>,
        reply: oneshot::Sender<Answer>,
    },
    /// What is known of the mail of a session without reading any.
    MailOf {
        session: SessionId,
        reply: oneshot::Sender<KnownMail>,
    },
    /// What is known for whoever waits to wake the agent of a session.
    WaitsToWake {
        session: SessionId,
        wait: WaitToWake,
        reply: oneshot::Sender<Answer>,
    },
    CannotBeWoken {
        resting: Vec<Resting>,
        reply: oneshot::Sender<Answer>,
    },
    /// The agent of a session may do something else than before.
    AgentChanged(SessionId),
    Snapshot(SnapshotWanted),
    /// My mailbox may be another one.
    Look,
    /// Who reads what may be another one.
    AddressesChanged,
    SessionEnded(SessionId),
}

type SnapshotWanted = oneshot::Sender<Option<Snapshot<MyMail>>>;

impl<A: Addresses + Agents + 'static> WalkieTalkieServer<A> {
    /// Starts the task that owns the mail over `context`, on the runtime that the caller runs on.
    ///
    /// The `addresses`, which say who is an agent too, are not in the context, because other features know them. The
    /// first message that is ever kept gets the mark `fresh`, and those after it too. The snapshots of the live state
    /// name `run`, the run of the daemon.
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
        let heard = SubjectPublisher::new();
        let listened_to = ListenedTo::default();
        let addresses = Arc::new(addresses);
        let (tells, news) = broadcast::channel(NEWS);
        let waits_within = context.waits_within();
        let task = Task {
            walkie_talkie: WalkieTalkie::new(context.config(), fresh),
            context: Arc::new(context),
            addresses: Arc::clone(&addresses),
            emitted,
            tells,
            publisher: Arc::clone(&publisher),
            is_followed: Arc::clone(&is_followed),
            heard: heard.clone(),
            listened_to: listened_to.clone(),
            run,
            published: None,
            revision: Revision::INITIAL,
            tickets: 0,
            waiting: BTreeMap::new(),
            working: None,
            look: Look::default(),
            started: Instant::now(),
        };
        tokio::spawn(task.run(inbox));
        let server = Self {
            messages,
            publisher,
            is_followed,
            heard,
            listened_to,
            addresses,
            news,
            waits_within,
            run,
        };
        (server, WalkieTalkieEvents { events })
    }

    /// A workspace came or went, or a project, or a session has another address: who
    /// reads the mail of a workspace may be another one.
    pub fn addresses_changed(&self) {
        // The task is gone when it failed, and then nobody waits.
        let _ = self.messages.send(Message::AddressesChanged);
    }

    /// The turn of the agent of `session` ended, or something else of what it does is another one: whoever waits to wake it
    /// looks again.
    pub fn agent_changed(&self, session: SessionId) {
        let _ = self.messages.send(Message::AgentChanged(session));
    }

    /// Which of the `resting` agents mail waits for that is worth a turn, and nobody who would wake them. None when the
    /// mail does not run.
    pub async fn not_woken(&self, resting: Vec<Resting>) -> Option<NotWoken> {
        let (reply, answered) = oneshot::channel();
        let asked = Message::CannotBeWoken { resting, reply };
        self.messages.send(asked).ok()?;
        let Answer::CannotBeWoken(cannot_be) = answered.await.ok()? else {
            return None;
        };
        let mut not_woken = NotWoken::default();
        for (agent, since) in cannot_be {
            let actor = komrade_walkie_talkie::Actor::Session {
                id: agent.session.clone(),
                address: Some(agent.address.clone()),
            };
            let answer = self.ask(actor, Request::IsWorthATurn).await?;
            match answer {
                Answer::IsWorthATurn(Ok(true)) => not_woken.all.push((agent, since)),
                Answer::IsWorthATurn(Ok(false)) => {}
                _ => {
                    not_woken.not_known.insert(agent.session);
                }
            }
        }
        Some(not_woken)
    }

    /// The session `id` ended, and its record is gone.
    pub fn session_ended(&self, id: SessionId) {
        let _ = self.messages.send(Message::SessionEnded(id));
    }

    /// Sends `message` from me, for the host itself. None when the mail does not run.
    pub async fn send(&self, message: SendMessage) -> Option<Result<Sent, SendError>> {
        let request = Request::Send(Box::new(message));
        match self.ask(komrade_walkie_talkie::Actor::Me, request).await? {
            Answer::Sent(sent) => Some(sent),
            _ => None,
        }
    }

    /// What there is for the agent that says `take`, or none when the mail does not run. Without mail it asks nobody and
    /// reads nothing: each agent asks after each of its steps.
    pub async fn take_delivery(
        &self,
        session: SessionAsks,
        take: TakeDelivery,
    ) -> Option<Result<Delivery, DeliveryError>> {
        let SessionAsks { id, address } = session;
        let (reply, answered) = oneshot::channel();
        let asked = Message::MailOf {
            session: id.clone(),
            reply,
        };
        self.messages.send(asked).ok()?;
        let addresses = match (answered.await.ok()?, &address) {
            (KnownMail::Nothing, Some(address)) => {
                return Some(Ok(Delivery::nothing(address.clone().into())));
            }
            // It is refused, as one with no address.
            (KnownMail::Nothing, None) => Default::default(),
            (KnownMail::NotKnown { addresses }, _) => addresses,
        };
        // Both may wait for a disk, and one after the other the mail of everybody else would wait with them.
        let (speaks, book) = tokio::join!(
            speaks_now(&*self.addresses, &id, &take.agent),
            addresses_now(&*self.addresses)
        );
        let actor = komrade_walkie_talkie::Actor::Session { id, address };
        let request = Request::Take {
            take,
            speaks,
            addresses,
        };
        match self.ask_with(actor, book, request).await? {
            Answer::Delivered(delivered) => Some(delivered),
            _ => None,
        }
    }

    /// `sent`, with whether an agent runs where it went.
    async fn who_reads(&self, sent: Sent) -> Sent {
        let Some(reader) = &sent.reader else {
            return sent;
        };
        let runs = tokio::time::timeout(AGENT_RUNS_WITHIN, self.addresses.runs(reader)).await;
        match runs {
            Ok(runs) => sent.where_agent(&runs),
            Err(_) => sent,
        }
    }

    /// The hook that took a delivery printed it for its agent.
    async fn delivery_printed(
        &self,
        session: SessionAsks,
        printed: DeliveryPrinted,
    ) -> Option<Answer> {
        let SessionAsks { id, address } = session;
        let actor = komrade_walkie_talkie::Actor::Session { id, address };
        self.ask(actor, Request::Printed(printed)).await
    }

    fn look(&self) {
        if self.is_followed.load(Ordering::SeqCst) {
            // The task is gone when it failed, and then the publisher is closed.
            let _ = self.messages.send(Message::Look);
        }
    }

    /// The answer to `request`, which is none when the task is gone.
    async fn ask(&self, actor: komrade_walkie_talkie::Actor, request: Request) -> Option<Answer> {
        let addresses = addresses_now(&*self.addresses).await;
        self.ask_with(actor, addresses, request).await
    }

    async fn ask_with(
        &self,
        actor: komrade_walkie_talkie::Actor,
        addresses: Result<AddressBook, AddressesError>,
        request: Request,
    ) -> Option<Answer> {
        let (reply, answered) = oneshot::channel();
        let asked = Message::Request {
            actor,
            addresses: Box::new(addresses),
            request: Box::new(request),
            reply,
        };
        self.messages.send(asked).ok()?;
        Some(match answered.await.ok()? {
            Answer::Sent(Ok(sent)) => Answer::Sent(Ok(self.who_reads(sent).await)),
            answer => answer,
        })
    }

    /// Waits until the agent that began `wait` rests and has mail that is worth a turn, or until the time is over. None when
    /// the mail does not run.
    async fn wait_to_wake(
        &self,
        session: SessionAsks,
        wait: WaitToWake,
    ) -> Option<Result<Wake, DeliveryError>> {
        let over = Instant::now() + self.waits_within;
        let who = Writer::Session {
            id: session.id.clone(),
        };
        loop {
            // What comes while it looks has it look again.
            let mut news = self.news.resubscribe();
            match self.wake_now(&session, &wait).await? {
                Ok(Wake::NotYet) => {}
                known => return Some(known),
            }
            match pause(&mut news, &who, over).await {
                Paused::LookAgain => {}
                Paused::MailIsGone => return None,
                Paused::TimeIsOver => return Some(Ok(Wake::NotYet)),
            }
        }
    }

    async fn wake_now(
        &self,
        session: &SessionAsks,
        wait: &WaitToWake,
    ) -> Option<Result<Wake, DeliveryError>> {
        let SessionAsks { id, address } = session.clone();
        // Before anything is said of it: what an agent runs would take the place of the one that waits for the agent.
        let rests = match rests_now(&*self.addresses, &id, wait).await {
            Rests::Yes => Rests::Yes,
            Rests::No => Rests::No,
            Rests::ForAnother => return Some(Err(DeliveryError::NotItsAgent)),
            Rests::NotKnown { reason } => {
                return Some(Err(DeliveryError::AgentNotKnown { reason }));
            }
        };
        let (reply, answered) = oneshot::channel();
        let asked = Message::WaitsToWake {
            session: id.clone(),
            wait: wait.clone(),
            reply,
        };
        self.messages.send(asked).ok()?;
        let Answer::KnownWake(known) = answered.await.ok()? else {
            return None;
        };
        let addresses = match known {
            KnownWake::LetGo => return Some(Ok(Wake::LetGo)),
            KnownWake::NotKnown { addresses } if rests == Rests::Yes => addresses,
            KnownWake::NotKnown { .. } | KnownWake::Nothing => return Some(Ok(Wake::NotYet)),
        };
        let actor = komrade_walkie_talkie::Actor::Session { id, address };
        let request = Request::Wake {
            wait: wait.clone(),
            addresses,
        };
        match self.ask(actor, request).await? {
            Answer::Woken(woken) => Some(woken),
            _ => None,
        }
    }

    /// Looks for mail until it is there or the time is over. It takes none, so nothing is lost with whoever left.
    async fn wait_for(
        &self,
        actor: komrade_walkie_talkie::Actor,
        sought: Sought,
    ) -> Option<Answer> {
        let over = Instant::now() + self.waits_within;
        let who = match &actor {
            komrade_walkie_talkie::Actor::Me => Writer::Me,
            komrade_walkie_talkie::Actor::Session { id, .. } => Writer::Session { id: id.clone() },
        };
        loop {
            // What comes while it looks has it look again.
            let mut news = self.news.resubscribe();
            let looked = self
                .ask(actor.clone(), Request::LookFor(sought.clone()))
                .await?;
            if !matches!(looked, Answer::LookedFor(Ok(Arrived::NotYet))) {
                return Some(looked);
            }
            match pause(&mut news, &who, over).await {
                Paused::LookAgain => {}
                Paused::MailIsGone => return None,
                Paused::TimeIsOver => return Some(looked),
            }
        }
    }
}

impl<A: Addresses + Agents + 'static> FeatureServer for WalkieTalkieServer<A> {
    type Feature = WalkieTalkieFeature;

    async fn carry_out(&self, actor: Actor, operation: WalkieTalkieOperation) -> Reply {
        let asked = match wire::asked(operation) {
            Ok(asked) => asked,
            Err(refused) => return refused,
        };
        let answer = match (asked, actor) {
            (wire::Asked::Request(Request::LookFor(sought)), actor) => {
                self.wait_for(wire::actor(actor), sought).await
            }
            (wire::Asked::Request(request), actor) => self.ask(wire::actor(actor), request).await,
            (wire::Asked::Take(_) | wire::Asked::Printed(_), Actor::Me) => {
                Some(Answer::Delivered(Err(DeliveryError::NotASession)))
            }
            (wire::Asked::Wake(_), Actor::Me) => {
                Some(Answer::Woken(Err(DeliveryError::NotASession)))
            }
            (wire::Asked::Wake(wait), Actor::Session { id, address }) => {
                let woken = self.wait_to_wake(SessionAsks { id, address }, wait).await;
                woken.map(Answer::Woken)
            }
            (wire::Asked::Take(take), Actor::Session { id, address }) => {
                let delivered = self.take_delivery(SessionAsks { id, address }, take).await;
                delivered.map(Answer::Delivered)
            }
            (wire::Asked::Printed(printed), Actor::Session { id, address }) => {
                let printed = self.delivery_printed(SessionAsks { id, address }, printed);
                printed.await
            }
        };
        let reply = answer.and_then(wire::answered);
        reply.unwrap_or_else(Reply::unavailable)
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

impl<A: Addresses + Agents + 'static> SubjectServer for WalkieTalkieServer<A> {
    type Subject = Messages;

    /// An agent reads what was sent to it, and nothing of anybody else's.
    fn may_follow(&self, actor: &Actor) -> MayFollow {
        FeatureServer::may_follow(self, actor)
    }

    async fn snapshot(&self, scope: &Scope) -> SubjectSnapshotResult<Newest> {
        let newest = Request::Hear(HearMail {
            what: ToHear::Within(wire::scope_from(scope.clone())),
            since: Since::Last(0),
            most: 0,
        });
        match self.ask(komrade_walkie_talkie::Actor::Me, newest).await {
            Some(Answer::Heard(Ok(heard))) => {
                let position = heard.page.newest;
                Ok(Snapshot {
                    run: self.run,
                    revision: Revision::new(position.unwrap_or(0)),
                    state: Newest { position },
                })
            }
            Some(Answer::Heard(Err(HearError::NoSuchSafehouse { .. }))) => {
                Err(SubjectSnapshotError::NotKnown.into())
            }
            _ => Err(SubjectSnapshotError::Unavailable.into()),
        }
    }

    fn publisher(&self) -> &SubjectPublisher<Messages> {
        &self.heard
    }

    fn followers_changed(&self, scope: &Scope, followers: usize) {
        let mut scopes = self.listened_to.scopes();
        if followers == 0 {
            scopes.remove(scope);
        } else {
            scopes.insert(scope.clone());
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

/// Whether `agent` is the one of `session`.
async fn speaks_now(agents: &impl Agents, session: &SessionId, agent: &AgentProcess) -> Speaks {
    let speaks = tokio::time::timeout(ADDRESSES_WITHIN, agents.speaks(session, agent)).await;
    speaks.unwrap_or_else(|_| Speaks::NotKnown {
        reason: "the daemon could not say in time".to_owned(),
    })
}

/// Whether the agent that began `wait` is the one of `session` and does nothing since.
async fn rests_now(agents: &impl Agents, session: &SessionId, wait: &WaitToWake) -> Rests {
    let rests = agents.rests(session, &wait.agent, &wait.conversation);
    let rests = tokio::time::timeout(ADDRESSES_WITHIN, rests).await;
    rests.unwrap_or_else(|_| Rests::NotKnown {
        reason: "the daemon could not say in time".to_owned(),
    })
}

/// Something that the task waits for, next to what else it does.
type Work<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What `work` came to, after which there is none. Without work it waits for ever.
async fn done<T>(work: &mut Option<Work<T>>) -> T {
    let Some(doing) = work else {
        return std::future::pending().await;
    };
    let done = doing.as_mut().await;
    *work = None;
    done
}

/// Who waits for the answer to a ticket.
enum Waiting {
    Reply(oneshot::Sender<Answer>),
    /// My mailbox is worked out, for the live state and for these.
    Snapshots(Vec<SnapshotWanted>),
}

/// A look at my mailbox, which starts with the addresses as they are.
///
/// One asks for them at a time, so what is known later is never published before what was known earlier.
#[derive(Default)]
struct Look {
    asking: Option<Work<Result<AddressBook, AddressesError>>>,
    /// Those for whom the addresses are asked for now.
    waiting: Vec<SnapshotWanted>,
    /// Whether to look once more after that, and for whom.
    next: Option<Vec<SnapshotWanted>>,
}

struct Task<C, A> {
    walkie_talkie: WalkieTalkie,
    context: Arc<C>,
    addresses: Arc<A>,
    emitted: mpsc::UnboundedSender<WalkieTalkieEvent>,
    tells: broadcast::Sender<LookAgain>,
    publisher: Arc<Publisher<MyMailChange>>,
    is_followed: Arc<AtomicBool>,
    heard: SubjectPublisher<Messages>,
    listened_to: ListenedTo,
    run: RunId,
    /// The live state as it was last published: none before anybody asked for it.
    published: Option<MyMail>,
    revision: Revision,
    tickets: u64,
    waiting: BTreeMap<Ticket, Waiting>,
    /// What the state machine waits for. It carries out one request at a time, so there is never a second one.
    working: Option<Work<Input>>,
    look: Look,
    started: Instant,
}

impl<C: WalkieTalkieContext, A: Addresses + Agents + 'static> Task<C, A> {
    async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Message>) {
        let publisher = Arc::clone(&self.publisher);
        let _closing = publisher.close_on_drop();
        let heard = self.heard.clone();
        let _closing_heard = heard.close_on_drop();
        let mut is_open = true;
        loop {
            tokio::select! {
                message = inbox.recv(), if is_open => match message {
                    Some(message) => self.take(message),
                    None => is_open = false,
                },
                input = done(&mut self.working), if self.working.is_some() => {
                    // Before the mail goes on: many may have left while the disk stood still.
                    self.let_go_of_who_left();
                    self.handle(input);
                }
                addresses = done(&mut self.look.asking), if self.look.asking.is_some() => {
                    self.look_with(addresses);
                }
                else => break,
            }
        }
    }

    fn take(&mut self, message: Message) {
        match message {
            Message::Request {
                actor,
                addresses,
                request,
                reply,
            } => self.ask(actor, *addresses, request, Waiting::Reply(reply)),
            Message::MailOf { session, reply } => {
                // Whoever asked may have left.
                let _ = reply.send(self.walkie_talkie.mail_of(&session));
            }
            Message::WaitsToWake {
                session,
                wait,
                reply,
            } => {
                let ticket = self.ticket(Waiting::Reply(reply));
                self.handle(Input::WaitsToWake {
                    ticket,
                    session,
                    wait,
                });
            }
            Message::CannotBeWoken { resting, reply } => {
                let up_for = TimeDelta::from_std(self.started.elapsed());
                let up_for = up_for.unwrap_or(TimeDelta::MAX);
                let ticket = self.ticket(Waiting::Reply(reply));
                self.handle(Input::WhoCannotBeWoken {
                    ticket,
                    resting,
                    up_for,
                });
            }
            Message::AgentChanged(session) => {
                self.tell(LookAgain::These(vec![Writer::Session { id: session }]));
            }
            Message::Snapshot(wanted) => self.look(Some(wanted)),
            Message::Look => self.look(None),
            Message::AddressesChanged => self.other_addresses(Input::AddressesChanged),
            Message::SessionEnded(session) => self.other_addresses(Input::SessionEnded { session }),
        }
    }

    fn let_go_of_who_left(&mut self) {
        let has_left = |waiting: &Waiting| match waiting {
            Waiting::Reply(reply) => reply.is_closed(),
            Waiting::Snapshots(_) => false,
        };
        let left = self.waiting.iter().filter(|(_, it)| has_left(it));
        let left: Vec<_> = left.map(|(&ticket, _)| ticket).collect();
        for ticket in left {
            self.handle(Input::AskerLeft { ticket });
        }
    }

    fn tell(&self, again: LookAgain) {
        // Nobody may wait.
        let _ = self.tells.send(again);
    }

    /// Who reads what may be another one, as `input` says.
    fn other_addresses(&mut self, input: Input) {
        self.handle(input);
        self.tell(LookAgain::Everybody);
        if self.is_followed.load(Ordering::SeqCst) {
            self.look(None);
        }
    }

    fn ask(
        &mut self,
        actor: komrade_walkie_talkie::Actor,
        addresses: Result<AddressBook, AddressesError>,
        request: Box<Request>,
        waiting: Waiting,
    ) {
        let ticket = self.ticket(waiting);
        self.handle(Input::Asked {
            ticket,
            actor,
            addresses,
            request,
        });
    }

    /// Names what is asked next, whose answer is for `waiting`.
    fn ticket(&mut self, waiting: Waiting) -> Ticket {
        self.tickets += 1;
        let ticket = Ticket(self.tickets);
        self.waiting.insert(ticket, waiting);
        ticket
    }

    /// Works out my mailbox, for `wanted` too, once the addresses are known.
    fn look(&mut self, wanted: Option<SnapshotWanted>) {
        // What is asked for now may have been known before the change that this look is for.
        self.look.next.get_or_insert_default().extend(wanted);
        self.ask_for_addresses();
    }

    fn ask_for_addresses(&mut self) {
        if self.look.asking.is_none()
            && let Some(waiting) = self.look.next.take()
        {
            self.look.waiting = waiting;
            let addresses = Arc::clone(&self.addresses);
            self.look.asking = Some(Box::pin(async move { addresses_now(&*addresses).await }));
        }
    }

    fn look_with(&mut self, addresses: Result<AddressBook, AddressesError>) {
        let me = komrade_walkie_talkie::Actor::Me;
        let waiting = Waiting::Snapshots(std::mem::take(&mut self.look.waiting));
        self.ask(me, addresses, Box::new(Request::Mine), waiting);
        self.ask_for_addresses();
    }

    fn handle(&mut self, input: Input) {
        for output in self.walkie_talkie.handle(input, Utc::now()) {
            match output {
                Output::Load { ticket, wanted } => {
                    let context = Arc::clone(&self.context);
                    self.working = Some(Box::pin(async move {
                        let loaded = load(context.stores().mail(), wanted).await;
                        let loaded =
                            loaded.inspect_err(|error| tracing::warn!(%error, "mail was not read"));
                        Input::Loaded { ticket, loaded }
                    }));
                }
                Output::Save { ticket, changes } => {
                    let context = Arc::clone(&self.context);
                    self.working = Some(Box::pin(async move {
                        let saved = context.stores().mail().save(&changes).await;
                        let saved =
                            saved.inspect_err(|error| tracing::error!(%error, "mail was not kept"));
                        Input::Saved { ticket, saved }
                    }));
                }
                Output::Event(event) => {
                    // Nobody may take the events: the mail goes on.
                    let _ = self.emitted.send(event);
                }
                Output::LookAgain { who } => self.tell(LookAgain::These(who)),
                Output::Filed { position, filed } => {
                    let scopes = self.listened_to.scopes();
                    let holds = |scope: &&Scope| wire::scope_from((*scope).clone()).holds(&filed);
                    for scope in scopes.iter().filter(holds) {
                        let newest = NewestChange::Newest { position };
                        self.heard.publish(scope, Revision::new(position), newest);
                    }
                }
                Output::MyMailChanged => {
                    if self.is_followed.load(Ordering::SeqCst) {
                        self.look(None);
                    }
                }
                Output::Answer { ticket, answer } => match self.waiting.remove(&ticket) {
                    Some(Waiting::Reply(reply)) => {
                        // Whoever asked may have left.
                        let _ = reply.send(answer);
                    }
                    Some(Waiting::Snapshots(wanted)) => self.looked(answer, wanted),
                    None => {}
                },
            }
        }
    }

    /// Publishes what is another one in my mailbox, and hands it to those who `wanted` it. They get none when it cannot be
    /// read: what was published last stands.
    fn looked(&mut self, answer: Answer, wanted: Vec<SnapshotWanted>) {
        let mine = match answer {
            Answer::Mine(Ok(mine)) => Some(wire::my_mail(mine)),
            Answer::Mine(Err(error)) => {
                tracing::warn!(%error, "my mailbox is not known now");
                None
            }
            _ => None,
        };
        let snapshot = mine.map(|mine| {
            if let Some(published) = &self.published {
                for change in published.changes_to(&mine) {
                    self.revision = self.revision.next();
                    self.publisher.publish(self.revision, change);
                }
            }
            self.published = Some(mine.clone());
            Snapshot {
                run: self.run,
                revision: self.revision,
                state: mine,
            }
        });
        for wanted in wanted {
            let _ = wanted.send(snapshot.clone());
        }
    }
}

async fn load(store: &impl MailStore, wanted: Wanted) -> Result<Loaded, MailStoreError> {
    Ok(match wanted {
        Wanted::Page { scope, since, most } => Loaded::Page(store.page(&scope, since, most).await?),
        Wanted::SentBefore { by, request } => {
            Loaded::SentBefore(store.sent_with(&by, &request).await?.map(Box::new))
        }
        Wanted::ToSend { to, within, reader } => Loaded::ToSend(Box::new(ToSend {
            book: store.book().await?,
            mailbox: store.mailbox(&to).await?,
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
            let mut mailboxes = Vec::with_capacity(holders.len());
            for holder in holders {
                mailboxes.push(match store.mailbox(&holder).await {
                    Ok(mailbox) => LoadedMailbox::Read(mailbox),
                    Err(error @ MailStoreError::Unreadable { .. }) => {
                        tracing::warn!(%holder, %error, "a mailbox cannot be read");
                        let reason = error.to_string();
                        LoadedMailbox::Unreadable { holder, reason }
                    }
                    Err(error @ MailStoreError::Unavailable { .. }) => return Err(error),
                });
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
        Wanted::Safehouses { filter } => Loaded::Safehouses(store.list(&filter).await?),
        Wanted::Replies { to } => Loaded::Replies(store.replies_to(&to).await?),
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
