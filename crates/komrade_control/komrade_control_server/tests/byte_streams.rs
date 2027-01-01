//! The bytes of a subject, both ways, between a server and a client in one process, over a Unix socket.
//!
//! The feature of the tests is `plumbing`, whose subjects are its pipes. A test holds the far end of every attach.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use komrade_control_api::{Actor, AnyOperation, BYTES_PER_FRAME, ByteSubject, Feature, Token};
use komrade_control_client::{
    ByteReader, ByteWriter, ControlClient, ControlClientConfiguration, Received, SubjectStreamError,
};
use komrade_control_server::{
    AttachError, Attached, ByteInput, ByteOutput, ByteSubjectServer, ControlPlane, ControlServer,
    ControlServerConfiguration, MountSubjectError, NotProven, Output, PingInterval, Proofs,
};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

/// The feature of the tests. It has no operation and no live state.
struct Plumbing;

impl Feature for Plumbing {
    const NAME: &'static str = "plumbing";
    type Operation = NoOperation;
    type State = ();
    type Change = ();
}

#[derive(Deserialize)]
enum NoOperation {}

impl AnyOperation for NoOperation {
    const NAMES: &'static [&'static str] = &[];
}

/// The subject of the tests: one pipe.
struct Pipe;

impl ByteSubject for Pipe {
    type Feature = Plumbing;
    const KIND: &'static str = "pipe";
    type Name = PipeName;
    type View = Width;
    type End = PipeEnd;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PipeName {
    name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Width {
    width: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
enum PipeEnd {
    Burst { pressure: u32 },
    Dry,
    Clogged { by: String },
}

/// The pipes again, as a client that names one by another key than the server reads.
struct MisnamedPipe;

impl ByteSubject for MisnamedPipe {
    type Feature = Plumbing;
    const KIND: &'static str = Pipe::KIND;
    type Name = Width;
    type View = Width;
    type End = PipeEnd;
}

/// The pipes again, as a client that looks at one in a way that the server does not read.
struct MisviewedPipe;

impl ByteSubject for MisviewedPipe {
    type Feature = Plumbing;
    const KIND: &'static str = Pipe::KIND;
    type Name = PipeName;
    type View = PipeName;
    type End = PipeEnd;
}

/// A kind of subject that the feature serves no bytes of.
struct Drain;

impl ByteSubject for Drain {
    type Feature = Plumbing;
    const KIND: &'static str = "drain";
    type Name = PipeName;
    type View = Width;
    type End = PipeEnd;
}

/// A pipe that is there.
const OPEN: &str = "open";
/// A pipe that ran dry before anyone attached.
const DRY: &str = "dry";
/// A pipe that nobody can attach to.
const STUCK: &str = "stuck";

/// A pipe whose attach never comes to an end.
const HANGS: &str = "hangs";

/// What a follower sent.
#[derive(Debug, Clone, PartialEq)]
enum Heard {
    Bytes(Vec<u8>),
    View(Width),
}

/// The server side of the feature: it hands the far end of each attach to the test.
#[derive(Clone)]
struct Pipes {
    attached: mpsc::UnboundedSender<FarEnd>,
}

/// The far end of one attach. Each way holds one thing that the other side did not take yet.
struct FarEnd {
    /// The view that the follower attached with.
    view: Width,
    output: mpsc::Sender<Output<PipeEnd>>,
    input: mpsc::Receiver<Heard>,
    /// Says each time that the server asks for the next bytes and there are none.
    waits: Arc<Notify>,
}

struct PipeOutput {
    from_far_end: mpsc::Receiver<Output<PipeEnd>>,
    waits: Arc<Notify>,
}

struct PipeInput(mpsc::Sender<Heard>);

impl ByteSubjectServer for Pipes {
    type Subject = Pipe;
    type Output = PipeOutput;
    type Input = PipeInput;

    async fn attach(
        &self,
        pipe: &PipeName,
        view: Width,
    ) -> Result<Attached<PipeOutput, PipeInput>, AttachError<PipeEnd>> {
        match pipe.name.as_str() {
            OPEN | HANGS => {}
            DRY => return Err(AttachError::Ended { end: PipeEnd::Dry }),
            STUCK => {
                return Err(AttachError::Unavailable {
                    reason: "the valve is stuck".to_owned(),
                });
            }
            _ => return Err(AttachError::UnknownSubject),
        }
        let (output, from_far_end) = mpsc::channel(1);
        let (to_far_end, input) = mpsc::channel(1);
        let waits = Arc::new(Notify::new());
        self.attached
            .send(FarEnd {
                view,
                output,
                input,
                waits: Arc::clone(&waits),
            })
            .expect("the test holds the far ends");
        let attached = Attached {
            output: PipeOutput {
                from_far_end,
                waits,
            },
            input: PipeInput(to_far_end),
        };
        if pipe.name == HANGS {
            std::future::pending::<()>().await;
        }
        Ok(attached)
    }
}

impl ByteOutput for PipeOutput {
    type End = PipeEnd;

    async fn next(&mut self) -> Output<PipeEnd> {
        if self.from_far_end.is_empty() {
            self.waits.notify_one();
        }
        match self.from_far_end.recv().await {
            Some(output) => output,
            // The test let go of the far end without an end.
            None => std::future::pending().await,
        }
    }
}

impl ByteInput for PipeInput {
    type View = Width;

    async fn write(&mut self, bytes: &[u8]) {
        let _ = self.0.send(Heard::Bytes(bytes.to_vec())).await;
    }

    async fn change_view(&mut self, view: Width) {
        let _ = self.0.send(Heard::View(view)).await;
    }
}

impl FarEnd {
    async fn say(&self, bytes: &[u8]) {
        soon(self.output.send(Output::Bytes(bytes.to_vec())))
            .await
            .expect("the attach is there");
    }

    async fn end(&self, end: PipeEnd) {
        soon(self.output.send(Output::Ended(end)))
            .await
            .expect("the attach is there");
    }

    async fn hear(&mut self) -> Heard {
        soon(self.input.recv()).await.expect("the attach is there")
    }

    /// The next `length` bytes of the follower, however they were cut.
    async fn hear_bytes(&mut self, length: usize) -> Vec<u8> {
        let mut heard = Vec::new();
        while heard.len() < length {
            match self.hear().await {
                Heard::Bytes(bytes) => heard.extend(bytes),
                Heard::View(view) => panic!("bytes, and not {view:?}"),
            }
        }
        heard
    }

    /// Waits until the server let go of both halves of the attach.
    async fn wait_until_let_go(mut self) {
        soon(self.output.closed()).await;
        while soon(self.input.recv()).await.is_some() {}
    }
}

/// What `wait` gives, which a test does not wait for without an end.
async fn soon<T>(wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(60), wait)
        .await
        .expect("it comes in time")
}

/// A server of the feature of the tests on a socket of its own, and a client of it.
struct Running {
    server: ControlServer,
    client: ControlClient,
    socket: std::path::PathBuf,
    far_ends: mpsc::UnboundedReceiver<FarEnd>,
    _directory: TempDir,
}

/// No agent runs whoever attaches: the feature is not mounted here, so the server asks.
struct NoAgentAsks;

impl Proofs for NoAgentAsks {
    async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
        Err(NotProven::DoesNotHold {
            reason: "this daemon gives out no tokens".to_owned(),
        })
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }
}

fn start(configuration: ControlServerConfiguration) -> Running {
    let directory = tempfile::tempdir().expect("a directory for the socket");
    let socket = directory.path().join("daemon.sock");
    let listener = UnixListener::bind(&socket).expect("a socket");
    let (attached, far_ends) = mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(configuration);
    plane.prove_with(NoAgentAsks);
    plane
        .mount_byte_subject(Pipes { attached })
        .expect("the pipes mount");
    let server = ControlServer::start(plane, listener);
    let client =
        ControlClient::new(ControlClientConfiguration::new(socket.clone())).expect("a client");
    Running {
        server,
        client,
        socket,
        far_ends,
        _directory: directory,
    }
}

type Followed = (ByteReader<Pipe>, ByteWriter<Pipe>);

impl Running {
    async fn follow(&self, name: &str) -> Followed {
        soon(
            self.client
                .follow_bytes::<Pipe>(&named(name), &Width { width: 80 }),
        )
        .await
        .expect("a stream")
    }

