//! A typed client of review on the control plane: one method for each operation, and the live stream of the inbox.
//!
//! It re-exports the types of `komrade_review_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_review_client::{Refresh, ReviewClient};
//!
//! # async fn refresh() -> Result<(), Box<dyn std::error::Error>> {
//! let control = ControlClient::new(ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock"))?;
//! let review = ReviewClient::new(control);
//! review.refresh(Refresh::default()).await??;
//! # Ok(())
//! # }
//! ```
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_review_api::{
    Checkout, Checks, Entry, ForgeError, ForgeStatus, Inbox, InboxChange, LocalState, PullRequest,
    Reason, Refresh, RefreshError, RepositoryInbox, Review, Timestamp,
};

/// The live stream of review: a snapshot of the inbox, then what each repository's part is now.
pub type InboxStream = LiveStream<Review>;

/// A message of the live stream of review.
pub type InboxMessage = komrade_control_api::StreamMessage<Inbox, InboxChange>;

/// A client of review, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct ReviewClient {
    control: ControlClient,
}

impl ReviewClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Asks review to look at the checkouts again, and to ask the forge of one repository, or of all, now.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn refresh(
        &self,
        refresh: Refresh,
    ) -> exn::Result<Result<(), RefreshError>, SendError> {
        self.control.send(refresh).await
    }

    /// Opens the live stream of the inbox, which starts with a snapshot.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says: `StreamError::NotServed` when the daemon does not mount review.
    pub async fn follow(&self) -> exn::Result<InboxStream, StreamError> {
        self.control.follow::<Review>().await
    }
}
