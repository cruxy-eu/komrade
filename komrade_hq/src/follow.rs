//! The tasks that do what the state asks of review: they follow its live stream and the stream of the change that
//! the window looks at, and send its operations.
//!
//! They run on a Tokio runtime of their own thread, because the control plane's client speaks on Tokio and the
//! window runs on gpui. Two channels join the two: effects go in, and inputs come out, each with its moment.

use std::path::PathBuf;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use exn::{Exn, ResultExt};
use futures::channel::mpsc as to_the_window;
use komrade_control_client::{
    ControlClient, ControlClientConfiguration, ControlClientError, StreamError, SubjectStreamError,
};
use komrade_hq_change::ChangeMessage;
use komrade_hq_inbox::InboxMessage;
use komrade_hq_shell::{ChangeRef, Refusal};
use komrade_review_client::{
    ChangeName, ChangeStream, InboxStream, Refresh, ReviewClient, Timestamp, Unread,
};
use tokio::sync::mpsc as from_the_window;
use tokio::task::JoinHandle;

use crate::hq::{Effect, Input};

/// How the app reaches review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowConfiguration {
    /// Required.
    ///
    /// The Unix socket of the daemon whose review the app follows.
    pub socket: PathBuf,
    /// Default: 500 milliseconds.
    ///
    /// How long the app waits before it tries a second time to open the stream. Each later wait is twice as long.
    pub first_wait: Duration,
    /// Default: 5 seconds.
    ///
    /// The longest the app waits between two tries.
    pub longest_wait: Duration,
}

impl FollowConfiguration {
    /// The defaults, for the daemon that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            first_wait: Duration::from_millis(500),
            longest_wait: Duration::from_secs(5),
        }
    }
}

/// Why the tasks did not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FollowError {
    /// The system gave no thread, no runtime or no client to run them with.
    #[error("the app cannot reach out to a daemon on this system")]
    Unavailable,
}

/// An input for the state, with the moment it arrived.
pub type Arrived = (Input, Timestamp);

/// The window's end of the tasks: effects go in. They end when it is let go.
#[derive(Debug, Clone)]
pub struct Effects {
    sender: from_the_window::UnboundedSender<Effect>,
}

impl Effects {
    /// Hands one effect to the tasks. It never waits.
    pub fn run(&self, effect: Effect) {
        if self.sender.send(effect).is_err() {
            tracing::error!("the tasks that reach review are gone");
        }
    }
}

/// Starts the tasks on a thread of their own, and returns where effects go in and where inputs come out.
///
/// # Errors
///
/// [`FollowError::Unavailable`] when the system gives no thread, no runtime or no client.
pub fn start(
    configuration: FollowConfiguration,
) -> exn::Result<(Effects, to_the_window::UnboundedReceiver<Arrived>), FollowError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .or_raise(|| FollowError::Unavailable)?;
    let (effects, asked) = from_the_window::unbounded_channel();
    let (arrived, inputs) = to_the_window::unbounded();
    let review = client(&configuration).or_raise(|| FollowError::Unavailable)?;
    std::thread::Builder::new()
        .name("review".to_owned())
        .spawn(move || runtime.block_on(serve(review, configuration, asked, arrived)))
        .or_raise(|| FollowError::Unavailable)?;
    Ok((Effects { sender: effects }, inputs))
}

fn client(configuration: &FollowConfiguration) -> exn::Result<ReviewClient, ControlClientError> {
    let control = ControlClient::new(ControlClientConfiguration::new(&configuration.socket))?;
    Ok(ReviewClient::new(control))
}

/// Does every effect that comes in, until the window lets go of its end.
/// The inbox is followed by one stream at a time, and so is the change that the window looks at.
async fn serve(
    review: ReviewClient,
    configuration: FollowConfiguration,
    mut asked: from_the_window::UnboundedReceiver<Effect>,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let mut following: Option<JoinHandle<()>> = None;
    let mut looking: Option<JoinHandle<()>> = None;
    while let Some(effect) = asked.recv().await {
        match effect {
            Effect::LookAt(change) => {
                // Letting go of the stream ends it: that is how review learns that the window looks elsewhere.
                if let Some(stream) = looking.take() {
                    stream.abort();
                }
                looking = change.map(|change| {
                    tokio::spawn(follow_change(
                        review.clone(),
                        configuration.clone(),
                        change,
                        arrived.clone(),
                    ))
                });
            }
            Effect::Follow => {
                if let Some(stream) = following.take() {
                    stream.abort();
                }
                following = Some(tokio::spawn(follow(
                    review.clone(),
                    configuration.clone(),
                    arrived.clone(),
                )));
            }
            Effect::Refresh => {
                let review = review.clone();
                tokio::spawn(async move {
                    match review.refresh(Refresh::default()).await {
                        Ok(Ok(())) => {}
                        Ok(Err(refused)) => tracing::warn!("review did not refresh: {refused}"),
                        Err(error) => tracing::warn!("review was not asked to refresh: {error:?}"),
                    }
                });
            }
        }
    }
    for stream in following.into_iter().chain(looking) {
        stream.abort();
    }
}