    /// Follows the open pipe, with a view of its own, and returns the far end of the attach too.
    async fn attach(&mut self, width: u16) -> (Followed, FarEnd) {
        let followed = soon(
            self.client
                .follow_bytes::<Pipe>(&named(OPEN), &Width { width }),
        )
        .await
        .expect("a stream");
        let far_end = soon(self.far_ends.recv()).await.expect("an attach");
        (followed, far_end)
    }
}

fn named(name: &str) -> PipeName {
    PipeName {
        name: name.to_owned(),
    }
}

/// The next `length` bytes of the subject, however they were cut.
async fn read(reader: &mut ByteReader<Pipe>, length: usize) -> Vec<u8> {
    let mut read = Vec::new();
    while read.len() < length {
        match soon(reader.next()).await.expect("the stream is open") {
            Received::Bytes(bytes) => read.extend(bytes),
            Received::Ended(end) => panic!("bytes, and not {end:?}"),
        }
    }
    read
}

/// The `length` bytes from `start` on of a text in which a lost, repeated or moved piece shows.
fn numbered(start: usize, length: usize) -> Vec<u8> {
    (start..start + length)
        .map(|at| u8::try_from(at % 251).expect("less than 251"))
        .collect()
}

/// Far more bytes than the sockets and the buffers between a client and an attach hold.
const MANY: usize = 32 * 1024 * 1024;

#[tokio::test]
async fn a_token_that_does_not_hold_attaches_to_nothing() {
    let mut running = start(ControlServerConfiguration::default());
    let configuration = ControlClientConfiguration {
        token: Some(Token::new("a1b2c3d4.77").expect("a token")),
        ..ControlClientConfiguration::new(running.socket.clone())
    };
    let client = ControlClient::new(configuration).expect("a client");

    let refused = soon(client.follow_bytes::<Pipe>(&named(OPEN), &Width { width: 80 })).await;

    let error = refused.map(|_| ()).expect_err("refused");
    assert_eq!(*error, SubjectStreamError::NotProven);
    assert!(running.far_ends.try_recv().is_err(), "nothing was attached");
}

#[tokio::test]
async fn bytes_go_both_ways() {
    let mut running = start(ControlServerConfiguration::default());
    let ((mut reader, mut writer), mut far_end) = running.attach(80).await;

    far_end.say(b"\x1b[2J\xff\x00").await;
    assert_eq!(read(&mut reader, 6).await, b"\x1b[2J\xff\x00");

    writer.write(b"ls\r").await.expect("the stream is open");
    assert_eq!(far_end.hear().await, Heard::Bytes(b"ls\r".to_vec()));

    far_end.say(b"one two").await;
    assert_eq!(read(&mut reader, 7).await, b"one two");
}

#[tokio::test]
async fn a_view_comes_with_the_attach_and_a_later_one_in_its_place_among_the_bytes() {
    let mut running = start(ControlServerConfiguration::default());
    let ((_reader, mut writer), mut far_end) = running.attach(80).await;
    assert_eq!(far_end.view, Width { width: 80 });

    writer.write(b"a").await.expect("the stream is open");
    writer
        .change_view(&Width { width: 120 })
        .await
        .expect("the stream is open");
    writer.write(b"b").await.expect("the stream is open");

    assert_eq!(far_end.hear().await, Heard::Bytes(b"a".to_vec()));
    assert_eq!(far_end.hear().await, Heard::View(Width { width: 120 }));
    assert_eq!(far_end.hear().await, Heard::Bytes(b"b".to_vec()));
}

#[tokio::test]
async fn two_followers_of_one_subject_share_nothing() {
    let mut running = start(ControlServerConfiguration::default());
    let ((mut wide, wide_writer), wide_end) = running.attach(200).await;
    let ((mut narrow, mut narrow_writer), mut narrow_end) = running.attach(40).await;
    assert_eq!(wide_end.view, Width { width: 200 });
    assert_eq!(narrow_end.view, Width { width: 40 });

    wide_end.say(b"wide").await;
    narrow_end.say(b"narrow").await;
    assert_eq!(read(&mut wide, 4).await, b"wide");
    assert_eq!(read(&mut narrow, 6).await, b"narrow");

    drop((wide, wide_writer));
    wide_end.wait_until_let_go().await;
    narrow_writer
        .write(b"on")
        .await
        .expect("the stream is open");
    assert_eq!(narrow_end.hear().await, Heard::Bytes(b"on".to_vec()));
}

#[tokio::test]
async fn the_end_comes_after_the_last_byte_and_says_why() {
    let mut running = start(ControlServerConfiguration::default());
    let ((mut reader, _writer), far_end) = running.attach(80).await;

    far_end.say(b"the last words").await;
    far_end.end(PipeEnd::Burst { pressure: 9 }).await;

    assert_eq!(read(&mut reader, 14).await, b"the last words");
    let ended = Received::Ended(PipeEnd::Burst { pressure: 9 });
    assert_eq!(soon(reader.next()).await.expect("an end"), ended);
    assert_eq!(soon(reader.next()).await.expect("the same end"), ended);
    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn a_subject_that_ended_before_the_attach_says_why_too() {
    let running = start(ControlServerConfiguration::default());

    let (mut reader, _writer) = running.follow(DRY).await;

    assert_eq!(
        soon(reader.next()).await.expect("an end"),
        Received::Ended(PipeEnd::Dry)
    );
}

#[tokio::test]
async fn a_subject_that_the_feature_does_not_know_ends_its_stream_and_says_so() {
    let running = start(ControlServerConfiguration::default());

    let (mut reader, _writer) = running.follow("elsewhere").await;

    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(*error, SubjectStreamError::NotKnown);
}

#[tokio::test]
async fn an_attach_that_fails_closes_the_stream() {
    let running = start(ControlServerConfiguration::default());

    let (mut reader, _writer) = running.follow(STUCK).await;

    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(
        *error,
        SubjectStreamError::Closed {
            reason: "the feature cannot attach to the subject".to_owned()
        }
    );
}

#[tokio::test]
async fn the_attach_of_a_client_that_goes_away_is_let_go() {
    let mut running = start(ControlServerConfiguration::default());

    let ((_reader, writer), far_end) = running.attach(80).await;
    soon(writer.close()).await;
    far_end.wait_until_let_go().await;

    // A client that crashes sends no close frame: its connection goes away.
    let (followed, far_end) = running.attach(80).await;
    drop(followed);
    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn an_attach_that_waits_for_its_next_bytes_is_let_go_at_once_when_the_client_goes_away() {
    // No ping comes in this test, so nothing but the connection says that the client went.
    let mut running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_secs(3600)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });
    let ((mut reader, writer), far_end) = running.attach(80).await;
    soon(far_end.waits.notified()).await;
    far_end.say(b"the last bytes").await;
    assert_eq!(read(&mut reader, 14).await, b"the last bytes");
    soon(far_end.waits.notified()).await;

    drop((reader, writer));

    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn the_attach_of_a_client_that_answers_no_ping_is_let_go() {
    let mut running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_millis(50)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });

