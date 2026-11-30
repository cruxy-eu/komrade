//! The live stream of one feature, as one client follows it.

use std::marker::PhantomData;

use exn::{Exn, ResultExt};
use futures::{SinkExt, StreamExt};
use komrade_control_api::{Feature, StreamMessage};
use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use crate::StreamError;
use crate::exchange::{closed, read_message};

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
    socket: WebSocketStream<UnixStream>,
    /// Why the stream ended, which every later call returns.
    ended: Option<StreamError>,
    feature: PhantomData<fn() -> F>,
}

impl<F: Feature> LiveStream<F> {
    pub(crate) fn new(socket: WebSocketStream<UnixStream>) -> Self {
        Self {
            socket,
            ended: None,
            feature: PhantomData,
        }
    }

    /// The next message. Waits as long as it takes.
    ///
    /// # Errors
    ///
    /// [`StreamError::Unreachable`] when the stream broke, [`StreamError::Stopped`] when the daemon stops,
    /// [`StreamError::Closed`] when the daemon closed it for another reason,
    /// and [`StreamError::Unreadable`] when a message is none that the client knows: the daemon is newer.
    /// The stream then ends, and every later call returns the same error.
    pub async fn next(&mut self) -> exn::Result<StreamMessage<F::State, F::Change>, StreamError> {
        if let Some(error) = &self.ended {
            return Err(Exn::new(error.clone()));
        }
        let message = self.receive().await;
        if let Err(error) = &message {
            self.ended = Some((**error).clone());
        }
        message
    }

    async fn receive(&mut self) -> exn::Result<StreamMessage<F::State, F::Change>, StreamError> {
        loop {
            let Some(frame) = self.socket.next().await else {
                exn::bail!(StreamError::Unreachable);
            };
            match frame.or_raise(|| StreamError::Unreachable)? {
                Message::Text(text) => return read_message::<F>(text.as_str()),
                Message::Binary(_) => exn::bail!(StreamError::Unreadable),
                Message::Close(Some(frame)) => {
                    exn::bail!(closed(frame.code.into(), frame.reason.as_str()))
                }
                Message::Close(None) => exn::bail!(StreamError::Unreachable),
                // The WebSocket answers a ping itself.
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            }
        }
    }

    /// Ends the stream, and tells the daemon so. Letting go of the stream ends it too, without a word.
    pub async fn close(mut self) {
        if self.socket.send(Message::Close(None)).await.is_err() {
            return;
        }
        // The daemon answers, and then closes the connection. What it still sent before goes by.
        while let Some(Ok(_)) = self.socket.next().await {}
    }
}
