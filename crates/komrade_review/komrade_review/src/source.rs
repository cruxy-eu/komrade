//! The sources of the inbox: where review learns what it shows, and how current each is.

use crate::contracts::FeedError;
use crate::vocabulary::{SourceId, Timestamp};

/// One source of the inbox, with how current what it said is.
///
/// The inbox lists its sources, so an empty inbox says why it is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    /// What it is called, as `Sessions` or `GitHub`.
    pub title: String,
    pub status: SourceStatus,
}

/// How current what a source said is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// The source has said nothing: not in this run, and nothing of it was kept from a run before.
    Waiting,
    /// What it said last is as of this moment.
    Current { at: Timestamp },
    /// The source cannot be asked, since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: FeedError },
}
