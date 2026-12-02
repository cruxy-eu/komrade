//! The sources of the inbox: where review learns what it shows, and how current each is.

use crate::contracts::FeedError;
use crate::vocabulary::{ForgeHost, Timestamp};

/// One source of the inbox, with how current what it said is.
///
/// The inbox lists its sources, so an empty inbox says why it is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub kind: SourceKind,
    pub status: SourceStatus,
}

/// Where review learns something from. The sessions come first, and then the forges by host.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceKind {
    /// The sessions and worktrees of this machine, which state my checkouts: they make the rows.
    Sessions,
    /// A forge, which delivers the pull requests that concern me: they are attached to the rows.
    Forge(ForgeHost),
}

/// How current what a source said is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStatus {
    /// The source has said nothing in this run.
    Waiting,
    /// What it said last is as of this moment.
    Current { at: Timestamp },
    /// The source cannot be asked, since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: FeedError },
}
