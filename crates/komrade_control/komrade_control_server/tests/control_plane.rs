//! A server and a client in one process, over a Unix socket, with a small feature of the tests' own: `notes`,
//! whose subjects are its notes, one at a time.
//!
//! Every test speaks to the server through the client, as the desktop app does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use komrade_control_api::{
    Actor, AnyOperation, Change, Feature, Operation, Revision, RunId, Snapshot, StreamMessage,
    Subject, Token,
};
use komrade_control_client::{
    ControlClient, ControlClientConfiguration, SendError, StreamError, SubjectStreamError,
};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow, MeIs,
    NotProven, PingInterval, Proofs, Publisher, Reply, SnapshotError, StreamBacklog,
    SubjectPublisher, SubjectServer, SubjectSnapshotError,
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
    NoteEdited { name: String, text: String },
}

/// The subject of the tests: one note, which a client has open.
struct Note;

impl Subject for Note {
    type Feature = Notes;
    const KIND: &'static str = "note";
    type Name = NoteName;
    type State = NoteText;
    type Change = NoteTextChange;
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct NoteName {
    name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct NoteText {
    text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
enum NoteTextChange {
    TextChanged { text: String },
}

/// A kind of subject of the feature that its server serves no stream of.
struct Folder;

impl Subject for Folder {
    type Feature = Notes;
    const KIND: &'static str = "folder";
    type Name = NoteName;
    type State = ();
    type Change = ();
}

/// The notes again, as a client that names one by another key than the server reads.
struct MisnamedNote;

impl Subject for MisnamedNote {
    type Feature = Notes;
    const KIND: &'static str = Note::KIND;
    type Name = NoteTitle;
    type State = NoteText;
    type Change = NoteTextChange;
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct NoteTitle {
    title: String,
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

/// A subject of the feature that no test mounts.
struct UnmountedThing;

impl Subject for UnmountedThing {
    type Feature = Unmounted;
    const KIND: &'static str = "thing";
    type Name = NoteName;
    type State = ();
    type Change = ();
}

/// The run of the daemon of every test.
const RUN: RunId = RunId::from_random_bits(0x9f86_d081_884c_7d65);

/// How long a test waits for something that happens at once.
const PATIENCE: Duration = Duration::from_secs(5);

/// What `wait` gives, which a test does not wait for without an end.
async fn soon<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .expect("it comes in time")
}

/// The server side of the feature of the tests. A clone is the same feature.
#[derive(Clone)]
struct NotesServer {
    state: Arc<Mutex<(Revision, BTreeMap<String, String>)>>,
    publisher: Publisher<NoteChange>,
    followers: Arc<watch::Sender<usize>>,
    /// How often each note was edited: the revision of the note as a subject.
    edits: Arc<Mutex<BTreeMap<String, Revision>>>,
    note_publisher: SubjectPublisher<Note>,
    note_followers: Arc<watch::Sender<BTreeMap<String, usize>>>,
    /// Who asked each operation that it carried out.
    asked_by: Arc<Mutex<Vec<Actor>>>,
    /// Whether its live state is for a session too, and not for me alone.
    for_sessions: MayFollow,
    me_is: MeIs,
}

impl NotesServer {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new((Revision::INITIAL, BTreeMap::new()))),
            publisher: Publisher::new(),
            followers: Arc::new(watch::Sender::new(0)),
            edits: Arc::new(Mutex::new(BTreeMap::new())),
            note_publisher: SubjectPublisher::new(),
            note_followers: Arc::new(watch::Sender::new(BTreeMap::new())),
            asked_by: Arc::default(),
            for_sessions: MayFollow::Yes,
            me_is: MeIs::WhoeverShowsNoToken,
        }
    }

    /// Gives the note `name` another text. The feature publishes it under its next revision,
    /// and the note under its own.
    fn edit(&self, name: &str, text: &str) {
        let mut state = self.state.lock().expect("the state of the notes");
        let (revision, notes) = &mut *state;
        let note = notes.get_mut(name).expect("a note of that name");
        text.clone_into(note);
        *revision = revision.next();
        let (name, text) = (name.to_owned(), text.to_owned());
        self.publisher.publish(
            *revision,
            NoteChange::NoteEdited {
                name: name.clone(),
                text: text.clone(),
            },
        );
        let mut edits = self.edits.lock().expect("the edits of the notes");
        let edit = edits.entry(name.clone()).or_default();
        *edit = edit.next();
        self.note_publisher.publish(
            &NoteName { name },
            *edit,
            NoteTextChange::TextChanged { text },
        );
    }

    /// Waits until the server counted `followers` of the note `name`.
    async fn wait_for_followers_of(&self, name: &str, followers: usize) {
        let mut counts = self.note_followers.subscribe();
        let counted = counts.wait_for(|counts| counts.get(name).copied().unwrap_or(0) == followers);
        tokio::time::timeout(PATIENCE, counted)
            .await
            .expect("the count of followers in time")
            .expect("the count of followers");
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

    fn me_is(&self) -> MeIs {
        self.me_is
    }

    async fn carry_out(&self, actor: Actor, operation: NoteOperation) -> Reply {
        self.asked_by.lock().expect("who asked").push(actor);
        match operation {
            NoteOperation::AddNote(add) => Reply::of::<AddNote>(self.add(add)),
        }
    }

    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => self.for_sessions,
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

impl SubjectServer for NotesServer {
    type Subject = Note;

    fn may_follow(&self, actor: &Actor) -> MayFollow {
        match actor {
            Actor::Me => MayFollow::Yes,
            Actor::Session { .. } => self.for_sessions,
        }
    }

    async fn snapshot(
        &self,
        note: &NoteName,
    ) -> exn::Result<Snapshot<NoteText>, SubjectSnapshotError> {
        let state = self.state.lock().expect("the state of the notes");
        let Some(text) = state.1.get(&note.name) else {
            exn::bail!(SubjectSnapshotError::NotKnown);
        };
        let edits = self.edits.lock().expect("the edits of the notes");
        Ok(Snapshot {
            run: RUN,
            revision: edits.get(&note.name).copied().unwrap_or_default(),
            state: NoteText { text: text.clone() },
        })
    }

    fn publisher(&self) -> &SubjectPublisher<Note> {
        &self.note_publisher
    }

    fn followers_changed(&self, note: &NoteName, followers: usize) {
        self.note_followers.send_modify(|counts| {
            if followers == 0 {
                counts.remove(&note.name);
            } else {
                counts.insert(note.name.clone(), followers);
            }
        });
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
    plane
        .mount_subject(notes.clone())
        .expect("its subjects mount");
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

fn named(name: &str) -> NoteName {
    NoteName {
        name: name.to_owned(),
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

mod who_asks {
    use super::*;

    const HOLDS: &str = "a1b2c3d4.5f0c";
    const NOT_CHECKED: &str = "a1b2c3d4.60";

    /// One session, with one token.
    struct OneSession;

    fn session() -> Actor {
        Actor::Session {
            id: "a1b2c3d4".into(),
            address: Some("claude@komrade/fix-inbox".parse().expect("an address")),
        }
    }

    impl Proofs for OneSession {
        async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
            match token.reveal() {
                HOLDS => Ok(session()),
                NOT_CHECKED => Err(NotProven::NotKnown {
                    reason: "the sessions cannot be read".to_owned(),
                }),
                _ => Err(NotProven::DoesNotHold {
                    reason: "this session ended".to_owned(),
                }),
            }
        }
    }

    /// The notes on a plane that knows the one session, or that was handed no proofs.
    struct Asked {
        notes: NotesServer,
        socket: std::path::PathBuf,
        _server: ControlServer,
        _directory: TempDir,
    }

    impl Asked {
        fn on(plane: ControlPlane) -> Self {
            Self::serving(NotesServer::new(), plane)
        }

        fn serving(notes: NotesServer, mut plane: ControlPlane) -> Self {
            let directory = tempfile::tempdir().expect("a directory for the socket");
            let socket = directory.path().join("daemon.sock");
            let listener = UnixListener::bind(&socket).expect("a socket");
            plane.mount(notes.clone()).expect("the feature mounts");
            plane
                .mount_subject(notes.clone())
                .expect("its subjects mount");
            Self {
                notes,
                socket,
                _server: ControlServer::start(plane, listener),
                _directory: directory,
            }
        }

        fn with_proofs() -> Self {
            let mut plane = ControlPlane::new(ControlServerConfiguration::default());
            plane.prove_with(OneSession);
            Self::on(plane)
        }

        fn client(&self, token: Option<&str>) -> ControlClient {
            let configuration = ControlClientConfiguration {
                token: token.map(|token| Token::new(token).expect("a token")),
                ..ControlClientConfiguration::new(self.socket.clone())
            };
            ControlClient::new(configuration).expect("a client")
        }

        fn asked_by(&self) -> Vec<Actor> {
            self.notes.asked_by.lock().expect("who asked").clone()
        }
    }

    #[tokio::test]
    async fn a_feature_hears_which_session_asks_and_that_nobody_else_is_me() {
        let served = Asked::with_proofs();

        for (token, name) in [(Some(HOLDS), "first"), (None, "second")] {
            let added = served.client(token).send(note(name)).await;
            assert!(matches!(added, Ok(Ok(_))), "{added:?}");
        }

        assert_eq!(served.asked_by(), [session(), Actor::Me]);
    }

    #[tokio::test]
    async fn a_token_that_does_not_hold_reaches_no_feature_and_opens_no_stream() {
        let known = Asked::with_proofs();
        let without_proofs = Asked::on(ControlPlane::new(ControlServerConfiguration::default()));

        for (served, token) in [(&known, "a1b2c3d4.77"), (&without_proofs, HOLDS)] {
            let client = served.client(Some(token));

            let refused = client.send(note("first")).await.expect_err("refused");
            let SendError::NotProven { reason } = &*refused else {
                panic!("it is refused for another reason: {refused:?}")
            };
            assert!(!reason.contains(token), "the reason repeats the token");
            let no_stream = client.follow::<Notes>().await.map(|_| ());
            assert_eq!(*no_stream.expect_err("refused"), StreamError::NotProven);
            let no_subject = client.follow_subject::<Note>(&named("first")).await;
            assert_eq!(
                *no_subject.map(|_| ()).expect_err("refused"),
                SubjectStreamError::NotProven
            );
            assert_eq!(served.asked_by(), []);
        }
    }

    #[tokio::test]
    async fn a_token_that_cannot_be_checked_reaches_no_feature_and_is_not_refused_for_good() {
        let served = Asked::with_proofs();
        let client = served.client(Some(NOT_CHECKED));

        let sent = client
            .send(note("first"))
            .await
            .expect_err("not carried out");
        assert!(matches!(*sent, SendError::Unavailable { .. }), "{sent:?}");
        let no_stream = client.follow::<Notes>().await.map(|_| ());
        assert_eq!(*no_stream.expect_err("no stream"), StreamError::Unanswered);
        let no_subject = client.follow_subject::<Note>(&named("first")).await;
        assert_eq!(
            *no_subject.map(|_| ()).expect_err("no stream"),
            SubjectStreamError::Unreachable
        );
        assert_eq!(served.asked_by(), []);
    }

    #[tokio::test]
    async fn a_live_state_that_is_mine_alone_opens_for_no_session() {
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(OneSession);
        let notes = NotesServer {
            for_sessions: MayFollow::No,
            ..NotesServer::new()
        };
        let served = Asked::serving(notes, plane);

        let theirs = served.client(Some(HOLDS)).follow::<Notes>().await;
        assert_eq!(
            *theirs.map(|_| ()).expect_err("refused"),
            StreamError::NotAllowed
        );
        let mine = served.client(None).follow::<Notes>().await;
        assert!(mine.is_ok(), "{:?}", mine.err());
    }

    #[tokio::test]
    async fn a_subject_that_is_mine_alone_opens_for_no_session() {
        for (for_sessions, theirs) in [
            (MayFollow::No, Err(SubjectStreamError::NotAllowed)),
            (MayFollow::Yes, Ok(())),
        ] {
            let mut plane = ControlPlane::new(ControlServerConfiguration::default());
            plane.prove_with(OneSession);
            let notes = NotesServer {
                for_sessions,
                ..NotesServer::new()
            };
            let served = Asked::serving(notes, plane);
            let follow = async |token| {
                let client = served.client(token);
                let opened = client.follow_subject::<Note>(&named("first")).await;
                opened.map(|_| ()).map_err(|error| (*error).clone())
            };

            assert_eq!(follow(Some(HOLDS)).await, theirs);
            assert_eq!(follow(None).await, Ok(()));
            assert_eq!(
                follow(Some("another")).await,
                Err(SubjectStreamError::NotProven)
            );
        }
    }

    /// Who runs whoever asks: the agent of a session, nobody's, or it is not known.
    struct RunBy(Result<Option<Actor>, NotProven>);

    impl Proofs for RunBy {
        async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
            OneSession.prove(token).await
        }

        async fn who_runs(&self, process: u32) -> Result<Option<Actor>, NotProven> {
            assert_eq!(process, std::process::id());
            self.0.clone()
        }
    }

    #[tokio::test]
    async fn the_streams_of_a_subject_ask_who_follows_them_as_the_main_stream_does() {
        let not_known = NotProven::NotKnown {
            reason: "the sessions cannot be read".to_owned(),
        };
        for (runs, main, subject) in [
            (Ok(None), Ok(()), Ok(())),
            (
                Ok(Some(session())),
                Err(StreamError::NotAllowed),
                Err(SubjectStreamError::NotAllowed),
            ),
            (
                Err(not_known),
                Err(StreamError::NotProven),
                Err(SubjectStreamError::NotProven),
            ),
        ] {
            let mut plane = ControlPlane::new(ControlServerConfiguration::default());
            plane.prove_with(RunBy(runs));
            let notes = NotesServer {
                for_sessions: MayFollow::No,
                me_is: MeIs::NoAgent,
                ..NotesServer::new()
            };
            let served = Asked::serving(notes, plane);
            let client = served.client(None);

            let opened = client.follow::<Notes>().await.map(|_| ());
            assert_eq!(opened.map_err(|error| (*error).clone()), main);
            let opened = client.follow_subject::<Note>(&named("first")).await;
            let opened = opened.map(|_| ()).map_err(|error| (*error).clone());
            assert_eq!(opened, subject);
        }
    }

    #[tokio::test]
    async fn a_proof_of_another_kind_or_several_are_not_me() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let served = Asked::with_proofs();
        let body = r#"{"operation":"add-note","name":"first","text":"one"}"#;
        for proofs in [
            "Authorization: Basic dG9t\r\n",
            "Authorization: \r\n",
            "Authorization: Bearer \r\n",
            "Authorization: Bearer a1b2c3d4.5f0c\r\nAuthorization: Bearer a1b2c3d4.5f0c\r\n",
        ] {
            let mut connection = tokio::net::UnixStream::connect(&served.socket)
                .await
                .expect("a connection");
            let request = format!(
                "POST /api/notes/operations HTTP/1.1\r\nHost: komrade\r\nConnection: close\r\n\
                 Content-Type: application/json\r\n{proofs}Content-Length: {}\r\n\r\n{body}",
                body.len()
            );
            connection
                .write_all(request.as_bytes())
                .await
                .expect("written");
            let mut answer = String::new();
            connection
                .read_to_string(&mut answer)
                .await
                .expect("an answer");

            assert!(answer.starts_with("HTTP/1.1 401"), "{proofs:?}: {answer}");
        }
        assert_eq!(served.asked_by(), []);
    }

    #[tokio::test]
    async fn what_is_written_for_a_programmer_does_not_say_the_token() {
        let client = Asked::with_proofs().client(Some(HOLDS));

        let said = format!("{client:?}");
        assert!(!said.contains(HOLDS), "{said}");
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

/// The server stops while an operation is carried out that never ends.
mod stopping {
    use std::time::Instant;

    use komrade_control_server::WhenStopped;

    use super::*;

    struct NeverDone {
        when_stopped: WhenStopped,
        asked: watch::Sender<bool>,
        publisher: Publisher<NoteChange>,
    }

    impl FeatureServer for NeverDone {
        type Feature = Notes;

        async fn carry_out(&self, _: Actor, _: NoteOperation) -> Reply {
            self.asked.send_replace(true);
            std::future::pending().await
        }

        fn when_stopped(&self, _: &NoteOperation) -> WhenStopped {
            self.when_stopped
        }

        fn may_follow(&self, _: &Actor) -> MayFollow {
            MayFollow::Yes
        }

        async fn snapshot(&self) -> exn::Result<Snapshot<NoteState>, SnapshotError> {
            std::future::pending().await
        }

        fn publisher(&self) -> &Publisher<NoteChange> {
            &self.publisher
        }

        fn followers_changed(&self, _: usize) {}
    }

    /// How long a server takes to stop. Whoever asked hears that it does.
    async fn stops_after(when_stopped: WhenStopped, stop_timeout: Duration) -> Duration {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let socket = directory.path().join("daemon.sock");
        let listener = UnixListener::bind(&socket).expect("a socket");
        let (asked, mut is_asked) = watch::channel(false);
        let mut plane = ControlPlane::new(ControlServerConfiguration {
            stop_timeout,
            ..ControlServerConfiguration::default()
        });
        let feature = NeverDone {
            when_stopped,
            asked,
            publisher: Publisher::new(),
        };
        plane.mount(feature).expect("the feature mounts");
        let server = ControlServer::start(plane, listener);
        let client = ControlClient::new(ControlClientConfiguration::new(socket)).expect("a client");

        let stops = async {
            is_asked
                .wait_for(|asked| *asked)
                .await
                .expect("it is asked");
            let since = Instant::now();
            server.stop().await;
            since.elapsed()
        };
        let both = async { tokio::join!(client.send(note("first")), stops) };
        let (sent, took) = tokio::time::timeout(Duration::from_secs(20), both)
            .await
            .expect("whoever asked hears of it");
        let error = sent.expect_err("nothing was answered");
        assert!(matches!(*error, SendError::Unavailable { .. }), "{error:?}");
        took
    }

    #[tokio::test]
    async fn a_request_that_only_waits_is_let_go_of_at_once() {
        let long = Duration::from_secs(15);
        let took = stops_after(WhenStopped::LetsGo, long).await;
        assert!(took < long, "{took:?}");
    }

    #[tokio::test]
    async fn no_request_outlives_the_server_by_more_than_it_waits() {
        let short = Duration::from_millis(50);
        let took = stops_after(WhenStopped::Finishes, short).await;
        assert!(took >= short, "{took:?}");
    }
}

/// The feature stops running, as when its task ended.
mod closing {
    use super::*;

    fn is_closed(error: &StreamError) -> bool {
        matches!(error, StreamError::Closed { .. })
    }

    #[tokio::test]
    async fn every_stream_of_a_feature_that_does_not_run_any_more_ends_and_a_new_one_gets_no_snapshot()
     {
        let running = start(ControlServerConfiguration::default());
        running.notes.add(note("first")).expect("added");
        let mut feature = running.client.follow::<Notes>().await.expect("a stream");
        let mut subject = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        feature.next().await.expect("the snapshot");
        subject.next().await.expect("the snapshot");

        running.notes.publisher.close();
        running.notes.note_publisher.close();

        let ended = feature.next().await.expect_err("the stream ended");
        assert!(is_closed(&ended), "{ended:?}");
        let ended = subject.next().await.expect_err("the stream ended");
        assert!(
            matches!(*ended, SubjectStreamError::Closed { .. }),
            "{ended:?}"
        );
        let mut again = running.client.follow::<Notes>().await.expect("a stream");
        let refused = again.next().await.expect_err("no snapshot");
        assert!(is_closed(&refused), "{refused:?}");
        running.notes.wait_for_followers(0).await;
    }

    #[tokio::test]
    async fn an_operation_of_a_feature_that_does_not_run_any_more_is_not_carried_out() {
        let running = start(ControlServerConfiguration::default());

        running.notes.publisher.close();
        let answer = running.client.send(note("first")).await;

        let error = answer.expect_err("no answer of the feature");
        assert_eq!(
            *error,
            SendError::Unavailable {
                feature: Notes::NAME
            }
        );
        let state = running.notes.state.lock().expect("the state of the notes");
        assert!(state.1.is_empty());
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

    /// A client of the same daemon whose streams may be silent for `limit`.
    fn with_silence_limit(running: &Running, limit: Duration) -> ControlClient {
        ControlClient::new(ControlClientConfiguration {
            silence_limit: Some(limit),
            ..running.client.configuration().clone()
        })
        .expect("a client")
    }

    #[tokio::test]
    async fn a_stream_that_brings_nothing_for_the_silence_limit_ends_without_an_answer() {
        let configuration = ControlServerConfiguration {
            ping_interval: PingInterval::new(Duration::from_secs(3600)).expect("an interval"),
            ..ControlServerConfiguration::default()
        };
        let running = start(configuration);
        let client = with_silence_limit(&running, Duration::from_millis(100));

        let mut stream = client.follow::<Notes>().await.expect("a stream");
        soon(stream.next()).await.expect("the snapshot");

        let error = soon(stream.next()).await.expect_err("the daemon is silent");
        assert_eq!(*error, StreamError::Unanswered);
    }

    #[tokio::test]
    async fn a_message_above_the_limit_of_the_client_is_no_daemon_that_is_away() {
        let running = start(ControlServerConfiguration::default());
        let client = ControlClient::new(ControlClientConfiguration {
            largest_message: 16,
            ..running.client.configuration().clone()
        })
        .expect("a client");

        let mut stream = client.follow::<Notes>().await.expect("a stream");

        let error = soon(stream.next()).await.expect_err("it is too large");
        assert_eq!(*error, StreamError::TooLarge);
    }

    #[tokio::test]
    async fn the_pings_of_the_daemon_keep_a_stream_with_a_silence_limit_open() {
        let configuration = ControlServerConfiguration {
            ping_interval: PingInterval::new(Duration::from_millis(100)).expect("an interval"),
            ..ControlServerConfiguration::default()
        };
        let running = start(configuration);
        let client = with_silence_limit(&running, Duration::from_secs(1));

        let mut stream = client.follow::<Notes>().await.expect("a stream");
        soon(stream.next()).await.expect("the snapshot");

        // A paused clock goes on from one ping to the next, however busy the machine is.
        tokio::time::pause();
        let next = tokio::time::timeout(Duration::from_secs(2), stream.next()).await;
        assert!(next.is_err(), "nothing changed, and the stream ended");
    }
}

mod subject_streams {
    use super::*;

    type NoteMessage = StreamMessage<NoteText, NoteTextChange>;

    fn snapshot(revision: u64, text: &str) -> Snapshot<NoteText> {
        Snapshot {
            run: RUN,
            revision: Revision::new(revision),
            state: NoteText {
                text: text.to_owned(),
            },
        }
    }

    fn text_changed(revision: u64, text: &str) -> NoteMessage {
        StreamMessage::Change(Change {
            revision: Revision::new(revision),
            change: NoteTextChange::TextChanged {
                text: text.to_owned(),
            },
        })
    }

    /// A server that holds the notes `names`, none of them edited yet.
    fn start_with(configuration: ControlServerConfiguration, names: &[&str]) -> Running {
        let running = start(configuration);
        for name in names {
            running.notes.add(note(name)).expect("added");
        }
        running
    }

    #[tokio::test]
    async fn the_stream_of_a_subject_starts_with_the_snapshot_of_that_subject() {
        let running = start_with(ControlServerConfiguration::default(), &["first", "second"]);
        running.notes.edit("second", "edited");

        let mut stream = running
            .client
            .follow_subject::<Note>(&named("second"))
            .await
            .expect("a stream");

        // The feature is at its third revision by now, and the note at its first.
        assert_eq!(
            stream.next().await.expect("a message"),
            StreamMessage::Snapshot(snapshot(1, "edited"))
        );
    }

    #[tokio::test]
    async fn two_subjects_are_followed_side_by_side_each_with_its_own_revisions() {
        let running = start_with(ControlServerConfiguration::default(), &["first", "second"]);
        let mut first = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        let mut second = running
            .client
            .follow_subject::<Note>(&named("second"))
            .await
            .expect("a stream");
        first.next().await.expect("the snapshot");
        second.next().await.expect("the snapshot");

        running.notes.edit("second", "second, edited");
        running.notes.edit("first", "first, edited");
        running.notes.edit("first", "first, edited again");

        assert_eq!(
            first.next().await.expect("a message"),
            text_changed(1, "first, edited")
        );
        assert_eq!(
            first.next().await.expect("a message"),
            text_changed(2, "first, edited again")
        );
        assert_eq!(
            second.next().await.expect("a message"),
            text_changed(1, "second, edited")
        );
        // Nothing of the first note reached the second stream: its next message is its own next change.
        running.notes.edit("second", "second, edited again");
        assert_eq!(
            second.next().await.expect("a message"),
            text_changed(2, "second, edited again")
        );
    }

    #[tokio::test]
    async fn a_subject_is_followed_next_to_its_feature() {
        let running = start_with(ControlServerConfiguration::default(), &["first"]);
        let mut feature = running.client.follow::<Notes>().await.expect("a stream");
        let mut subject = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        feature.next().await.expect("the snapshot");
        subject.next().await.expect("the snapshot");

        running.notes.edit("first", "edited");

        assert_eq!(
            feature.next().await.expect("a message"),
            StreamMessage::Change(Change {
                revision: Revision::new(2),
                change: NoteChange::NoteEdited {
                    name: "first".to_owned(),
                    text: "edited".to_owned(),
                },
            })
        );
        assert_eq!(
            subject.next().await.expect("a message"),
            text_changed(1, "edited")
        );
    }

    #[tokio::test]
    async fn a_resync_of_one_subject_leaves_the_other_alone() {
        const BACKLOG: usize = 2;
        let configuration = ControlServerConfiguration {
            backlog: StreamBacklog::new(BACKLOG).expect("a backlog"),
            ..ControlServerConfiguration::default()
        };
        let running = start_with(configuration, &["first", "second"]);
        let mut first = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        let mut second = running
            .client
            .follow_subject::<Note>(&named("second"))
            .await
            .expect("a stream");
        first.next().await.expect("the snapshot");
        second.next().await.expect("the snapshot");

        // The test runs on one thread, so the server sends nothing until the test waits:
        // one change more than the backlog holds overflows the backlog of the first note.
        let texts = ["once", "twice", "thrice"];
        assert_eq!(texts.len(), BACKLOG + 1);
        for text in texts {
            running.notes.edit("first", text);
        }
        running.notes.edit("second", "once");

        assert_eq!(
            first.next().await.expect("a message"),
            StreamMessage::Resync(snapshot(3, "thrice"))
        );
        assert_eq!(
            second.next().await.expect("a message"),
            text_changed(1, "once")
        );
        running.notes.edit("first", "a fourth time");
        assert_eq!(
            first.next().await.expect("a message"),
            text_changed(4, "a fourth time")
        );
    }

    #[tokio::test]
    async fn the_feature_hears_how_many_follow_each_subject_as_they_come_and_go() {
        let running = start_with(ControlServerConfiguration::default(), &["first", "second"]);

        let first = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        running.notes.wait_for_followers_of("first", 1).await;
        let also_first = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        running.notes.wait_for_followers_of("first", 2).await;
        let second = running
            .client
            .follow_subject::<Note>(&named("second"))
            .await
            .expect("a stream");
        running.notes.wait_for_followers_of("second", 1).await;

        first.close().await;
        running.notes.wait_for_followers_of("first", 1).await;
        // A client that crashes sends no close frame: its connection goes away.
        drop(also_first);
        running.notes.wait_for_followers_of("first", 0).await;
        running.notes.wait_for_followers_of("second", 1).await;
        drop(second);
        running.notes.wait_for_followers_of("second", 0).await;
        // The followers of a subject are none of the feature.
        running.notes.wait_for_followers(0).await;
    }

    #[tokio::test]
    async fn a_follower_of_a_subject_that_answers_no_ping_no_longer_counts() {
        let configuration = ControlServerConfiguration {
            ping_interval: PingInterval::new(Duration::from_millis(50)).expect("an interval"),
            ..ControlServerConfiguration::default()
        };
        let running = start_with(configuration, &["first"]);

        // A stream answers pings only while its caller reads, and this caller never reads.
        let _silent = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        running.notes.wait_for_followers_of("first", 1).await;

        running.notes.wait_for_followers_of("first", 0).await;
    }

    #[tokio::test]
    async fn a_subject_that_the_feature_does_not_know_ends_its_stream_and_says_so() {
        let running = start_with(ControlServerConfiguration::default(), &["first"]);

        let mut stream = running
            .client
            .follow_subject::<Note>(&named("elsewhere"))
            .await
            .expect("a stream");

        let error = stream.next().await.expect_err("the stream ended");
        assert_eq!(*error, SubjectStreamError::NotKnown);
        running.notes.wait_for_followers_of("elsewhere", 0).await;
    }

    #[tokio::test]
    async fn a_kind_of_subject_that_the_feature_does_not_serve_has_no_stream() {
        let running = start(ControlServerConfiguration::default());

        let error = running
            .client
            .follow_subject::<Folder>(&named("first"))
            .await
            .err()
            .expect("no stream");

        assert_eq!(
            *error,
            SubjectStreamError::NotServed {
                feature: Notes::NAME,
                kind: Folder::KIND
            }
        );
    }

    #[tokio::test]
    async fn a_subject_of_a_feature_that_is_not_mounted_has_no_stream() {
        let running = start(ControlServerConfiguration::default());

        let error = running
            .client
            .follow_subject::<UnmountedThing>(&named("first"))
            .await
            .err()
            .expect("no stream");

        assert_eq!(
            *error,
            SubjectStreamError::NotServed {
                feature: Unmounted::NAME,
                kind: UnmountedThing::KIND
            }
        );
    }

    #[tokio::test]
    async fn a_query_that_names_no_subject_of_the_kind_gets_no_stream() {
        let running = start_with(ControlServerConfiguration::default(), &["first"]);
        let title = NoteTitle {
            title: "first".to_owned(),
        };

        let error = running
            .client
            .follow_subject::<MisnamedNote>(&title)
            .await
            .err()
            .expect("no stream");

        assert_eq!(*error, SubjectStreamError::Unreadable);
        running.notes.wait_for_followers_of("first", 0).await;
    }

    #[tokio::test]
    async fn a_server_that_stops_ends_the_stream_of_every_subject() {
        let running = start_with(ControlServerConfiguration::default(), &["first"]);
        let mut stream = running
            .client
            .follow_subject::<Note>(&named("first"))
            .await
            .expect("a stream");
        stream.next().await.expect("the snapshot");

        running.server.stop().await;

        let error = stream.next().await.expect_err("the stream ended");
        assert_eq!(*error, SubjectStreamError::Stopped);
    }
}

mod mounting {
    use komrade_control_server::{MountError, MountSubjectError};

    use super::*;

    #[test]
    fn a_kind_of_subject_is_mounted_once() {
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane
            .mount_subject(NotesServer::new())
            .expect("the subjects mount");

        let error = plane
            .mount_subject(NotesServer::new())
            .expect_err("mounted already");

        assert_eq!(
            error,
            MountSubjectError::Taken {
                feature: Notes::NAME,
                kind: Note::KIND
            }
        );
        assert_eq!(
            plane.subjects().collect::<Vec<_>>(),
            [(Notes::NAME, Note::KIND)]
        );
    }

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
    async fn a_kind_of_subject_that_is_not_mounted_is_not_served_and_the_answer_says_which() {
        let (_client, socket, _directory) = serve_merged();

        let of_a_mounted_feature = ask(&socket, "GET", "/api/notes/subjects/folder/stream").await;
        let of_no_feature = ask(&socket, "GET", "/api/elsewhere/subjects/folder/stream").await;

        assert_eq!(of_a_mounted_feature.0, "HTTP/1.1 501 Not Implemented");
        assert_eq!(
            of_a_mounted_feature.1,
            r#"{"error":"not-served","feature":"notes","subject":"folder"}"#
        );
        assert_eq!(of_no_feature.0, "HTTP/1.1 501 Not Implemented");
        assert_eq!(
            of_no_feature.1,
            r#"{"error":"not-served","feature":"elsewhere"}"#
        );
    }

    #[tokio::test]
    async fn the_other_api_answers_for_an_unmounted_feature_under_one_of_its_paths() {
        let (_client, socket, _directory) = serve_merged();

        // `/api/unmounted/{id}` of the other API takes the path, and it serves no `POST`.
        let (status, _) = ask(&socket, "POST", "/api/unmounted/operations").await;

        assert_eq!(status, "HTTP/1.1 405 Method Not Allowed");
    }
}

mod without_an_answer {
    use super::*;

    /// A client that waits for a moment only, and the socket it speaks to.
    fn hasty(directory: &TempDir) -> (ControlClient, std::path::PathBuf) {
        let socket = directory.path().join("daemon.sock");
        let mut configuration = ControlClientConfiguration::new(socket.clone());
        configuration.request_timeout = Duration::from_millis(100);
        let client = ControlClient::new(configuration).expect("a client");
        (client, socket)
    }

    const UNANSWERED: SendError = SendError::Unanswered {
        feature: "notes",
        operation: "add-note",
    };

    #[tokio::test]
    async fn a_daemon_that_does_not_run_was_asked_nothing() {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let (client, socket) = hasty(&directory);

        let sent = soon(client.send(note("first"))).await;
        let read = soon(client.snapshot::<Notes>()).await;
        // The socket of a daemon that was killed stays.
        drop(UnixListener::bind(&socket).expect("a socket"));
        let sent_later = soon(client.send(note("first"))).await;

        assert_eq!(*sent.expect_err("no daemon"), SendError::Unreachable);
        assert_eq!(*read.expect_err("no daemon"), StreamError::Unreachable);
        assert_eq!(*sent_later.expect_err("no daemon"), SendError::Unreachable);
    }

    #[tokio::test]
    async fn a_daemon_that_does_not_answer_in_time_may_have_done_it() {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let (client, socket) = hasty(&directory);
        // It takes connections, and nobody serves them.
        let _listener = UnixListener::bind(&socket).expect("a socket");

        let sent = soon(client.send(note("first"))).await;
        let read = soon(client.snapshot::<Notes>()).await;

        assert_eq!(*sent.expect_err("no answer"), UNANSWERED);
        assert_eq!(*read.expect_err("no answer"), StreamError::Unanswered);
    }

    #[tokio::test]
    async fn a_connection_that_breaks_may_have_done_it() {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let (client, socket) = hasty(&directory);
        let listener = UnixListener::bind(&socket).expect("a socket");
        tokio::spawn(async move {
            while let Ok((mut connection, _)) = listener.accept().await {
                let mut asked = [0; 16];
                let _ = tokio::io::AsyncReadExt::read(&mut connection, &mut asked).await;
            }
        });

        let sent = soon(client.send(note("first"))).await;

        assert_eq!(*sent.expect_err("no answer"), UNANSWERED);
    }

    #[tokio::test]
    async fn a_stream_that_opens_and_says_nothing_is_not_waited_for() {
        let directory = tempfile::tempdir().expect("a directory for the socket");
        let (client, socket) = hasty(&directory);
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane
            .mount(Speechless::default())
            .expect("the feature mounts");
        let _server = ControlServer::start(plane, UnixListener::bind(&socket).expect("a socket"));

        let read = soon(client.snapshot::<Notes>()).await;

        assert_eq!(*read.expect_err("no snapshot"), StreamError::Unanswered);
    }

    #[tokio::test]
    async fn the_snapshot_is_the_live_state_as_it_is_now() {
        let running = start(ControlServerConfiguration::default());
        running.notes.add(note("first")).expect("a new note");

        let read = soon(running.client.snapshot::<Notes>())
            .await
            .expect("a state");

        assert_eq!(read.notes, notes(&["first"]));
        running.notes.wait_for_followers(0).await;
    }

    /// The feature of the tests, whose live state never comes.
    #[derive(Default)]
    struct Speechless {
        publisher: Publisher<NoteChange>,
    }

    impl FeatureServer for Speechless {
        type Feature = Notes;

        async fn carry_out(&self, _: Actor, _: NoteOperation) -> Reply {
            std::future::pending().await
        }

        fn may_follow(&self, _: &Actor) -> MayFollow {
            MayFollow::Yes
        }

        async fn snapshot(&self) -> exn::Result<Snapshot<NoteState>, SnapshotError> {
            std::future::pending().await
        }

        fn publisher(&self) -> &Publisher<NoteChange> {
            &self.publisher
        }

        fn followers_changed(&self, _: usize) {}
    }
}
