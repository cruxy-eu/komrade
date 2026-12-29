//! The journal on a control server of its own, read through its client, as the CLI does, and over a store that fails.

use std::num::NonZeroU64;
use std::path::PathBuf;
use std::time::Duration;

use komrade_control_api::{Actor as Asks, Change, Revision, RunId, Snapshot, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration, LiveStream, StreamError};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, NotProven, Proofs,
    StreamBacklog,
};
use komrade_journal::{
    Actor, Cut, Entry as Made, EntryNumber, Happened, JournalConfig, JournalStore,
    JournalStoreError, JournalStores, Keep, KeptJournal, Kind, MemoryJournalStore, Page, Subject,
    TailLimit, Timestamp,
};
use komrade_journal_client::{
    self as client, Entry, EntryId, Journal, JournalChange, JournalClient, Keeping, ReadAfterError,
    Tail,
};
use komrade_journal_server::JournalServer;
use komrade_kernel::JournalId;
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::watch;
use tokio::time::Instant;

const RUN: RunId = RunId::from_random_bits(7);

/// The token of a session in a workspace, and that of a free one.
const PLACED: &str = "a1b2c3d4.5f0c";
const FREE: &str = "b2c3d4e5.6a1d";

struct TwoSessions;

impl Proofs for TwoSessions {
    async fn prove(&self, token: Token) -> Result<Asks, NotProven> {
        let session = |id: &str, address| Asks::Session {
            id: id.into(),
            address,
        };
        match token.reveal() {
            PLACED => {
                let address = "claude@kp/api".parse().expect("an address");
                Ok(session("a1b2c3d4", Some(address)))
            }
            FREE => Ok(session("b2c3d4e5", None)),
            _ => Err(NotProven {
                reason: "no such session".to_owned(),
            }),
        }
    }
}

/// A journal on a Unix socket in a directory of the test's own.
struct Served {
    journal: JournalServer,
    socket: PathBuf,
    _server: ControlServer,
    _dir: TempDir,
}

impl Served {
    /// It has its first entry, which says that it started.
    async fn start(tail: usize, backlog: usize) -> Self {
        let config = JournalConfig {
            tail: TailLimit::new(tail).expect("a limit"),
            ..JournalConfig::default()
        };
        let journal =
            JournalServer::start(MemoryJournalStore::new(), config, id("7f3a9c"), RUN).await;
        through(&journal, 1).await;
        Self::of(journal, backlog)
    }

    fn of(journal: JournalServer, backlog: usize) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration {
            backlog: StreamBacklog::new(backlog).expect("a backlog"),
            ..ControlServerConfiguration::default()
        });
        plane.prove_with(TwoSessions);
        plane.mount(journal.clone()).expect("mounted");
        let listener = UnixListener::bind(&socket).expect("bound");
        Self {
            journal,
            socket,
            _server: ControlServer::start(plane, listener),
            _dir: dir,
        }
    }

    fn client(&self) -> JournalClient {
        self.client_with(None)
    }

    fn client_with(&self, token: Option<Token>) -> JournalClient {
        let configuration = ControlClientConfiguration {
            token,
            ..ControlClientConfiguration::new(&self.socket)
        };
        JournalClient::new(ControlClient::new(configuration).expect("a client"))
    }
}

fn id(id: &str) -> JournalId {
    JournalId::new(id).expect("an ID")
}

