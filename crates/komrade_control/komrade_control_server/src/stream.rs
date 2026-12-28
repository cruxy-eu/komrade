//! The live stream of one follower, of a feature or of one subject: its snapshot, the changes after it, a resync when
//! it fell behind, and the pings.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, close_code};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use komrade_control_api::{Change, Feature, SUBJECT_NOT_KNOWN, Snapshot, StreamMessage, Subject};
use serde::Serialize;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::backlog::Next;
use crate::liveness::{Liveness, PingDue};
use crate::plane::{Counted, CountedSubject, MountedFeature, MountedSubjects};
use crate::publisher::Following;
use crate::server::stopped;
use crate::{FeatureServer, PingInterval, StreamBacklog, SubjectServer, SubjectSnapshotError};

/// What every stream of one server shares.
#[derive(Clone)]
pub(crate) struct StreamContext {
    pub(crate) backlog: StreamBacklog,
    pub(crate) ping_interval: PingInterval,
    pub(crate) attach_timeout: Duration,
    pub(crate) stopping: watch::Receiver<bool>,
    /// How many streams are open, so a stop knows when the last one ended.
    pub(crate) open: Arc<watch::Sender<usize>>,
}

/// One open stream, which counts while it lives.
pub(crate) struct Open(Arc<watch::Sender<usize>>);

impl Open {
    pub(crate) fn new(open: &Arc<watch::Sender<usize>>) -> Self {
        open.send_modify(|open| *open += 1);
        Self(Arc::clone(open))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.send_modify(|open| *open = open.saturating_sub(1));
    }
}

/// Why a stream ended.
pub(crate) enum End {
    /// The client closed it, or its connection went away.
    Client,
    /// The client answered no ping, or took no message, for a whole interval.
    Silent,
    /// The server stops.
    Stopping,
    /// The feature does not run any more.
    Closed,
    /// The feature gave no snapshot.
    NoSnapshot,
    /// The feature does not know the subject of the stream.
    NotKnown,
    /// A message has no JSON form.
    Unwritable,
    /// The subject has no more bytes, and this is the message that tells the follower why.
    Ended(String),
    /// The feature attached nothing for the follower of the bytes of a subject.
    NotAttached,
    /// The follower sent what the server cannot read.
    Unreadable,
}

pub(crate) type Sender = SplitSink<WebSocket, Message>;

/// The live state that one stream carries: the one of a feature, or the one of one of its subjects.
pub(crate) trait Followed: Send + Sync {
    type State: Serialize + Send;
    type Change: Serialize + Send + Sync;
    /// What counts the follower of the stream, for as long as it lives.
    type Counted: Send;

    /// The name of the feature, for the log.
    const FEATURE: &'static str;
    /// The kind of subject of the stream, for the log. `None` for the stream of the feature itself.
    const SUBJECT: Option<&'static str>;

    /// The follower of this stream arrived.
    fn arrive(&self) -> Self::Counted;

    /// Follows every change from now on.
    fn follow(&self, backlog: StreamBacklog) -> Following<Self::Change>;

    /// The whole state now.
    fn snapshot(&self) -> impl Future<Output = Result<Snapshot<Self::State>, End>> + Send;
}

/// The stream of the live state of a feature.
pub(crate) struct FeatureStream<F>(pub(crate) Arc<MountedFeature<F>>);

impl<F: FeatureServer> Followed for FeatureStream<F> {
    type State = <F::Feature as Feature>::State;
    type Change = <F::Feature as Feature>::Change;
    type Counted = Counted<F>;

    const FEATURE: &'static str = <F::Feature as Feature>::NAME;
    const SUBJECT: Option<&'static str> = None;

    fn arrive(&self) -> Self::Counted {
        self.0.arrive()
    }

    fn follow(&self, backlog: StreamBacklog) -> Following<Self::Change> {
        self.0.feature.publisher().follow(backlog)
    }

