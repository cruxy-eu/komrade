//! The worktree that is made for a session, and goes with it.
//!
//! It leaves with the old factory, in step D6 of `docs/specs/plan.md`: a worktree is a workspace then, which has
//! operations of its own.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_control_api::Operation;
use komrade_kernel::{SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::Sessions;
use crate::list::Session;
use crate::operation::{Caller, EndSessionError, StartSessionError};

/// `start-session-in-worktree`: make a worktree in the repository around `directory`, next to the worktree there, and
/// start a session in it, which is named after it. Answered with the session.
///
/// `{ "operation": "start-session-in-worktree", "directory": "/git/komrade/main", "prompt": "fix the inbox" }`
///
/// It is no field of `start-session`, because a daemon that does not know a field starts the session without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSessionInWorktree {
    /// An absolute path on the machine of the daemon.
    pub directory: PathBuf,
    /// What it is started for, in my words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The branch it has checked out, which is made when it is not there. Named after the prompt when it is not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl Operation for StartSessionInWorktree {
    type Feature = Sessions;
    const NAME: &'static str = "start-session-in-worktree";
    type Answer = Session;
    type Error = StartSessionError;
}

/// `end-session-with-worktree`: remove the worktree that was made for the session `id`, and then end the session. A
/// directory that it was handed stays, and the worktree of a workspace is refused. Answered with the session as it was.
///
/// `{ "operation": "end-session-with-worktree", "id": "a1b2c3d4" }`
///
/// It is no field of `end-session`, because a daemon that does not know a field leaves the worktree and says nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndSessionWithWorktree {
    pub id: SessionId,
    /// As that of [`EndSession`](crate::EndSession).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<Caller>,
    /// What I agreed to lose, as it was [reported](EndSessionError::WorkWouldBeLost). Nothing else is lost: what came
    /// since is reported again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lose: Option<WorkToLose>,
}

impl Operation for EndSessionWithWorktree {
    type Feature = Sessions;
    const NAME: &'static str = "end-session-with-worktree";
    type Answer = Session;
    type Error = EndSessionError;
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
    /// It is no repository, and a folder of this workspace. Nobody knows what is in its files, and the counts say
    /// nothing then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_of: Option<WorkspaceAddress>,
}
