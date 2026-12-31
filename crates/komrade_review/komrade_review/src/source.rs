//! A source that review learns of changes from, as whoever shows it lists it, and how current it is.

use crate::checkout::Looked;
use crate::contracts::FeedError;
use crate::vocabulary::{SourceId, Timestamp};

/// One source, with how current what it said is: a forge, as review hands it out with a change.
///
/// Whoever shows changes lists its sources, so a list with nothing in it says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    /// What it is called, as `Sessions` or `GitHub`.
    pub title: String,
    pub kind: SourceKind,
    pub status: SourceStatus,
}

/// What a source knows of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// It states the branches that checkouts have. While it did not look everywhere, one that is missing may be there.
    Checkouts { looked: Looked },
    /// It delivers the pull requests of a host.
    Forge,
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
