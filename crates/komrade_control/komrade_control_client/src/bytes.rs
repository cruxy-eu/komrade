//! The bytes of one subject that one client follows, and the ones it sends back.

use std::marker::PhantomData;
use std::time::Duration;

use exn::{Exn, ResultExt};
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use komrade_control_api::{BYTES_PER_FRAME, ByteSubject};
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::exchange::{read_end, view_message};
use crate::stream::{Frame, next_frame};
use crate::{ControlClientConfiguration, SubjectStreamError, WriteError};

type Socket = WebSocketStream<UnixStream>;

/// What the bytes of a subject bring next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Received<E> {
    /// The next bytes. Where they begin and end means nothing.
    Bytes(Vec<u8>),
    /// The subject has no more bytes, and this is why.
    Ended(E),
}

/// The half of a followed [`ByteSubject`] that reads: every byte of the subject, in order, and then its end.
///
/// A client that reads slowly holds the subject back for itself alone, and loses nothing.
/// It answers the pings of the daemon while its caller waits for the [next bytes](Self::next), so one that stops reading
/// for longer than their interval is taken for gone, and its stream ends.
/// The stream does not reconnect: the client [follows](crate::ControlClient::follow_bytes) the subject again.
///
/// Letting go of this half alone leaves nobody to read: a client that is done lets go of both, which always ends the
/// stream, or [closes](ByteWriter::close) the other first to say so.
pub struct ByteReader<S: ByteSubject> {
    frames: SplitStream<Socket>,
    silence_limit: Option<Duration>,
    /// How the stream ended, which every later call returns.
    over: Option<Result<S::End, SubjectStreamError>>,
}

impl<S: ByteSubject> ByteReader<S> {
    /// The next bytes, or the end of the subject. Waits as long as it takes, or until the daemon was silent for the
    /// [silence limit](crate::ControlClientConfiguration::silence_limit).
    /// A caller that lets go of the future loses nothing.
    ///
    /// # Errors
    ///
    /// As [`SubjectStream::next`](crate::SubjectStream::next) says.
    /// After an error or the [end](Received::Ended), every later call returns the same.
    pub async fn next(&mut self) -> exn::Result<Received<S::End>, SubjectStreamError> {
        match &self.over {
            Some(Ok(end)) => return Ok(Received::Ended(end.clone())),
            Some(Err(error)) => return Err(Exn::new(error.clone())),
            None => {}
        }
        let received = self.receive().await;
        match &received {
            Ok(Received::Bytes(_)) => {}
            Ok(Received::Ended(end)) => self.over = Some(Ok(end.clone())),
            Err(error) => self.over = Some(Err((**error).clone())),
        }
        received
    }

    async fn receive(&mut self) -> exn::Result<Received<S::End>, SubjectStreamError> {
        match next_frame(&mut self.frames, self.silence_limit).await? {
            Frame::Bytes(bytes) => Ok(Received::Bytes(bytes)),
            Frame::Text(text) => read_end(&text).map(Received::Ended),
        }
    }
}

/// The half of a followed [`ByteSubject`] that writes: the bytes of the client, and how it looks at the subject.
///
/// It waits while the subject does not take what was sent before, and the other half reads on meanwhile.
pub struct ByteWriter<S: ByteSubject> {
    frames: SplitSink<Socket, Message>,
    /// How long the goodbye may take.
    close_timeout: Duration,
    subject: PhantomData<fn() -> S>,
}

impl<S: ByteSubject> ByteWriter<S> {
    /// Sends `bytes`, after everything that was sent before.
    /// A caller that lets go of the future does not know how many of them went.
    ///
    /// # Errors
    ///
    /// [`WriteError::Over`] when the stream is over. The [reader](ByteReader::next) says why.
    pub async fn write(&mut self, bytes: &[u8]) -> exn::Result<(), WriteError> {
        for frame in bytes.chunks(BYTES_PER_FRAME) {
            self.send(Message::Binary(Bytes::copy_from_slice(frame)))
                .await?;
        }
        Ok(())
    }

    /// Says how the client looks at the subject from now on: after the bytes that were sent before.
    ///
    /// # Errors
    ///
    /// [`WriteError::Over`] when the stream is over. The [reader](ByteReader::next) says why.
    pub async fn change_view(&mut self, view: &S::View) -> exn::Result<(), WriteError> {
        self.send(Message::Text(view_message(view).into())).await
    }

    /// Ends the stream after the bytes that were sent before, and tells the daemon so.
    ///
    /// A subject that takes nothing holds this back too, so it gives up after the
    /// [request timeout](crate::ControlClientConfiguration::request_timeout), and the daemon was then told nothing.
    /// What ends such a stream is letting go of both halves, which closes the connection:
    /// a caller that is done lets go of the reader too.
    pub async fn close(mut self) {
        // A stream that is over already needs no goodbye.
        let goodbye = self.frames.send(Message::Close(None));
        let _ = tokio::time::timeout(self.close_timeout, goodbye).await;
    }

    async fn send(&mut self, frame: Message) -> exn::Result<(), WriteError> {
        self.frames.send(frame).await.or_raise(|| WriteError::Over)
    }
}

/// The two halves of the stream over `socket`.
pub(crate) fn halves<S: ByteSubject>(
    socket: Socket,
    configuration: &ControlClientConfiguration,
) -> (ByteReader<S>, ByteWriter<S>) {
    let (sink, stream) = socket.split();
    let reader = ByteReader {
        frames: stream,
        silence_limit: configuration.silence_limit,
        over: None,
    };
    let writer = ByteWriter {
        frames: sink,
        close_timeout: configuration.request_timeout,
        subject: PhantomData,
    };
    (reader, writer)
}