/// The tail of `journal` once `is_so`.
async fn tail_once(journal: &JournalServer, is_so: impl Fn(&Tail) -> bool) -> Tail {
    soon(async {
        loop {
            let tail = journal.snapshot().await.expect("a snapshot").state;
            if is_so(&tail) {
                return tail;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
}

/// The tail of `journal` once it has the entry `number`.
async fn through(journal: &JournalServer, number: u64) -> Tail {
    let has_it = |entry: &Entry| entry.number.get() >= number;
    tail_once(journal, |tail| tail.entries.back().is_some_and(has_it)).await
}

/// What the tests tell apart by its count.
fn missed(events: u64) -> Happened {
    Happened {
        actor: Some(Actor::Daemon),
        subject: None,
        kind: Kind::EventsMissed { events },
    }
}

/// What `wait` gives, which a test does not wait for without an end.
async fn soon<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .expect("it comes in time")
}

async fn next(stream: &mut LiveStream<Journal>) -> StreamMessage<Tail, JournalChange> {
    soon(stream.next()).await.expect("a message")
}

/// The next entry that `stream` brings, with the revision it came under.
async fn added(stream: &mut LiveStream<Journal>) -> (u64, Entry) {
    match next(stream).await {
        StreamMessage::Change(Change {
            revision,
            change: JournalChange::EntryAdded { entry },
        }) => (revision.number(), *entry),
        other => panic!("no entry was added: {other:?}"),
    }
}

/// The number of each entry, with how many events it says were missed.
fn counted<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<(u64, u64)> {
    let count = |entry: &Entry| match entry.kind {
        client::Kind::EventsMissed { events } => (entry.number.get(), events),
        ref other => panic!("not what the test recorded: {other:?}"),
    };
    entries.into_iter().map(count).collect()
}

#[tokio::test]
async fn a_follower_has_the_tail_and_then_each_entry_as_it_is_made() {
    let served = Served::start(2, 256).await;
    for events in 1..=3 {
        served.journal.record(missed(events));
    }
    through(&served.journal, 4).await;

    let mut stream = served.client().follow().await.expect("a stream");
    let StreamMessage::Snapshot(Snapshot {
        run,
        revision,
        mut state,
    }) = next(&mut stream).await
    else {
        panic!("the snapshot comes first");
    };
    served.journal.record(missed(4));
    let (added_as, entry) = added(&mut stream).await;

    assert_eq!((run, revision), (RUN, Revision::new(4)));
    assert_eq!(state.most, 2);
    assert_eq!((state.journal.as_str(), state.started.get()), ("7f3a9c", 1));
    assert_eq!(counted(&state.entries), [(3, 2), (4, 3)]);
    assert_eq!(added_as, 5);
    assert_eq!(counted([&entry]), [(5, 4)]);

    let entry = Box::new(entry);
    state.apply(JournalChange::EntryAdded { entry });
    assert_eq!(served.client().tail().await, Ok(state));
}

#[tokio::test]
async fn an_entry_says_who_did_what_to_what() {
    let served = Served::start(2, 256).await;
    let address: komrade_kernel::WorkspaceAddress = "kp/0.19/radio".parse().expect("an address");
    served.journal.record(Happened {
        actor: Some(Actor::Me),
        subject: Some(Subject::Workspace {
            address: address.clone(),
        }),
        kind: Kind::WorkspaceArchived,
    });

    through(&served.journal, 2).await;

    let tail = served.client().tail().await.expect("the tail");

    assert_eq!(tail.entries.len(), 2);
    let [started, entry] = [&tail.entries[0], &tail.entries[1]];
    assert_eq!(started.actor, Some(client::Actor::Daemon));
    let first = client::Kind::DaemonStarted {
        last_entry_at: None,
    };
    assert_eq!(started.kind, first);
    assert_eq!(entry.actor, Some(client::Actor::Me));
    assert_eq!(entry.subject, Some(client::Subject::Workspace { address }));
    assert_eq!(entry.kind, client::Kind::WorkspaceArchived);
}

#[tokio::test]
async fn what_is_recorded_at_once_is_published_in_the_order_of_the_numbers() {
    const EACH: u64 = 100;
    let served = Served::start(1_000, 1_000).await;
    let mut stream = served.client().follow().await.expect("a stream");
    next(&mut stream).await;

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..EACH).for_each(|events| served.journal.record(missed(events))));
        }
    });

    for number in 2..=4 * EACH + 1 {
        let (revision, entry) = added(&mut stream).await;
        assert_eq!((revision, entry.number.get()), (number, number));
    }
}

