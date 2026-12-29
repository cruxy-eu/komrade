//! The journal on a control server of its own, read through its client, as the CLI does.

use std::collections::VecDeque;
use std::path::PathBuf;

use komrade_control_api::{Actor as Asks, Change, Revision, RunId, Snapshot, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration, LiveStream, StreamError};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, NotProven, Proofs, StreamBacklog,
};
use komrade_journal::{Actor, Happened, JournalConfig, Kind, Subject, TailLimit};
use komrade_journal_client::{self as client, Entry, Journal, JournalChange, JournalClient, Tail};
use komrade_journal_server::JournalServer;
use tempfile::TempDir;
use tokio::net::UnixListener;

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
    fn start(tail: usize, backlog: usize) -> Self {
        let dir = TempDir::new().expect("a temporary directory");
        let socket = dir.path().join("daemon.sock");
        let config = JournalConfig {
            tail: TailLimit::new(tail).expect("a limit"),
        };
        let journal = JournalServer::new(config, RUN);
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
    tokio::time::timeout(std::time::Duration::from_secs(60), wait)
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
    let served = Served::start(2, 256);
    for events in 1..=3 {
        served.journal.record(missed(events));
    }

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

    assert_eq!((run, revision), (RUN, Revision::new(3)));
    assert_eq!(state.most, 2);
    assert_eq!(counted(&state.entries), [(2, 2), (3, 3)]);
    assert_eq!(added_as, 4);
    assert_eq!(counted([&entry]), [(4, 4)]);

    let entry = Box::new(entry);
    state.apply(JournalChange::EntryAdded { entry });
    assert_eq!(served.client().tail().await, Ok(state));
}

#[tokio::test]
async fn an_entry_says_who_did_what_to_what() {
    let served = Served::start(2, 256);
    let address: komrade_kernel::WorkspaceAddress = "kp/0.19/radio".parse().expect("an address");
    served.journal.record(Happened {
        actor: Some(Actor::Me),
        subject: Some(Subject::Workspace {
            address: address.clone(),
        }),
        kind: Kind::WorkspaceArchived,
    });

    let tail = served.client().tail().await.expect("the tail");

    assert_eq!(tail.entries.len(), 1);
    let entry = &tail.entries[0];
    assert_eq!(entry.actor, Some(client::Actor::Me));
    assert_eq!(entry.subject, Some(client::Subject::Workspace { address }));
    assert_eq!(entry.kind, client::Kind::WorkspaceArchived);
}

#[tokio::test]
async fn what_is_recorded_at_once_is_published_in_the_order_of_the_numbers() {
    const EACH: u64 = 100;
    let served = Served::start(1_000, 1_000);
    let mut stream = served.client().follow().await.expect("a stream");
    next(&mut stream).await;

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..EACH).for_each(|events| served.journal.record(missed(events))));
        }
    });

    for number in 1..=4 * EACH {
        let (revision, entry) = added(&mut stream).await;
        assert_eq!((revision, entry.number.get()), (number, number));
    }
}

#[tokio::test]
async fn a_follower_that_falls_behind_gets_the_tail_as_it_is_now() {
    let served = Served::start(3, 2);
    let mut stream = served.client().follow().await.expect("a stream");
    next(&mut stream).await;

    // The test runs on one thread, so the server sends nothing until the test waits.
    for events in 1..=5 {
        served.journal.record(missed(events));
    }

    let StreamMessage::Resync(Snapshot {
        revision, state, ..
    }) = next(&mut stream).await
    else {
        panic!("a resync");
    };
    assert_eq!(revision, Revision::new(5));
    assert_eq!(counted(&state.entries), [(3, 3), (4, 4), (5, 5)]);
}

#[tokio::test]
async fn i_may_follow_and_no_session_may_in_a_workspace_or_free() {
    let served = Served::start(2, 256);

    for token in [PLACED, FREE] {
        let token = Token::new(token).expect("a token");
        let session = served.client_with(Some(token));
        assert_eq!(session.follow().await.err(), Some(StreamError::NotAllowed));
        assert_eq!(session.tail().await, Err(StreamError::NotAllowed));
    }
    let nothing = Tail {
        most: 2,
        entries: VecDeque::new(),
    };
    assert_eq!(served.client().tail().await, Ok(nothing));
}
