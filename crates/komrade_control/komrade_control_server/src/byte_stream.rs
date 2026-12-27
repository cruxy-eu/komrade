//! The stream of the bytes of one subject to one follower, and of what the follower sends back.
//!
//! The two directions are served at once and apart, so a side that does not read holds back only what is meant for it.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::{Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use futures::StreamExt;
use futures::stream::SplitStream;
use komrade_control_api::{AttachMessage, BYTES_PER_FRAME, ByteSubject, Feature, FollowerMessage};
use serde::de::DeserializeOwned;
use tokio::time::Instant;

use crate::liveness::{Liveness, PingDue};
use crate::server::stopped;
use crate::stream::{End, Open, Sender, StreamContext, close, deliver};
use crate::{AttachError, Attached, ByteInput, ByteOutput, ByteSubjectServer, Output};

type Receiver = SplitStream<WebSocket>;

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
    let end = tokio::select! {
        biased;
        () = stopped(&mut stopping) => End::Stopping,
        Err(end) = following.run(&mut sender, &mut receiver) => end,
    };
    let told_why = matches!(end, End::Ended);
    let within = context.ping_interval.span();
    // A follower that takes no close frame holds up nothing.
    let _ = tokio::time::timeout(within, close(sender, end)).await;
    if told_why {
        // A connection that closes while the follower still sends can break before the follower read the end.
        let gone = async { while let Some(Ok(_)) = receiver.next().await {} };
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
        let within = self.context.ping_interval.span();
        let view = tokio::time::timeout(within, first_view(receiver))
            .await
            .map_err(|_| End::Silent)??;
        let Attached { output, input } = match self.server.attach(self.subject, view).await {
            Ok(attached) => attached,
            Err(AttachError::NotKnown) => return Err(End::NotKnown),
            Err(AttachError::Ended { end }) => return Err(self.tell_end(sender, end).await),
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
                                    deliver(sender, Message::Ping(Bytes::new()), within).await?;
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
                        deliver(sender, Message::Binary(frame), within).await?;
                    }
                }
                Output::Ended(end) => return Err(self.tell_end(sender, end).await),
            }
        }
    }

    /// Tells the follower why there are no more bytes, and returns how the stream ends after that.
    async fn tell_end(&self, sender: &mut Sender, end: <S::Subject as ByteSubject>::End) -> End {
        let text = match serde_json::to_string(&AttachMessage::Ended { end }) {
            Ok(text) => text,
            Err(error) => {
                tracing::error!(feature = Self::FEATURE, subject = Self::KIND, %error, "the end of a stream has no JSON form");
                return End::Unwritable;
            }
        };
        let within = self.context.ping_interval.span();
        match deliver(sender, Message::Text(text.into()), within).await {
            Ok(()) => End::Ended,
            Err(end) => end,
        }
    }
}

/// How the follower looks at the subject: what its first message says.
async fn first_view<V: DeserializeOwned>(receiver: &mut Receiver) -> Result<V, End> {
    loop {
        match receiver.next().await {
            None | Some(Err(_) | Ok(Message::Close(_))) => return Err(End::Client),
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
            None | Some(Err(_) | Ok(Message::Close(_))) => return Err(End::Client),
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

    fn hold_back(&self) {
        self.liveness().hold_back();
    }
}