    // A stream answers pings only while its caller reads, and this caller never reads.
    let (_silent, far_end) = running.attach(80).await;

    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn a_slow_reader_holds_the_source_back_and_loses_nothing() {
    /// How far the source may be ahead of the reader: what the sockets and the buffers between them hold.
    const AHEAD: usize = 8 * 1024 * 1024;

    let mut running = start(ControlServerConfiguration::default());
    let ((mut reader, _writer), far_end) = running.attach(80).await;
    let said = Arc::new(AtomicUsize::new(0));
    let saying = tokio::spawn({
        let said = Arc::clone(&said);
        async move {
            // A chunk is larger than a frame, and no multiple of one.
            let chunk = BYTES_PER_FRAME + 1000;
            let mut start = 0;
            while start < MANY {
                let length = chunk.min(MANY - start);
                far_end.say(&numbered(start, length)).await;
                start += length;
                said.store(start, Ordering::SeqCst);
            }
            far_end.end(PipeEnd::Dry).await;
        }
    });

    // The source goes on until it is held back, however slow the machine is.
    let mut before = 0;
    let held_at = loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let now = said.load(Ordering::SeqCst);
        if now > 0 && now == before {
            break now;
        }
        before = now;
    };
    assert!(
        held_at <= AHEAD,
        "the source said {held_at} bytes to nobody"
    );
    let mut read = 0;
    loop {
        let ahead = said.load(Ordering::SeqCst).saturating_sub(read);
        assert!(ahead <= AHEAD, "the source is {ahead} bytes ahead");
        match soon(reader.next()).await.expect("the stream is open") {
            Received::Bytes(bytes) => {
                assert!(
                    bytes == numbered(read, bytes.len()),
                    "other bytes at {read}"
                );
                read += bytes.len();
            }
            Received::Ended(end) => {
                assert_eq!(end, PipeEnd::Dry);
                break;
            }
        }
    }

