//! A typed client of review on the control plane: one method for each operation, the live stream of the inbox,
//! and the stream of one change.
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

use komrade_control_client::{
    ControlClient, LiveStream, SendError, StreamError, SubjectStream, SubjectStreamError,
};

pub use komrade_review_api::{
    Attachment, Change, ChangeContent, ChangeFiles, ChangeName, ChangeSummary, ChangedFile, Checks,
    Commit, Concern, ContentChange, FetchFailure, FileStatus, FilesAtHead, ForgeError, Group,
    Inbox, InboxChange, PullRequest, Refresh, RefreshError, Review, Row, Source, SourceStatus,
    StackPlace, Timestamp,
};

/// The live stream of review: a snapshot of the inbox, then what its sources and each of its groups are now.
pub type InboxStream = LiveStream<Review>;

/// A message of the live stream of review.
pub type InboxMessage = komrade_control_api::StreamMessage<Inbox, InboxChange>;

/// The stream of one change: a snapshot of what it is, then each part of it that changed.
pub type ChangeStream = SubjectStream<Change>;

/// A message of the stream of a change.
pub type ChangeMessage = komrade_control_api::StreamMessage<ChangeContent, ContentChange>;

/// A client of review, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct ReviewClient {
    control: ControlClient,
}

impl ReviewClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Asks review to ask the forge of one repository, or every forge, now.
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

    /// Opens the stream of `change`, which starts with a snapshot of what the change is.
    ///
    /// Following is how review learns that someone looks at the change: it works on it for as long as the stream is
    /// open, and no operation says so.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says: `SubjectStreamError::NotServed` when the daemon serves no stream
    /// of a change. A change that review does not know opens, and ends with `SubjectStreamError::NotKnown`.
    pub async fn follow_change(
        &self,
        change: &ChangeName,
    ) -> exn::Result<ChangeStream, SubjectStreamError> {
        self.control.follow_subject::<Change>(change).await
    }
}
