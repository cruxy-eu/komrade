//! The live stream of one follower: its snapshot, the changes after it, a resync when it fell behind, and the pings.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, close_code};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use komrade_control_api::{Change, Feature, Snapshot, StreamMessage};
use serde::Serialize;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::backlog::Next;
use crate::liveness::{Liveness, PingDue};
use crate::plane::MountedFeature;
use crate::publisher::Following;
use crate::server::stopped;
use crate::{FeatureServer, PingInterval, StreamBacklog};

/// What every stream of one server shares.
#[derive(Clone)]
pub(crate) struct StreamContext {
    pub(crate) backlog: StreamBacklog,
    pub(crate) ping_interval: PingInterval,
    pub(crate) stopping: watch::Receiver<bool>,
    /// How many streams are open, so a stop knows when the last one ended.
    pub(crate) open: Arc<watch::Sender<usize>>,
}

/// One open stream, which counts while it lives.
struct Open(Arc<watch::Sender<usize>>);

impl Open {
    fn new(open: &Arc<watch::Sender<usize>>) -> Self {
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
enum End {
    /// The client closed it, or its connection went away.
    Client,
    /// The client answered no ping, or took no message, for a whole interval.
    Silent,
    /// The server stops.
    Stopping,
    /// The feature gave no snapshot.
    NoSnapshot,
    /// A message has no JSON form.
    Unwritable,
}

type Sender = SplitSink<WebSocket, Message>;

/// Serves the live stream of one follower of `mounted` over `socket`, until one side ends it.
pub(crate) async fn serve<F: FeatureServer>(
    mounted: Arc<MountedFeature<F>>,
    socket: WebSocket,
    context: StreamContext,
) {
    let _open = Open::new(&context.open);
    let _counted = mounted.arrive();
    let (mut sender, mut receiver) = socket.split();
    let stream = Stream {
        feature: &mounted.feature,
        context: &context,
        opened: Instant::now(),
        liveness: Liveness::new(context.ping_interval),
    };
    let Err(end) = stream.run(&mut sender, &mut receiver).await;
    // A follower that takes no close frame holds up nothing.
    let _ = tokio::time::timeout(context.ping_interval.span(), close(sender, end)).await;
}

/// The stream of one follower, while it is served.
struct Stream<'a, F> {
    feature: &'a F,
    context: &'a StreamContext,
    opened: Instant,
    liveness: Liveness,
}

impl<F: FeatureServer> Stream<'_, F> {
    async fn run(
        mut self,
        sender: &mut Sender,
        receiver: &mut SplitStream<WebSocket>,
    ) -> Result<Infallible, End> {
        // The server follows the feature before it takes the snapshot, so no change falls between the two.
        let following = self.feature.publisher().follow(self.context.backlog);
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
                        PingDue::Ping => self.deliver(sender, Message::Ping(Bytes::new())).await?,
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
                },
            }
        }
    }

    /// The whole state now, after which the follower gets only the changes that the state does not hold.
    async fn snapshot(
        &self,
        following: &Following<<F::Feature as Feature>::Change>,
    ) -> Result<Snapshot<<F::Feature as Feature>::State>, End> {
        match self.feature.snapshot().await {
            Ok(snapshot) => {
                following.synced(snapshot.revision);
                Ok(snapshot)
            }
            Err(error) => {
                tracing::error!(feature = <F::Feature as Feature>::NAME, error = ?error, "no snapshot for a follower");
                Err(End::NoSnapshot)
            }
        }
    }

    /// Sends one message as a text frame.
    async fn tell<S: Serialize, C: Serialize>(
        &self,
        sender: &mut Sender,
        message: &StreamMessage<S, C>,
    ) -> Result<(), End> {
        let text = serde_json::to_string(message).map_err(|error| {
            tracing::error!(feature = <F::Feature as Feature>::NAME, %error, "a message of the live stream has no JSON form");
            End::Unwritable
        })?;
        self.deliver(sender, Message::Text(text.into())).await
    }

    /// Sends one frame to a follower that takes it within an interval of the pings.
    /// One that reads nothing any more would hold the stream up for as long as its connection stays.
    async fn deliver(&self, sender: &mut Sender, frame: Message) -> Result<(), End> {
        tokio::select! {
            biased;
            sent = sender.send(frame) => sent.map_err(|_| End::Client),
            () = tokio::time::sleep(self.liveness.taking_time()) => Err(End::Silent),
        }
    }
}

/// Closes the stream, with a close frame that says why when the server ends it.
async fn close(mut sender: Sender, end: End) {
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
        End::NoSnapshot => frame(
            close_code::ERROR,
            "the feature cannot give a snapshot of its live state",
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