    assert_eq!(read, MANY);
    soon(saying).await.expect("the source said everything");
}

#[tokio::test]
async fn an_attach_that_takes_nothing_holds_the_writer_back_and_not_the_reader() {
    let mut running = start(ControlServerConfiguration::default());
    let ((mut reader, mut writer), mut far_end) = running.attach(80).await;
    let writing = tokio::spawn(async move {
        writer
            .write(&numbered(0, MANY))
            .await
            .expect("the stream is open");
        writer
    });

    for _ in 0..100 {
        far_end.say(b"still here").await;
        assert_eq!(read(&mut reader, 10).await, b"still here");
    }
    assert!(!writing.is_finished(), "the writer is held back");

    let heard = far_end.hear_bytes(MANY).await;
    assert!(heard == numbered(0, MANY), "every byte, in order");
    soon(writing).await.expect("everything was written");
}

#[tokio::test]
async fn a_server_that_stops_ends_the_stream_and_lets_go_of_the_attach() {
    let mut running = start(ControlServerConfiguration::default());
    let ((mut reader, _writer), far_end) = running.attach(80).await;

    soon(running.server.stop()).await;

    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(*error, SubjectStreamError::Stopped);
    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn a_kind_of_subject_with_no_bytes_has_no_stream() {
    let running = start(ControlServerConfiguration::default());

    let error = soon(
        running
            .client
            .follow_bytes::<Drain>(&named(OPEN), &Width { width: 80 }),
    )
    .await
    .err()
    .expect("no stream");

    assert_eq!(
        *error,
        SubjectStreamError::NotServed {
            feature: Plumbing::NAME,
            kind: Drain::KIND
        }
    );
}

#[tokio::test]
async fn a_query_that_names_no_subject_of_the_kind_gets_no_stream() {
    let running = start(ControlServerConfiguration::default());

    let error = soon(
        running
            .client
            .follow_bytes::<MisnamedPipe>(&Width { width: 1 }, &Width { width: 80 }),
    )
    .await
    .err()
    .expect("no stream");

    assert_eq!(*error, SubjectStreamError::Unreadable);
}

#[tokio::test]
async fn a_view_that_the_server_cannot_read_ends_the_stream() {
    let running = start(ControlServerConfiguration::default());

    let (mut reader, _writer) = soon(
        running
            .client
            .follow_bytes::<MisviewedPipe>(&named(OPEN), &named("no width")),
    )
    .await
    .expect("a stream");

    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(*error, SubjectStreamError::Unreadable);
}

#[test]
fn a_kind_of_subject_is_mounted_with_its_bytes_once() {
    let (attached, _far_ends) = mpsc::unbounded_channel();
    let pipes = Pipes { attached };
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());

    assert_eq!(plane.mount_byte_subject(pipes.clone()), Ok(()));
    assert_eq!(
        plane.mount_byte_subject(pipes),
        Err(MountSubjectError::Taken {
            feature: Plumbing::NAME,
            kind: Pipe::KIND
        })
    );
}

