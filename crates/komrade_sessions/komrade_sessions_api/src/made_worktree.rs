//! The worktree that is made for a session, and goes with it.
//!
//! It leaves with the old factory, in step D6 of `docs/specs/plan.md`: a worktree is a workspace then, which has
//! operations of its own.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A worktree to make for a session, in the repository around its directory, next to the worktree there.
///
/// `{}`, or `{ "branch": "feature/login" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewWorktree {
    /// The branch it has checked out, which is made when it is not there. Named after the prompt when it is not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// That the worktree that was made for a session goes with it.
///
/// `{}`, or `{ "lose": { … } }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedWorktree {
    /// What I agreed to lose, as it was [reported](crate::EndSessionError::WorkWouldBeLost). Nothing else is lost: what
    /// came since is reported again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lose: Option<WorkToLose>,
}

/// What would be lost with a worktree.
///
/// `{ "uncommitted": 2, "unpushed": 1, "only_tagged": 0, "head": "1a2b3c" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkToLose {
    /// The files that are changed or new, and not committed.
    pub uncommitted: usize,
    /// The commits that are on no remote.
    pub unpushed: usize,
    /// The commits that only a tag holds.
    pub only_tagged: usize,
    /// The commit that is checked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The other git repositories and worktrees in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<NestedRepository>,
    /// The worktrees elsewhere that lose their clone.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub worktrees: BTreeSet<PathBuf>,
    /// Why what it holds is not known, when it could not be read whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
}

/// Another git repository or worktree in a worktree, with the work in it that is nowhere else.
///
/// `{ "path": "/git/komrade/fix-inbox/vendor", "uncommitted": 0, "unpushed": 3, "only_tagged": 0 }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NestedRepository {
    pub path: PathBuf,
    pub uncommitted: usize,
    pub unpushed: usize,
    pub only_tagged: usize,
    /// Why its work is not known, when it could not be read. The counts say nothing then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
}