    async fn snapshot(&self) -> Result<Snapshot<Self::State>, End> {
        self.0.feature.snapshot().await.map_err(|error| {
            tracing::error!(feature = Self::FEATURE, error = ?error, "no snapshot for a follower");
            End::NoSnapshot
        })
    }
}

/// The stream of the live state of one subject.
pub(crate) struct SubjectStream<S: SubjectServer> {
    pub(crate) mounted: Arc<MountedSubjects<S>>,
    pub(crate) subject: <S::Subject as Subject>::Name,
}

impl<S: SubjectServer> Followed for SubjectStream<S> {
    type State = <S::Subject as Subject>::State;
    type Change = <S::Subject as Subject>::Change;
    type Counted = CountedSubject<S>;

    const FEATURE: &'static str = <<S::Subject as Subject>::Feature as Feature>::NAME;
    const SUBJECT: Option<&'static str> = Some(<S::Subject as Subject>::KIND);

    fn arrive(&self) -> Self::Counted {
        self.mounted.arrive(&self.subject)
    }

    fn follow(&self, backlog: StreamBacklog) -> Following<Self::Change> {
        self.mounted
            .server
            .publisher()
            .follow(&self.subject, backlog)
    }

    async fn snapshot(&self) -> Result<Snapshot<Self::State>, End> {
        self.mounted
            .server
            .snapshot(&self.subject)
            .await
            .map_err(|error| match &*error {
                SubjectSnapshotError::NotKnown => End::NotKnown,
                SubjectSnapshotError::Unavailable => {
                    tracing::error!(
                        feature = Self::FEATURE,
                        subject = Self::SUBJECT,
                        name = ?self.subject,
                        error = ?error,
                        "no snapshot for a follower"
                    );
                    End::NoSnapshot
                }
            })
    }
}

/// Serves the stream of one follower of `followed` over `socket`, until one side ends it.
pub(crate) async fn serve<L: Followed>(followed: L, socket: WebSocket, context: StreamContext) {
    let _open = Open::new(&context.open);
    let _counted = followed.arrive();
    let (mut sender, mut receiver) = socket.split();
    let stream = Stream {
        followed: &followed,
        context: &context,
        opened: Instant::now(),
        liveness: Liveness::new(context.ping_interval),
    };
    let Err(end) = stream.run(&mut sender, &mut receiver).await;
    // A follower that takes no close frame holds up nothing.
    let _ = tokio::time::timeout(context.ping_interval.span(), close(sender, end)).await;
}

/// The stream of one follower, while it is served.
struct Stream<'a, L> {
    followed: &'a L,
    context: &'a StreamContext,
    opened: Instant,
    liveness: Liveness,
}