#[tokio::test]
async fn a_follower_that_falls_behind_gets_the_tail_as_it_is_now() {
    let served = Served::start(3, 2).await;
    let mut stream = served.client().follow().await.expect("a stream");
    next(&mut stream).await;

    // The first is kept by itself, and the others together after it.
    for events in 1..=5 {
        served.journal.record(missed(events));
    }

    let (revision, state) = loop {
        match next(&mut stream).await {
            StreamMessage::Change(_) => {}
            StreamMessage::Resync(now) => break (now.revision, now.state),
            StreamMessage::Snapshot(_) => panic!("only the first message is one"),
        }
    };
    assert_eq!(revision, Revision::new(6));
    assert_eq!(counted(&state.entries), [(4, 3), (5, 4), (6, 5)]);
}

#[tokio::test]
async fn i_may_follow_and_no_session_may_in_a_workspace_or_free() {
    let served = Served::start(2, 256).await;

    for token in [PLACED, FREE] {
        let token = Token::new(token).expect("a token");
        let session = served.client_with(Some(token));
        assert_eq!(session.follow().await.err(), Some(StreamError::NotAllowed));
        assert_eq!(session.tail().await, Err(StreamError::NotAllowed));
        let read = session.read(entry(1)).await;
        assert_eq!(read, Ok(Err(ReadAfterError::NotYours)));
    }
    let mine = served.client().tail().await.expect("the tail");
    assert_eq!(mine.entries.len(), 1);
}

#[tokio::test]
async fn the_next_run_goes_on_where_the_last_one_stopped() {
    let store = MemoryJournalStore::new();
    let config = JournalConfig::default();
    let first = JournalServer::start(store.clone(), config, id("7f3a9c"), RUN).await;
    first.record(missed(7));
    first.stop(Duration::from_secs(60)).await;
    let before = through(&first, 2).await;
    drop(first);

    let next = JournalServer::start(store, config, id("000000"), RunId::from_random_bits(8)).await;

    let tail = through(&next, 3).await;
    assert_eq!(tail.journal, id("7f3a9c"));
    assert_eq!(tail.started, NonZeroU64::new(3).expect("a number"));
    assert_eq!(tail.keeping, Keeping::Kept);
    let numbers: Vec<_> = tail.entries.iter().map(|it| it.number.get()).collect();
    assert_eq!(numbers, [1, 2, 3]);
    let started = client::Kind::DaemonStarted {
        last_entry_at: Some(before.entries[1].at),
    };
    assert_eq!(tail.entries[2].kind, started);
}

fn entry(number: u64) -> EntryId {
    EntryId::new(id("7f3a9c"), number.try_into().expect("a number"))
}

/// The numbers of what comes after the entry `number`, and through which one.
async fn read(client: &JournalClient, number: u64) -> (Vec<u64>, u64) {
    let read = soon(client.read(entry(number))).await;
    let read = read.expect("an answer").expect("it is read");
    let numbers = read.entries.iter().map(|it| it.number.get());
    (numbers.collect(), read.through.number().get())
}

#[tokio::test]
async fn what_the_daemon_holds_no_more_is_read_after_an_entry_page_by_page() {
    let served = Served::start(2, 256).await;
    for events in 1..=700 {
        served.journal.record(missed(events));
    }
    through(&served.journal, 701).await;
    let client = served.client();

    assert_eq!(read(&client, 1).await, ((2..=501).collect(), 501));
    assert_eq!(read(&client, 501).await, ((502..=701).collect(), 701));
    assert_eq!(read(&client, 701).await, (vec![], 701));

    let later = client.read(entry(702)).await.expect("an answer");
    let newest = Some(entry(701));
    assert_eq!(later, Err(ReadAfterError::LaterThanNewest { newest }));
    let of = id("000000");
    let other = EntryId::new(of.clone(), NonZeroU64::MIN);
    let journal = id("7f3a9c");
    assert_eq!(
        client.read(other).await.expect("an answer"),
        Err(ReadAfterError::AnotherJournal { journal, of })
    );
}

