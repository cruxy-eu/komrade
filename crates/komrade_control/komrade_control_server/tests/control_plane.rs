//! A server and a client in one process, over a Unix socket, with a small feature of the tests' own: `notes`.
//!
//! Every test speaks to the server through the client, as the desktop app does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{
    AnyOperation, Change, Feature, Operation, Revision, RunId, Snapshot, StreamMessage,
};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError, StreamError};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, PingInterval,
    Publisher, Reply, SnapshotError, StreamBacklog,
};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::watch;

/// The feature of the tests: notes by name.
struct Notes;

impl Feature for Notes {
    const NAME: &'static str = "notes";
    type Operation = NoteOperation;
    type State = NoteState;
    type Change = NoteChange;
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
enum NoteOperation {
    AddNote(AddNote),
}

impl AnyOperation for NoteOperation {
    const NAMES: &'static [&'static str] = &[AddNote::NAME];
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AddNote {
    name: String,
    text: String,
}

impl Operation for AddNote {
    type Feature = Notes;
    const NAME: &'static str = "add-note";
    type Answer = Revision;
    type Error = AddNoteError;
}

#[derive(Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
enum AddNoteError {
    #[error("a note named `{name}` is there already")]
    Taken { name: String },
}

/// An operation of the feature that its server does not serve.
#[derive(Debug, Serialize, Deserialize)]
struct RemoveNote {
    name: String,
}

impl Operation for RemoveNote {
    type Feature = Notes;
    const NAME: &'static str = "remove-note";
    type Answer = Revision;
    type Error = RemoveNoteError;
}

#[derive(Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
enum RemoveNoteError {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct NoteState {
    notes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
enum NoteChange {
    NoteAdded { name: String, text: String },
}

/// A feature that no test mounts.
struct Unmounted;

impl Feature for Unmounted {
    const NAME: &'static str = "unmounted";
    type Operation = UnmountedOperation;
    type State = ();
    type Change = ();
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
enum UnmountedOperation {
    Look(Look),
}

impl AnyOperation for UnmountedOperation {
    const NAMES: &'static [&'static str] = &[Look::NAME];
}

#[derive(Debug, Serialize, Deserialize)]
struct Look {}

impl Operation for Look {
    type Feature = Unmounted;
    const NAME: &'static str = "look";
    type Answer = ();
    type Error = LookError;
}

#[derive(Debug, PartialEq, thiserror::Error, Serialize, Deserialize)]
enum LookError {}

/// The run of the daemon of every test.
const RUN: RunId = RunId::from_random_bits(0x9f86_d081_884c_7d65);

/// How long a test waits for something that happens at once.
const PATIENCE: Duration = Duration::from_secs(5);

/// The server side of the feature of the tests. A clone is the same feature.
#[derive(Clone)]
struct NotesServer {
    state: Arc<Mutex<(Revision, BTreeMap<String, String>)>>,
    publisher: Publisher<NoteChange>,
    followers: Arc<watch::Sender<usize>>,
}

impl NotesServer {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new((Revision::INITIAL, BTreeMap::new()))),
            publisher: Publisher::new(),
            followers: Arc::new(watch::Sender::new(0)),
        }
    }

    /// Adds a note, and publishes the change under the next revision.
    fn add(&self, AddNote { name, text }: AddNote) -> Result<Revision, AddNoteError> {
        let mut state = self.state.lock().expect("the state of the notes");
        let (revision, notes) = &mut *state;
        if notes.contains_key(&name) {
            return Err(AddNoteError::Taken { name });
        }
        *revision = revision.next();
        notes.insert(name.clone(), text.clone());
        self.publisher
            .publish(*revision, NoteChange::NoteAdded { name, text });
        Ok(*revision)
    }

    /// Waits until the server counted `followers`.
    async fn wait_for_followers(&self, followers: usize) {
        let mut count = self.followers.subscribe();
        tokio::time::timeout(PATIENCE, count.wait_for(|count| *count == followers))
            .await
            .expect("the count of followers in time")
            .expect("the count of followers");
    }
}

impl FeatureServer for NotesServer {
    type Feature = Notes;