#[tokio::test]
async fn a_client_that_is_held_back_is_not_taken_for_gone() {
    let mut running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_secs(1)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });
    let ((mut reader, mut writer), mut far_end) = running.attach(80).await;
    // The client answers pings, and the server reads none of the answers while it holds the client back.
    let reading = tokio::spawn(async move { reader.next().await });
    let writing = tokio::spawn(async move {
        writer
            .write(&numbered(0, MANY))
            .await
            .expect("the stream is open");
        writer
    });

    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(!writing.is_finished(), "the writer is held back");

    let heard = far_end.hear_bytes(MANY).await;
    assert!(heard == numbered(0, MANY), "every byte, in order");
    let _writer = soon(writing).await.expect("everything was written");
    far_end.say(b"still here").await;
    let received = soon(reading).await.expect("the reader ran");
    assert_eq!(
        received.expect("the stream is open"),
        Received::Bytes(b"still here".to_vec())
    );
}

#[tokio::test]
async fn a_client_that_reads_slowly_is_not_taken_for_gone() {
    /// How many frames the client takes its time for: three pings long, with each ping behind the frames before it.
    /// A system may make room only once most of a full connection was read, which stays well within one ping.
    const SLOW_FRAMES: usize = 30;

    let mut running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_secs(2)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });
    let ((mut reader, _writer), far_end) = running.attach(80).await;
    let saying = tokio::spawn(async move {
        let mut start = 0;
        while start < MANY {
            far_end.say(&numbered(start, BYTES_PER_FRAME)).await;
            start += BYTES_PER_FRAME;
        }
        far_end
    });

    let mut read = 0;
    let mut frames = 0;
    while read < MANY {
        if frames < SLOW_FRAMES {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        frames += 1;
        match soon(reader.next()).await.expect("the stream is open") {
            Received::Bytes(bytes) => {
                assert!(
                    bytes == numbered(read, bytes.len()),
                    "other bytes at {read}"
                );
                read += bytes.len();
            }
            Received::Ended(end) => panic!("bytes, and not {end:?}"),
        }
    }
    soon(saying).await.expect("the source said everything");
}