/// What the store under [`Controlled`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    Works,
    Fails,
    Hangs,
    CannotBeRead,
    /// It can never keep the entry with this number.
    KeepsAllBut(u64),
}

/// A store in memory that does what the test says.
#[derive(Clone)]
struct Controlled {
    kept: MemoryJournalStore,
    does: watch::Receiver<Does>,
}

impl Controlled {
    fn new(does: Does) -> (Self, watch::Sender<Does>) {
        let (says, does) = watch::channel(does);
        let kept = MemoryJournalStore::new();
        (Self { kept, does }, says)
    }

    async fn does(&self) -> Result<(), JournalStoreError> {
        let does = *self.does.borrow();
        match does {
            Does::Works | Does::KeepsAllBut(_) => Ok(()),
            Does::Fails => Err(JournalStoreError::Unavailable {
                reason: "the disk is full".to_owned(),
            }),
            Does::Hangs => std::future::pending().await,
            Does::CannotBeRead => Err(JournalStoreError::Unreadable {
                reason: "its ID is none".to_owned(),
            }),
        }
    }

    /// How many entries are kept.
    async fn entries(&self) -> usize {
        let kept = self.kept.load(usize::MAX).await.expect("it is in memory");
        kept.map_or(0, |kept| kept.tail.len())
    }
}

impl JournalStores for Controlled {
    type JournalStore = Self;

    fn journal(&self) -> &Self {
        self
    }
}

impl JournalStore for Controlled {
    async fn load(&self, tail: usize) -> Result<Option<KeptJournal>, JournalStoreError> {
        self.does().await?;
        self.kept.load(tail).await
    }

    async fn append(&self, journal: &JournalId, entries: &[Made]) -> Result<(), JournalStoreError> {
        self.does().await?;
        if let Does::KeepsAllBut(number) = *self.does.borrow()
            && let Some(entry) = entries.iter().find(|it| it.number.get().get() == number)
        {
            return Err(JournalStoreError::NotWritable {
                number: entry.number,
                reason: "it has no JSON".to_owned(),
            });
        }
        self.kept.append(journal, entries).await
    }

    async fn page(
        &self,
        journal: &JournalId,
        after: Option<EntryNumber>,
        most: usize,
    ) -> Result<Option<Page>, JournalStoreError> {
        self.does().await?;
        self.kept.page(journal, after, most).await
    }

    async fn cut(
        &self,
        journal: &JournalId,
        keep: Keep,
        now: Timestamp,
    ) -> Result<Cut, JournalStoreError> {
        self.does().await?;
        self.kept.cut(journal, keep, now).await
    }
}

/// The numbers of what the journal says comes after the entry `number`, asked as the control server asks.
async fn read_in(journal: &JournalServer, number: u64) -> Vec<u64> {
    let after = entry(number);
    let read = journal.read(after).await.expect("it is read");
    read.entries.iter().map(|it| it.number.get()).collect()
}

/// A journal over `store`. The clock of its test stands still but while everything waits.
async fn over(store: &Controlled) -> JournalServer {
    JournalServer::start(store.clone(), JournalConfig::default(), id("7f3a9c"), RUN).await
}

#[tokio::test(start_paused = true)]
async fn while_the_archive_fails_it_says_so_and_what_waited_is_kept_once_it_works() {
    let (store, says) = Controlled::new(Does::Works);
    let journal = over(&store).await;
    through(&journal, 1).await;

    says.send_replace(Does::Fails);
    journal.record(missed(1));
    let shown = through(&journal, 2).await;

    let Keeping::NotKept { reason } = &shown.keeping else {
        panic!("it is not kept")
    };
    assert!(reason.contains("the disk is full"), "{reason}");
    assert_eq!(store.entries().await, 1);
    assert_eq!(
        read_in(&journal, 1).await,
        [2],
        "what is shown is read, too"
    );

    says.send_replace(Does::Works);
    // Nothing more happens: the time alone has it tried again.
    tail_once(&journal, |tail| tail.keeping == Keeping::Kept).await;
    assert_eq!(store.entries().await, 2);
}