    async fn carry_out(&self, operation: NoteOperation) -> Reply {
        match operation {
            NoteOperation::AddNote(add) => Reply::of::<AddNote>(self.add(add)),
        }
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<NoteState>, SnapshotError> {
        let state = self.state.lock().expect("the state of the notes");
        let (revision, notes) = &*state;
        Ok(Snapshot {
            run: RUN,
            revision: *revision,
            state: NoteState {
                notes: notes.clone(),
            },
        })
    }

    fn publisher(&self) -> &Publisher<NoteChange> {
        &self.publisher
    }

    fn followers_changed(&self, followers: usize) {
        self.followers.send_replace(followers);
    }
}

/// A server of the feature of the tests on a socket of its own, and a client of it.
struct Running {
    server: ControlServer,
    client: ControlClient,
    notes: NotesServer,
    _directory: TempDir,
}

fn start(configuration: ControlServerConfiguration) -> Running {
    let directory = tempfile::tempdir().expect("a directory for the socket");
    let socket = directory.path().join("daemon.sock");
    let listener = UnixListener::bind(&socket).expect("a socket");
    let notes = NotesServer::new();
    let mut plane = ControlPlane::new(configuration);
    plane.mount(notes.clone()).expect("the feature mounts");
    let server = ControlServer::start(plane, listener);
    let client = ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");
    Running {
        server,
        client,
        notes,
        _directory: directory,
    }
}

fn note(name: &str) -> AddNote {
    AddNote {
        name: name.to_owned(),
        text: format!("the text of {name}"),
    }
}

fn notes(names: &[&str]) -> BTreeMap<String, String> {
    names
        .iter()
        .map(|name| {
            let AddNote { name, text } = note(name);
            (name, text)
        })
        .collect()
}

mod operations {
    use std::collections::BTreeSet;

    use super::*;

    /// The name of `operation`, and the body of its request.
    fn request<O: Operation>(operation: O) -> (&'static str, String) {
        let body = serde_json::to_string(&komrade_control_api::OperationRequest::new(&operation))
            .expect("a request has a form");
        (O::NAME, body)
    }

