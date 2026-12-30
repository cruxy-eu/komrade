//! The live streams that one client follows: the one of a feature, and the one of a subject.

use std::marker::PhantomData;
use std::time::Duration;

use exn::{Exn, ResultExt};
use futures::{FutureExt, SinkExt, Stream, StreamExt};
use komrade_control_api::{Feature, StreamMessage, Subject};
use serde::de::DeserializeOwned;
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::exchange::{StreamEnd, read_message};
use crate::{StreamError, SubjectStreamError};

/// The live stream of the feature `F`: the snapshot first, then every change, and a resync when the client fell
/// behind.
///
/// A message is a state, and no difference: applying it again changes nothing.
/// The stream ends at the first error, and does not reconnect:
/// the client [follows](crate::ControlClient::follow) the feature again, and the new stream starts with a snapshot.
///
/// The daemon asks every follower at an interval whether it is still there, with a ping.
/// The stream answers while its caller waits for its [next message](Self::next).
/// A caller that stops reading for longer than that interval is taken for gone: the daemon ends the stream.
pub struct LiveStream<F: Feature> {
    frames: Frames<StreamError>,
    feature: PhantomData<fn() -> F>,
}

impl<F: Feature> LiveStream<F> {
    pub(crate) fn new(
        socket: WebSocketStream<UnixStream>,
        silence_limit: Option<Duration>,
    ) -> Self {
        Self {
            frames: Frames::new(socket, silence_limit),
            feature: PhantomData,
        }
    }

    /// The next message. Waits as long as it takes, or until the daemon was silent for the
    /// [silence limit](crate::ControlClientConfiguration::silence_limit).
    ///
    /// # Errors
    ///
    /// [`StreamError::Unanswered`] when the stream broke or was silent for too long,
    /// [`StreamError::Stopped`] when the daemon stops,
    /// [`StreamError::Closed`] when the daemon closed it for another reason,
    /// and [`StreamError::Unreadable`] when a message is none that the client knows: the daemon is of another version.
    /// The stream then ends, and every later call returns the same error.
    pub async fn next(&mut self) -> exn::Result<StreamMessage<F::State, F::Change>, StreamError> {
        self.frames.next().await
    }

    /// Ends the stream, and tells the daemon so. Letting go of the stream ends it too, without a word.
    pub async fn close(self) {
        self.frames.close().await;
    }
}

/// The live stream of one subject of the kind `S`: its snapshot first, then every change of it, and a resync when
/// the client fell behind.
///
/// It carries the messages of a [`LiveStream`], with revisions that count for this one subject, and it ends and
/// answers pings the same way.
/// Following it is how a client says that it looks at the subject, and the daemon works on the subject for as long
/// as someone does: a client that looks elsewhere [closes](Self::close) the stream, or lets go of it.
pub struct SubjectStream<S: Subject> {
    frames: Frames<SubjectStreamError>,
    subject: PhantomData<fn() -> S>,
}

impl<S: Subject> SubjectStream<S> {
    pub(crate) fn new(
        socket: WebSocketStream<UnixStream>,
        silence_limit: Option<Duration>,
    ) -> Self {
        Self {
            frames: Frames::new(socket, silence_limit),
            subject: PhantomData,
        }
    }

    /// The next message. Waits as long as it takes, or until the daemon was silent for the
    /// [silence limit](crate::ControlClientConfiguration::silence_limit).
    ///
    /// # Errors
    ///
    /// [`SubjectStreamError::NotKnown`] when the feature does not know the subject,
    /// [`SubjectStreamError::Unreachable`] when the stream broke or was silent for too long,
    /// [`SubjectStreamError::Stopped`] when the daemon stops,
    /// [`SubjectStreamError::Closed`] when the daemon closed it for another reason,
    /// and [`SubjectStreamError::Unreadable`] when a message is none that the client knows: the daemon is newer.
    /// The stream then ends, and every later call returns the same error.
    pub async fn next(
        &mut self,
    ) -> exn::Result<StreamMessage<S::State, S::Change>, SubjectStreamError> {
        self.frames.next().await
    }

    /// Ends the stream, and tells the daemon so. Letting go of the stream ends it too, without a word.
    pub async fn close(self) {
        self.frames.close().await;
    }
}

/// The frames of one stream, of whichever state, which ends with an `E`.
struct Frames<E> {
    socket: WebSocketStream<UnixStream>,
    /// How long nothing at all may come. `None` waits as long as it takes.
    silence_limit: Option<Duration>,
    /// Why the stream ended, which every later call returns.
    ended: Option<E>,
}

impl<E: StreamEnd> Frames<E> {
    fn new(socket: WebSocketStream<UnixStream>, silence_limit: Option<Duration>) -> Self {
        Self {
            socket,
            silence_limit,
            ended: None,
        }
    }

    async fn next<State: DeserializeOwned, Change: DeserializeOwned>(
        &mut self,
    ) -> exn::Result<StreamMessage<State, Change>, E> {
        if let Some(error) = &self.ended {
            return Err(Exn::new(error.clone()));
        }
        let message = self.receive().await;
        if let Err(error) = &message {
            self.ended = Some((**error).clone());
        }
        message
    }

    async fn receive<State: DeserializeOwned, Change: DeserializeOwned>(
        &mut self,
    ) -> exn::Result<StreamMessage<State, Change>, E> {
        match next_frame(&mut self.socket, self.silence_limit).await? {
            Frame::Text(text) => read_message(&text),
            Frame::Bytes(_) => exn::bail!(E::unreadable()),
        }
    }

    async fn close(mut self) {
        if self.socket.send(Message::Close(None)).await.is_err() {
            return;
        }
        // The daemon answers, and then closes the connection. What it still sent before goes by.
        while let Some(Ok(_)) = self.socket.next().await {}
    }
}

/// One frame of a stream that carries something.
pub(crate) enum Frame {
    Text(String),
    Bytes(Vec<u8>),
}

/// The next frame that carries something, or why the stream ended.
/// It answers the pings that come before, and waits until nothing at all came for the `silence_limit`.
pub(crate) async fn next_frame<E: StreamEnd>(
    socket: &mut (impl Stream<Item = Result<Message, tungstenite::Error>> + Unpin),
    silence_limit: Option<Duration>,
) -> exn::Result<Frame, E> {
    loop {
        let frame = match silence_limit {
            Some(limit) => tokio::time::timeout(limit, socket.next())
                .await
                .or_raise(E::unanswered)?,
            None => socket.next().await,
        };
        let Some(frame) = frame else {
            exn::bail!(E::unanswered());
        };
        let frame = frame.map_err(|error| {
            let end = match &error {
                tungstenite::Error::Capacity(_) => E::too_large(),
                _ => E::unanswered(),
            };
            Exn::new(error).raise(end)
        });
        match frame? {
            Message::Text(text) => return Ok(Frame::Text(text.as_str().to_owned())),
            Message::Binary(bytes) => return Ok(Frame::Bytes(bytes.into())),
            Message::Close(frame) => {
                // Reading on sends the answer to the close frame, which the daemon may wait for. Nothing else comes.
                let _ = socket.next().now_or_never();
                let Some(frame) = frame else {
                    exn::bail!(E::unanswered());
                };
                exn::bail!(E::closed(frame.code.into(), frame.reason.as_str()))
            }
            // The WebSocket answers a ping itself.
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
}
