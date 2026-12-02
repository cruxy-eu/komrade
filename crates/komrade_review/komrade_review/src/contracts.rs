//! What review needs from outside, as contracts that the edge fills and runs.
//!
//! Review runs none of these methods: `komrade_review_server` awaits them,
//! and hands what they return to [`Review::handle`](crate::Review::handle) as an [`Input`](crate::Input).
//! A failure reaches review as the error on top, a value; the edge logs the tree below it.

use exn::Exn;

use crate::pull_request::Delivery;
use crate::row::RowsStated;
use crate::vocabulary::Timestamp;

/// A source of rows: something that has rows to show, as the sessions of a machine have.
///
/// It is a stream: review follows [`next`](Self::next), and never asks it for a value.
/// It hands over the whole of what it has each time, with the moment that is as of,
/// so what makes it say something, and how often, is its own matter.
pub trait RowSource: Send + Sync {
    /// The rows as they are now, the first time, and after that the next time the source has something to say.
    fn next(&self) -> impl Future<Output = RowsStated> + Send;
}

/// The feed of one forge: the open pull requests that concern me there, wherever on the forge they are.
///
/// It is a stream: review follows [`next`](Self::next), and never asks it for a value.
/// A feed rests until it is told to work.
/// How it knows, by asking its forge or by being told, is its own matter: it hands over its whole forge either way.
pub trait PullRequestFeed: Send + Sync {
    /// Someone follows the inbox: bring the forge up to date at once, and keep it as current as the forge allows.
    fn work(&self) -> impl Future<Output = ()> + Send;

    /// Nobody follows the inbox: do nothing until told to work.
    fn rest(&self) -> impl Future<Output = ()> + Send;

    /// Bring the forge up to date at once: I asked for a refresh, or came back to the window.
    fn ask_now(&self) -> impl Future<Output = ()> + Send;

    /// The next delivery, or why the forge could not be asked.
    fn next(&self) -> impl Future<Output = Result<Delivery, Exn<FeedError>>> + Send;
}

/// Why a feed could not bring its forge. Each leaves what was known in place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    #[error("not signed in to the forge")]
    NotSignedIn,
    #[error("the forge asks to wait until {until}")]
    AskedToWait { until: Timestamp },
    #[error("the forge cannot be reached: {reason}")]
    Unreachable { reason: String },
}
