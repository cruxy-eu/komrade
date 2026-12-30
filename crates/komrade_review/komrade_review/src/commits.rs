//! What git holds of a change, in review's words: which head to fetch, its commits, and its diff.

use komrade_kernel::Repository;

use crate::pull_request::FetchSource;
use crate::vocabulary::{BranchName, CommitId, Timestamp};

/// One head that review wants in its own clone of a repository, with the branch it is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadToFetch {
    pub repository: Repository,
    /// Where git finds the head, as its forge lays it out.
    pub source: FetchSource,
    /// The commit that the forge named as the head.
    pub head: CommitId,
    /// The branch that the head merges into, which is fetched with it.
    pub base: BranchName,
}

/// The commits of a change at one head: everything from where its history left its base branch, up to the head.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitRange {
    /// The commit that the head is compared with: the merge base of the head and its base branch.
    /// It is no part of the change.
    pub base: CommitId,
    pub head: CommitId,
}

/// One commit of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    /// The first line of its message.
    pub title: String,
    /// The name of its author.
    pub author: String,
    pub authored_at: Timestamp,
}

/// What a change does between two commits, as far as it was to be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchUpTo {
    /// One patch in the unified format, as git writes it.
    Whole(String),
    /// It has more bytes than were asked for, and was not read to its end.
    TooLarge,
}

/// What a change holds between two commits, as git reads it in review's clone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeDiff {
    /// Each commit of the range, the oldest first.
    pub commits: Vec<Commit>,
    /// What the head changes against the base, as one patch in the unified format, as git writes it.
    pub patch: String,
}