#[tokio::test]
async fn a_client_that_still_types_reads_why_the_stream_ended() {
    let mut running = start(ControlServerConfiguration::default());

    // The attach takes nothing, so what the client types is still on its way when the bytes end.
    let ((mut reader, mut writer), far_end) = running.attach(80).await;
    let typing = tokio::spawn(async move { writer.write(&numbered(0, MANY)).await });
    far_end.say(b"the last words").await;
    far_end.end(PipeEnd::Dry).await;
    far_end.wait_until_let_go().await;
    soon(typing)
        .await
        .expect("the writer ran")
        .expect("what is typed after the end goes by");
    assert_eq!(read(&mut reader, 14).await, b"the last words");
    assert_eq!(
        soon(reader.next()).await.expect("an end"),
        Received::Ended(PipeEnd::Dry)
    );

    let (mut reader, mut writer) = running.follow("elsewhere").await;
    soon(writer.write(&numbered(0, MANY)))
        .await
        .expect("what is typed to nothing goes by");
    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(*error, SubjectStreamError::NotKnown);
}

#[tokio::test]
async fn the_attach_is_let_go_before_the_client_read_the_end() {
    // No frame is given up on in the time of this test.
    let mut running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_secs(3600)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });
    let ((mut reader, _writer), far_end) = running.attach(80).await;
    // More than the connection holds, so telling the end lasts until the client reads.
    let end = PipeEnd::Clogged {
        by: "hair ".repeat(MANY / 20),
    };

    far_end.end(end.clone()).await;
    far_end.wait_until_let_go().await;

    let ended = soon(reader.next()).await.expect("an end");
    assert!(ended == Received::Ended(end), "the whole end");
}