    /// Whether every request reads as the variant that `name` names, and `names` holds those names and no other.
    fn agree<A: AnyOperation>(
        every_operation: &[(&'static str, String)],
        name: fn(&A) -> &'static str,
    ) {
        for (sent, body) in every_operation {
            let read: A = serde_json::from_str(body).expect("an operation of the feature");
            assert_eq!(name(&read), *sent);
        }
        let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
        assert_eq!(sent, A::NAMES.iter().copied().collect());
        assert_eq!(sent.len(), A::NAMES.len());
    }

    #[test]
    fn the_names_of_each_feature_are_those_of_its_variants() {
        agree::<NoteOperation>(&[request(note("first"))], |operation| match operation {
            NoteOperation::AddNote(_) => AddNote::NAME,
        });
        agree::<UnmountedOperation>(&[request(Look {})], |operation| match operation {
            UnmountedOperation::Look(_) => Look::NAME,
        });
    }

    #[tokio::test]
    async fn an_operation_gets_its_answer() {
        let running = start(ControlServerConfiguration::default());

        let answer = running
            .client
            .send(note("first"))
            .await
            .expect("an answer of the daemon");

        assert_eq!(answer, Ok(Revision::new(1)));
    }

    #[tokio::test]
    async fn an_operation_gets_its_own_error() {
        let running = start(ControlServerConfiguration::default());
        running
            .client
            .send(note("first"))
            .await
            .expect("an answer of the daemon")
            .expect("added");

        let answer = running
            .client
            .send(note("first"))
            .await
            .expect("an answer of the daemon");

        assert_eq!(
            answer,
            Err(AddNoteError::Taken {
                name: "first".to_owned()
            })
        );
    }

    #[tokio::test]
    async fn an_operation_that_the_feature_does_not_serve_is_not_served() {
        let running = start(ControlServerConfiguration::default());

        let error = running
            .client
            .send(RemoveNote {
                name: "first".to_owned(),
            })
            .await
            .expect_err("not served");

        assert_eq!(
            *error,
            SendError::NotServed {
                feature: Notes::NAME,
                operation: RemoveNote::NAME
            }
        );
    }

    #[tokio::test]
    async fn an_operation_of_a_feature_that_is_not_mounted_is_not_served() {
        let running = start(ControlServerConfiguration::default());

        let error = running.client.send(Look {}).await.expect_err("not served");

        assert_eq!(
            *error,
            SendError::NotServed {
                feature: Unmounted::NAME,
                operation: Look::NAME
            }
        );
    }
}

mod live_stream {
    use super::*;

    #[tokio::test]
    async fn a_stream_starts_with_the_snapshot() {
        let running = start(ControlServerConfiguration::default());
        running
            .client
            .send(note("first"))
            .await
            .expect("an answer of the daemon")
            .expect("added");

        let mut stream = running.client.follow::<Notes>().await.expect("a stream");

        assert_eq!(
            stream.next().await.expect("a message"),
            StreamMessage::Snapshot(Snapshot {
                run: RUN,
                revision: Revision::new(1),
                state: NoteState {
                    notes: notes(&["first"])
                },
            })
        );
    }

    #[tokio::test]
    async fn a_change_comes_with_the_revision_it_left() {
        let running = start(ControlServerConfiguration::default());
        let mut stream = running.client.follow::<Notes>().await.expect("a stream");
        stream.next().await.expect("the snapshot");

        let added = running
            .client
            .send(note("first"))
            .await
            .expect("an answer of the daemon");

        assert_eq!(added, Ok(Revision::new(1)));
        assert_eq!(
            stream.next().await.expect("a message"),
            StreamMessage::Change(Change {
                revision: Revision::new(1),
                change: NoteChange::NoteAdded {
                    name: "first".to_owned(),
                    text: note("first").text,
                },
            })
        );
    }

    #[tokio::test]
    async fn a_follower_that_falls_behind_a_full_backlog_gets_a_resync_and_goes_on_from_there() {
        const BACKLOG: usize = 2;
        let configuration = ControlServerConfiguration {
            backlog: StreamBacklog::new(BACKLOG).expect("a backlog"),
            ..ControlServerConfiguration::default()
        };
        let running = start(configuration);
        let mut stream = running.client.follow::<Notes>().await.expect("a stream");
        stream.next().await.expect("the snapshot");

        // The test runs on one thread, so the server sends nothing until the test waits:
        // one change more than the backlog holds overflows it.
        let names = ["first", "second", "third"];
        assert_eq!(names.len(), BACKLOG + 1);
        for name in names {
            running.notes.add(note(name)).expect("added");
        }

        assert_eq!(
            stream.next().await.expect("a message"),
            StreamMessage::Resync(Snapshot {
                run: RUN,
                revision: Revision::new(3),
                state: NoteState {
                    notes: notes(&names)
                },
            })
        );
        running.notes.add(note("fourth")).expect("added");
        assert_eq!(
            stream.next().await.expect("a message"),
            StreamMessage::Change(Change {
                revision: Revision::new(4),
                change: NoteChange::NoteAdded {
                    name: "fourth".to_owned(),
                    text: note("fourth").text,
                },
            })
        );
    }

    #[tokio::test]
    async fn a_feature_that_is_not_mounted_has_no_stream() {
        let running = start(ControlServerConfiguration::default());

        let error = running
            .client
            .follow::<Unmounted>()
            .await
            .err()
            .expect("no stream");

        assert_eq!(
            *error,
            StreamError::NotServed {
                feature: Unmounted::NAME
            }
        );
    }

    #[tokio::test]
    async fn a_server_that_stops_ends_every_stream() {
        let running = start(ControlServerConfiguration::default());
        let mut stream = running.client.follow::<Notes>().await.expect("a stream");
        stream.next().await.expect("the snapshot");

        running.server.stop().await;

        let error = stream.next().await.expect_err("the stream ended");
        assert_eq!(*error, StreamError::Stopped);
    }
}

mod followers {
    use super::*;

    #[tokio::test]
    async fn the_feature_hears_how_many_follow_it() {
        let running = start(ControlServerConfiguration::default());

        let first = running.client.follow::<Notes>().await.expect("a stream");
        running.notes.wait_for_followers(1).await;
        let second = running.client.follow::<Notes>().await.expect("a stream");
        running.notes.wait_for_followers(2).await;

        first.close().await;
        running.notes.wait_for_followers(1).await;
        drop(second);
        running.notes.wait_for_followers(0).await;
    }

    #[tokio::test]
    async fn a_follower_that_answers_no_ping_no_longer_counts() {
        let configuration = ControlServerConfiguration {
            ping_interval: PingInterval::new(Duration::from_millis(50)).expect("an interval"),
            ..ControlServerConfiguration::default()
        };
        let running = start(configuration);

        // A stream answers pings only while its caller reads, and this caller never reads.
        let _silent = running.client.follow::<Notes>().await.expect("a stream");
        running.notes.wait_for_followers(1).await;

        running.notes.wait_for_followers(0).await;
    }
}

mod mounting {
    use komrade_control_server::MountError;

    use super::*;

    #[test]
    fn a_feature_is_mounted_once() {
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(NotesServer::new()).expect("the feature mounts");

        let error = plane
            .mount(NotesServer::new())
            .expect_err("mounted already");

        assert_eq!(
            error,
            MountError::Taken {
                feature: Notes::NAME
            }
        );
        assert_eq!(plane.features().collect::<Vec<_>>(), [Notes::NAME]);
    }
}

/// The control plane next to the routes of another API on one socket, as the daemon merges them.
mod beside_another_api {
    use axum::Router;
    use axum::routing::{delete, get};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixStream;

    use super::*;

    /// What the other API answers, so a test sees that the request reached it.
    const OTHER: &str = "the other API";

    /// Routes of the shape of `komrade-api-server`'s: nested under `/api`, with a parameter after a feature's name.
    fn other_api() -> Router {
        let api = Router::new()
            .route("/health", get(|| async { OTHER }))
            .route("/notes/{id}", delete(|| async { OTHER }))
            .route("/unmounted/{id}", delete(|| async { OTHER }));
        Router::new().nest("/api", api)
    }

    /// Serves the merged routes on a socket of their own, until the test ends.
    fn serve_merged() -> (ControlClient, std::path::PathBuf, TempDir) {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let socket = directory.path().join("daemon.sock");
        let listener = UnixListener::bind(&socket).expect("a socket");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(NotesServer::new()).expect("the feature mounts");
        let (control, streams) = plane.into_router();
        let router = other_api().merge(control);
        tokio::spawn(async move {
            let _streams = streams;
            let _ = axum::serve(listener, router).await;
        });
        let client =
            ControlClient::new(ControlClientConfiguration::new(&socket)).expect("a client");
        (client, socket, directory)
    }

    /// The status line and the body of a plain request.
    async fn ask(socket: &std::path::Path, method: &str, path: &str) -> (String, String) {
        let mut connection = UnixStream::connect(socket).await.expect("a connection");
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: komrade\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        connection
            .write_all(request.as_bytes())
            .await
            .expect("the request is sent");
        let mut response = String::new();
        connection
            .read_to_string(&mut response)
            .await
            .expect("a response");
        let status = response.lines().next().unwrap_or_default().to_owned();
        let body = response
            .split("\r\n\r\n")
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn a_mounted_feature_wins_over_a_parameter_of_the_other_api() {
        let (client, socket, _directory) = serve_merged();

        let answer = client
            .send(note("first"))
            .await
            .expect("an answer of the daemon");
        let mut stream = client.follow::<Notes>().await.expect("a stream");

        assert_eq!(answer, Ok(Revision::new(1)));
        assert!(matches!(
            stream.next().await.expect("a message"),
            StreamMessage::Snapshot(_)
        ));
        assert_eq!(ask(&socket, "DELETE", "/api/notes/first").await.1, OTHER);
    }

    #[tokio::test]
    async fn the_other_api_keeps_its_routes() {
        let (_client, socket, _directory) = serve_merged();

        let (status, body) = ask(&socket, "GET", "/api/health").await;

        assert_eq!(status, "HTTP/1.1 200 OK");
        assert_eq!(body, OTHER);
    }

    #[tokio::test]
    async fn a_feature_that_is_not_mounted_is_not_served() {
        let (_client, socket, _directory) = serve_merged();

        let (status, _) = ask(&socket, "POST", "/api/elsewhere/operations").await;

        assert_eq!(status, "HTTP/1.1 501 Not Implemented");
    }

    #[tokio::test]
    async fn the_other_api_answers_for_an_unmounted_feature_under_one_of_its_paths() {
        let (_client, socket, _directory) = serve_merged();

        // `/api/unmounted/{id}` of the other API takes the path, and it serves no `POST`.
        let (status, _) = ask(&socket, "POST", "/api/unmounted/operations").await;

        assert_eq!(status, "HTTP/1.1 405 Method Not Allowed");
    }
}