#[tokio::test(start_paused = true)]
async fn an_archive_that_hangs_holds_up_no_record_and_a_stop_for_no_longer_than_it_is_told() {
    let (store, says) = Controlled::new(Does::Works);
    let journal = over(&store).await;
    through(&journal, 1).await;

    says.send_replace(Does::Hangs);
    let before = Instant::now();
    journal.record(missed(1));
    journal.record(missed(2));
    assert_eq!(before.elapsed(), Duration::ZERO);
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    let tail = through(&journal, 1).await;
    assert_eq!(tail.entries.len(), 1, "nothing is shown that may be gone");

    let within = Duration::from_secs(2);
    let before = Instant::now();
    journal.stop(within).await;
    let took = before.elapsed();
    assert!(took >= within && took < 2 * within, "{took:?}");
}

#[tokio::test]
async fn a_journal_that_cannot_be_read_is_left_as_it_is_and_this_run_has_one_of_its_own() {
    let (store, says) = Controlled::new(Does::Works);
    let before = over(&store).await;
    before.stop(Duration::from_secs(60)).await;
    says.send_replace(Does::CannotBeRead);

    let config = JournalConfig::default();
    let journal = JournalServer::start(store.clone(), config, id("000000"), RUN).await;
    journal.record(missed(1));

    let tail = through(&journal, 2).await;
    assert_eq!((tail.journal, tail.started.get()), (id("000000"), 1));
    assert!(matches!(tail.keeping, Keeping::NotKept { .. }));
    journal.stop(Duration::from_secs(60)).await;
    assert_eq!(store.entries().await, 1);
}

#[tokio::test(start_paused = true)]
async fn an_archive_that_is_away_for_a_moment_as_the_daemon_starts_loses_no_run() {
    let (store, says) = Controlled::new(Does::Works);
    let before = over(&store).await;
    before.stop(Duration::from_secs(60)).await;

    says.send_replace(Does::Fails);
    let works_again = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        says.send_replace(Does::Works);
    };
    let (journal, ()) = tokio::join!(over(&store), works_again);
    let tail = through(&journal, 2).await;
    assert_eq!((tail.started.get(), tail.keeping), (2, Keeping::Kept));

    says.send_replace(Does::Fails);
    let start = Instant::now();
    let journal = over(&store).await;
    assert!(
        start.elapsed() <= Duration::from_secs(3),
        "a daemon starts all the same"
    );
    let tail = through(&journal, 1).await;
    assert!(matches!(tail.keeping, Keeping::NotKept { .. }));
}

#[tokio::test]
async fn an_entry_that_can_never_be_kept_is_said_to_be_missing_and_the_next_one_is_kept() {
    let (store, _says) = Controlled::new(Does::KeepsAllBut(2));
    let journal = over(&store).await;
    through(&journal, 1).await;
    let served = Served::of(journal.clone(), 256);
    let mut stream = served.client().follow().await.expect("a stream");
    next(&mut stream).await;

    journal.record(missed(1));
    journal.record(missed(2));

    let tail = through(&journal, 3).await;
    assert_eq!(tail.keeping, Keeping::Kept);
    let numbers: Vec<_> = tail.entries.iter().map(|it| it.number.get()).collect();
    assert_eq!(numbers, [1, 3]);
    assert_eq!(store.entries().await, 2);
    let second = NonZeroU64::new(2).expect("a number");
    let missing = JournalChange::EntriesMissing {
        from: second,
        through: second,
    };
    let StreamMessage::Change(told) = next(&mut stream).await else {
        panic!("a change comes first")
    };
    assert_eq!(told.change, missing);
}