/// Opens the stream of `change`, trying until it brings its first message, and hands on every message until it
/// ends. A daemon that does not know the change, or serves no stream of one, is not asked again: the window says
/// so, and asks again when it looks at a change anew.
async fn follow_change(
    review: ReviewClient,
    configuration: FollowConfiguration,
    change: ChangeRef,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send((input, chrono::Utc::now()));
    };
    let refused = |error: &SubjectStreamError| Input::ChangeRefused {
        change: change.clone(),
        refusal: change_refusal(error),
    };
    let name = ChangeName {
        repository: change.repository.clone(),
        branch: change.branch.clone(),
        // What is pushed counts, until the app lets me choose.
        unread: Unread::Pushed,
    };
    let waits = ExponentialBuilder::default()
        .with_min_delay(configuration.first_wait)
        .with_max_delay(configuration.longest_wait)
        .without_max_times();
    let opened = (|| open_change(&review, &name))
        .retry(waits)
        .when(|error: &Exn<SubjectStreamError>| change_refusal(error) == Refusal::Unreachable)
        .notify(|error: &Exn<SubjectStreamError>, _| {
            tracing::debug!(%change, "the stream of a change did not open: {error:?}");
            say(refused(error));
        })
        .await;
    let (mut stream, first) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::info!(%change, "the stream of a change is not followed: {error:?}");
            say(refused(&error));
            return;
        }
    };
    let said = |message: ChangeMessage| Input::Change {
        change: change.clone(),
        message: Box::new(message),
    };
    say(said(first));
    loop {
        match stream.next().await {
            Ok(message) => say(said(message)),
            Err(error) => {
                tracing::info!(%change, "the stream of a change ended: {error:?}");
                // A change that left and is asked for its whole state again is no longer known:
                // opening its stream again would end the same way.
                say(match &*error {
                    SubjectStreamError::NotKnown | SubjectStreamError::NotServed { .. } => {
                        refused(&error)
                    }
                    _ => Input::ChangeEnded {
                        change: change.clone(),
                    },
                });
                return;
            }
        }
    }
}

/// The stream of a change that is open, with its first message: a change that review does not know opens, and
/// ends before it says anything.
async fn open_change(
    review: &ReviewClient,
    change: &ChangeName,
) -> exn::Result<(ChangeStream, ChangeMessage), SubjectStreamError> {
    let mut stream = review.follow_change(change).await?;
    let first = stream.next().await?;
    Ok((stream, first))
}

/// Why the stream of a change did not open, as the state reads it.
fn change_refusal(error: &SubjectStreamError) -> Refusal {
    match error {
        SubjectStreamError::Unreachable | SubjectStreamError::Stopped => Refusal::Unreachable,
        SubjectStreamError::NotKnown => Refusal::NotKnown,
        SubjectStreamError::NotServed { .. }
        | SubjectStreamError::Closed { .. }
        | SubjectStreamError::Unreadable => Refusal::NotServed,
    }
}

/// Opens the stream of review, trying until it brings its first message, and hands on every message until it ends.
async fn follow(
    review: ReviewClient,
    configuration: FollowConfiguration,
    arrived: to_the_window::UnboundedSender<Arrived>,
) {
    let say = |input: Input| {
        // A window that is gone needs no input.
        let _ = arrived.unbounded_send((input, chrono::Utc::now()));
    };
    let waits = ExponentialBuilder::default()
        .with_min_delay(configuration.first_wait)
        .with_max_delay(configuration.longest_wait)
        .without_max_times();
    let opened = (|| open(&review))
        .retry(waits)
        .notify(|error: &Exn<StreamError>, _| {
            tracing::debug!("the stream of review did not open: {error:?}");
            say(Input::StreamRefused(refusal(error)));
        })
        .await;
    let Ok((mut stream, first)) = opened else {
        return;
    };
    say(Input::Review(first));
    loop {
        match stream.next().await {
            Ok(message) => say(Input::Review(message)),
            Err(error) => {
                tracing::info!("the stream of review ended: {error:?}");
                say(Input::StreamEnded);
                return;
            }
        }
    }
}

/// A stream that is open, with its first message: a daemon that takes the stream and says nothing has not opened it.
async fn open(review: &ReviewClient) -> exn::Result<(InboxStream, InboxMessage), StreamError> {
    let mut stream = review.follow().await?;
    let first = stream.next().await?;
    Ok((stream, first))
}

/// Why the stream did not open, as the state reads it.
fn refusal(error: &StreamError) -> Refusal {
    match error {
        StreamError::Unreachable | StreamError::Stopped => Refusal::Unreachable,
        StreamError::NotServed { .. } | StreamError::Closed { .. } | StreamError::Unreadable => {
            Refusal::NotServed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_is_not_there_is_unreachable_and_one_of_another_version_does_not_serve() {
        assert_eq!(refusal(&StreamError::Unreachable), Refusal::Unreachable);
        assert_eq!(refusal(&StreamError::Stopped), Refusal::Unreachable);
        assert_eq!(
            refusal(&StreamError::NotServed { feature: "review" }),
            Refusal::NotServed
        );
        assert_eq!(refusal(&StreamError::Unreadable), Refusal::NotServed);
        assert_eq!(
            refusal(&StreamError::Closed {
                reason: "no snapshot".to_owned(),
            }),
            Refusal::NotServed
        );
    }

    #[test]
    fn a_change_that_review_does_not_know_is_not_known_and_its_stream_is_refused_as_the_inbox_s_is()
    {
        assert_eq!(
            change_refusal(&SubjectStreamError::NotKnown),
            Refusal::NotKnown
        );
        assert_eq!(
            change_refusal(&SubjectStreamError::Unreachable),
            Refusal::Unreachable
        );
        assert_eq!(
            change_refusal(&SubjectStreamError::Stopped),
            Refusal::Unreachable
        );
        let not_served = SubjectStreamError::NotServed {
            feature: "review",
            kind: "change",
        };
        assert_eq!(change_refusal(&not_served), Refusal::NotServed);
        assert_eq!(
            change_refusal(&SubjectStreamError::Unreadable),
            Refusal::NotServed
        );
    }
}