impl<L: Followed> Stream<'_, L> {
    async fn run(
        mut self,
        sender: &mut Sender,
        receiver: &mut SplitStream<WebSocket>,
    ) -> Result<Infallible, End> {
        // The server follows the changes before it takes the snapshot, so no change falls between the two.
        let following = self.followed.follow(self.context.backlog);
        // A snapshot of a feature that does not run would be stale, and a client would open its stream again at once.
        if following.is_closed() {
            return Err(End::Closed);
        }
        let snapshot = self.snapshot(&following).await?;
        self.tell(sender, &StreamMessage::<_, ()>::Snapshot(snapshot))
            .await?;
        let mut stopping = self.context.stopping.clone();
        let mut ping_due = pin!(tokio::time::sleep_until(
            self.opened + self.liveness.next_ping()
        ));
        loop {
            tokio::select! {
                biased;
                () = stopped(&mut stopping) => return Err(End::Stopping),
                frame = receiver.next() => match frame {
                    None | Some(Err(_) | Ok(Message::Close(_))) => return Err(End::Client),
                    // A follower sends nothing but the answers to pings, and whatever it sends says that it is there.
                    Some(Ok(_)) => self.liveness.heard(self.opened.elapsed()),
                },
                () = &mut ping_due => {
                    match self.liveness.due(self.opened.elapsed()) {
                        PingDue::Ping => {
                            deliver(sender, Message::Ping(Bytes::new()), self.liveness.taking_time()).await?;
                        }
                        PingDue::Silent => return Err(End::Silent),
                    }
                    ping_due.set(tokio::time::sleep_until(self.opened + self.liveness.next_ping()));
                },
                next = following.next() => match next {
                    Next::Change(revision, change) => {
                        let message = StreamMessage::<(), _>::Change(Change { revision, change: &*change });
                        self.tell(sender, &message).await?;
                    }
                    Next::Resync => {
                        let snapshot = self.snapshot(&following).await?;
                        self.tell(sender, &StreamMessage::<_, ()>::Resync(snapshot)).await?;
                    }
                    Next::Closed => return Err(End::Closed),
                },
            }
        }
    }

    /// The whole state now, after which the follower gets only the changes that the state does not hold.
    async fn snapshot(&self, following: &Following<L::Change>) -> Result<Snapshot<L::State>, End> {
        let snapshot = self.followed.snapshot().await?;
        following.synced(snapshot.revision);
        Ok(snapshot)
    }

    /// Sends one message as a text frame.
    async fn tell<S: Serialize, C: Serialize>(
        &self,
        sender: &mut Sender,
        message: &StreamMessage<S, C>,
    ) -> Result<(), End> {
        let text = serde_json::to_string(message).map_err(|error| {
            tracing::error!(feature = L::FEATURE, subject = L::SUBJECT, %error, "a message of the live stream has no JSON form");
            End::Unwritable
        })?;
        deliver(
            sender,
            Message::Text(text.into()),
            self.liveness.taking_time(),
        )
        .await?;
        Ok(())
    }
}

/// How a follower took one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Taken {
    /// The connection had room for it, which says nothing about the follower.
    AtOnce,
    /// The connection was full, and the follower read until there was room.
    AfterWaiting,
}

/// Sends one frame to a follower that takes it `within` that time.
/// One that reads nothing any more would hold the stream up for as long as its connection stays.
pub(crate) async fn deliver(
    sender: &mut Sender,
    frame: Message,
    within: Duration,
) -> Result<Taken, End> {
    let mut sending = pin!(sender.send(frame));
    if let Poll::Ready(sent) = futures::poll!(&mut sending) {
        return sent.map(|()| Taken::AtOnce).map_err(|_| End::Client);
    }
    tokio::select! {
        biased;
        sent = sending => sent.map(|()| Taken::AfterWaiting).map_err(|_| End::Client),
        () = tokio::time::sleep(within) => Err(End::Silent),
    }
}

/// Closes the stream, with a close frame that says why when the server ends it.
pub(crate) async fn close(mut sender: Sender, end: End) {
    let frame = |code, reason: &str| {
        Some(CloseFrame {
            code,
            reason: reason.into(),
        })
    };
    let frame = match end {
        End::Client => None,
        // A follower that reads nothing gets no word: the connection closes when the server lets go of it.
        End::Silent => return,
        End::Stopping => frame(close_code::AWAY, "the daemon stops"),
        End::Closed => frame(close_code::ERROR, "the feature does not run any more"),
        End::NoSnapshot => frame(
            close_code::ERROR,
            "the feature cannot give a snapshot of its live state",
        ),
        End::NotKnown => frame(SUBJECT_NOT_KNOWN, "the feature does not know the subject"),
        End::Ended(_) => frame(close_code::NORMAL, "the subject has no more bytes"),
        End::NotAttached => frame(
            close_code::ERROR,
            "the feature cannot attach to the subject",
        ),
        End::Unreadable => frame(
            close_code::PROTOCOL,
            "the daemon cannot read what the client sent",
        ),
        End::Unwritable => frame(
            close_code::ERROR,
            "a message of the live stream has no JSON form",
        ),
    };
    // A follower that went away hears nothing, and there is nothing else to tell it.
    let _ = match frame {
        Some(frame) => sender.send(Message::Close(Some(frame))).await,
        None => sender.close().await,
    };
}
