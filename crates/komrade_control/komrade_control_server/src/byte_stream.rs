//! The stream of the bytes of one subject to one follower, and of what the follower sends back.
//!
//! The two directions are served at once and apart, so a side that does not read holds back only what is meant for it.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use futures::StreamExt;
use futures::stream::SplitStream;
use komrade_control_api::{AttachMessage, BYTES_PER_FRAME, ByteSubject, Feature, FollowerMessage};
use serde::de::DeserializeOwned;
use tokio::time::Instant;

use crate::liveness::{Liveness, PingDue};
use crate::server::stopped;
use crate::stream::{End, Open, Sender, StreamContext, Taken, close, deliver};
use crate::{AttachError, Attached, ByteInput, ByteOutput, ByteSubjectServer, Output};

type Receiver = SplitStream<WebSocket>;

/// How long a server that stops waits for a follower to read that it does.
const FAREWELL: Duration = Duration::from_secs(1);

/// Serves the bytes of `subject` to one follower over `socket`, until one side ends it.
pub(crate) async fn serve<S: ByteSubjectServer>(
    server: &S,
    subject: &<S::Subject as ByteSubject>::Name,
    socket: WebSocket,
    context: StreamContext,
) {
    let _open = Open::new(&context.open);
    let (mut sender, mut receiver) = socket.split();
    let mut stopping = context.stopping.clone();
    let following = Following {
        server,
        subject,
        context: &context,
    };
    // Whatever was attached is let go of here, before the follower is told anything.
    let mut end = tokio::select! {
        biased;
        () = stopped(&mut stopping) => End::Stopping,
        Err(end) = following.run(&mut sender, &mut receiver) => end,
    };
    let within = context.ping_interval.span();
    if let End::Ended(message) = &end {
        let message = Message::Text(message.clone().into());
        let failed = tokio::select! {
            biased;
            () = stopped(&mut stopping) => Some(End::Stopping),
            told = deliver(&mut sender, message, within) => told.err(),
        };
        end = failed.unwrap_or(end);
    }
    let stops = matches!(end, End::Stopping);
    let hears_why = !matches!(end, End::Client | End::Silent);
    // A follower that takes no close frame holds up nothing.
    let _ = tokio::time::timeout(within, close(sender, end)).await;
    if !hears_why {
        return;
    }
    // A connection that closes while the follower still sends, or still has a ping to answer, can break before the
    // follower read why. So the follower closes it, within an interval of the pings, and what it still sends goes by.
    let gone = async { while let Some(Ok(_)) = receiver.next().await {} };
    if stops {
        let _ = tokio::time::timeout(FAREWELL, gone).await;
    } else {
        tokio::select! {
            () = stopped(&mut stopping) => {}
            _ = tokio::time::timeout(within, gone) => {}
        }
    }
}

/// One follower of the bytes of one subject.
struct Following<'a, S: ByteSubjectServer> {
    server: &'a S,
    subject: &'a <S::Subject as ByteSubject>::Name,
    context: &'a StreamContext,
}