#[tokio::test]
async fn an_attach_that_hangs_is_let_go_and_the_client_hears_that_it_failed() {
    let mut running = start(ControlServerConfiguration {
        attach_timeout: Duration::from_secs(2),
        ..ControlServerConfiguration::default()
    });

    let (mut reader, _writer) = running.follow(HANGS).await;
    let far_end = soon(running.far_ends.recv()).await.expect("an attach");

    far_end.wait_until_let_go().await;
    let error = soon(reader.next()).await.expect_err("the stream ended");
    assert_eq!(
        *error,
        SubjectStreamError::Closed {
            reason: "the feature cannot attach to the subject".to_owned()
        }
    );
}

#[tokio::test]
async fn a_blocked_stream_ends_when_the_client_lets_go_of_both_halves() {
    let mut running = start(ControlServerConfiguration::default());
    let mut hasty = running.client.configuration().clone();
    hasty.request_timeout = Duration::from_secs(2);
    running.client = ControlClient::new(hasty).expect("a client");
    let ((reader, mut writer), far_end) = running.attach(80).await;

    // The attach takes nothing, until the connection is full.
    let blocked =
        tokio::time::timeout(Duration::from_secs(1), writer.write(&numbered(0, MANY))).await;
    assert!(blocked.is_err(), "the writer is held back");
    soon(writer.close()).await;
    drop(reader);

    // The server reads nothing from the client now, and notices as it writes to it.
    far_end.say(b"anyone there?").await;
    far_end.wait_until_let_go().await;
}

/// The bytes of the open pipe as a client that sends whatever frames it likes.
async fn open_by_hand(running: &Running) -> WebSocketStream<UnixStream> {
    let socket = UnixStream::connect(&running.client.configuration().socket)
        .await
        .expect("a connection");
    let url = format!("ws://komrade/api/plumbing/subjects/pipe/bytes?name={OPEN}");
    let (stream, _) = soon(tokio_tungstenite::client_async(url, socket))
        .await
        .expect("a stream");
    stream
}

/// The code of the close frame that ends `stream`.
async fn close_code(stream: &mut WebSocketStream<UnixStream>) -> u16 {
    match soon(stream.next()).await {
        Some(Ok(Message::Close(Some(frame)))) => frame.code.into(),
        other => panic!("a close frame, and not {other:?}"),
    }
}

#[tokio::test]
async fn bytes_before_the_first_view_are_not_read() {
    let running = start(ControlServerConfiguration::default());
    let mut stream = open_by_hand(&running).await;

    soon(stream.send(Message::Binary(b"ls\r".as_slice().into())))
        .await
        .expect("the stream is open");

    assert_eq!(close_code(&mut stream).await, 1002);
}

#[tokio::test]
async fn a_frame_that_is_too_large_is_not_read() {
    let mut running = start(ControlServerConfiguration::default());
    let mut stream = open_by_hand(&running).await;
    let view = r#"{ "message": "view", "view": { "width": 80 } }"#;
    soon(stream.send(Message::Text(view.into())))
        .await
        .expect("the stream is open");
    let far_end = soon(running.far_ends.recv()).await.expect("an attach");

    // The daemon may close while the frame is still on its way.
    let _ = soon(stream.send(Message::Binary(vec![0; BYTES_PER_FRAME + 1].into()))).await;

    assert_eq!(close_code(&mut stream).await, 1002);
    far_end.wait_until_let_go().await;
}

#[tokio::test]
async fn a_client_that_never_closes_loses_its_connection_after_the_reason() {
    let running = start(ControlServerConfiguration {
        ping_interval: PingInterval::new(Duration::from_millis(500)).expect("an interval"),
        ..ControlServerConfiguration::default()
    });
    let mut stream = open_by_hand(&running).await;
    soon(stream.send(Message::Binary(b"ls".as_slice().into())))
        .await
        .expect("the stream is open");
    assert_eq!(close_code(&mut stream).await, 1002);

    // The client read the reason, and answers nothing: only the connection under its stream is looked at from here.
    let connection = stream.get_ref();
    let closed = async {
        loop {
            connection.readable().await.expect("a connection");
            match connection.try_read(&mut [0; 64]) {
                Ok(0) => break,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                other => panic!("the end of the connection, and not {other:?}"),
            }
        }
    };
    soon(closed).await;
}