impl<S: ByteSubjectServer> Following<'_, S> {
    const FEATURE: &'static str = <<S::Subject as ByteSubject>::Feature as Feature>::NAME;
    const KIND: &'static str = <S::Subject as ByteSubject>::KIND;

    async fn run(&self, sender: &mut Sender, receiver: &mut Receiver) -> Result<Infallible, End> {
        let within = self.context.attach_timeout;
        let view = tokio::time::timeout(within, first_view(receiver))
            .await
            .map_err(|_| End::Silent)??;
        // Nobody watches the follower meanwhile: an attach that takes this long is of no use to one that is there
        // either, and it goes with its future.
        let attaching = self.server.attach(self.subject, view);
        let attached = tokio::time::timeout(within, attaching)
            .await
            .unwrap_or_else(|_| {
                Err(AttachError::Unavailable {
                    reason: format!("it took longer than {within:?}"),
                })
            });
        let Attached { output, input } = match attached {
            Ok(attached) => attached,
            Err(AttachError::UnknownSubject) => return Err(End::NotKnown),
            Err(AttachError::Ended { end }) => return Err(Self::ended(end)),
            Err(AttachError::Unavailable { reason }) => {
                tracing::error!(
                    feature = Self::FEATURE,
                    subject = Self::KIND,
                    name = ?self.subject,
                    reason,
                    "nothing attached for a follower"
                );
                return Err(End::NotAttached);
            }
        };
        let answers = Answers {
            opened: Instant::now(),
            liveness: Mutex::new(Liveness::new(self.context.ping_interval)),
        };
        tokio::select! {
            biased;
            end = take(receiver, input, &answers) => end,
            end = self.give(sender, output, &answers) => end,
        }
    }

    /// Sends the follower every byte of `output`, and its pings, until the output ends.
    async fn give(
        &self,
        sender: &mut Sender,
        mut output: S::Output,
        answers: &Answers,
    ) -> Result<Infallible, End> {
        let within = self.context.ping_interval.span();
        let mut ping_due = pin!(tokio::time::sleep_until(answers.next_ping()));
        loop {
            let next = {
                // A ping does not cut the wait for the next bytes short, so an output loses nothing to one.
                let mut next = pin!(output.next());
                loop {
                    tokio::select! {
                        biased;
                        () = &mut ping_due => {
                            match answers.due() {
                                PingDue::Ping => {
                                    answers.took(deliver(sender, Message::Ping(Bytes::new()), within).await?);
                                }
                                PingDue::Silent => return Err(End::Silent),
                            }
                            ping_due.set(tokio::time::sleep_until(answers.next_ping()));
                        },
                        next = &mut next => break next,
                    }
                }
            };
            match next {
                Output::Bytes(bytes) => {
                    let mut bytes = Bytes::from(bytes);
                    while !bytes.is_empty() {
                        let frame = bytes.split_to(bytes.len().min(BYTES_PER_FRAME));
                        answers.took(deliver(sender, Message::Binary(frame), within).await?);
                    }
                }
                Output::Ended(end) => return Err(Self::ended(end)),
            }
        }
    }

    /// How the stream ends when the subject has no more bytes, which `end` says why.
    fn ended(end: <S::Subject as ByteSubject>::End) -> End {
        match serde_json::to_string(&AttachMessage::Ended { end }) {
            Ok(message) => End::Ended(message),
            Err(error) => {
                tracing::error!(feature = Self::FEATURE, subject = Self::KIND, %error, "the end of a stream has no JSON form");
                End::Unwritable
            }
        }
    }
}

/// How the follower looks at the subject: what its first message says.
///
/// An error of the socket is a frame that is too large or none at all, or a connection that broke. The two are not told
/// apart: the close frame that says so goes nowhere on a broken one.
async fn first_view<V: DeserializeOwned>(receiver: &mut Receiver) -> Result<V, End> {
    loop {
        match receiver.next().await {
            None | Some(Ok(Message::Close(_))) => return Err(End::Client),
            Some(Err(_)) => return Err(End::Unreadable),
            Some(Ok(Message::Text(text))) => return read_view(text.as_str()),
            Some(Ok(Message::Binary(_))) => return Err(End::Unreadable),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
        }
    }
}

fn read_view<V: DeserializeOwned>(text: &str) -> Result<V, End> {
    let FollowerMessage::View { view } = serde_json::from_str(text).map_err(|_| End::Unreadable)?;
    Ok(view)
}

/// Hands `input` everything that the follower sends, in its order, until the follower is gone.
async fn take<I: ByteInput<View: DeserializeOwned>>(
    receiver: &mut Receiver,
    mut input: I,
    answers: &Answers,
) -> Result<Infallible, End> {
    loop {
        let frame = match receiver.next().await {
            None | Some(Ok(Message::Close(_))) => return Err(End::Client),
            Some(Err(_)) => return Err(End::Unreadable),
            Some(Ok(frame)) => frame,
        };
        match frame {
            Message::Binary(bytes) => {
                answers.hold_back();
                input.write(&bytes).await;
            }
            Message::Text(text) => {
                let view = read_view(text.as_str())?;
                answers.hold_back();
                input.change_view(view).await;
            }
            Message::Ping(_) | Message::Pong(_) | Message::Close(_) => {}
        }
        answers.heard();
    }
}

/// Whether the follower still answers, which one direction of its stream hears and the other one asks.
struct Answers {
    opened: Instant,
    liveness: Mutex<Liveness>,
}

impl Answers {
    fn liveness(&self) -> MutexGuard<'_, Liveness> {
        self.liveness.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next_ping(&self) -> Instant {
        self.opened + self.liveness().next_ping()
    }

    fn due(&self) -> PingDue {
        self.liveness().due(self.opened.elapsed())
    }

    fn heard(&self) {
        self.liveness().heard(self.opened.elapsed());
    }

    /// The follower took a frame.
    fn took(&self, taken: Taken) {
        if taken == Taken::AfterWaiting {
            self.liveness().read(self.opened.elapsed());
        }
    }

    fn hold_back(&self) {
        self.liveness().hold_back();
    }
}
