//! The build directories of the worktrees in a factory, or in none, as a subject: how much disk they take, measured only while
//! somebody follows it, because that walks each of them.

use std::path::PathBuf;

use komrade_control_api::Subject;
use komrade_kernel::FactoryName;
use serde::{Deserialize, Serialize};

use crate::Workspaces;

/// The build directories of one factory, or of the worktrees in none, as a subject of the control plane:
/// `/api/workspaces/subjects/build-directories/stream?factory=kp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildDirectories;

impl Subject for BuildDirectories {
    type Feature = Workspaces;
    const KIND: &'static str = "build-directories";
    type Name = BuildDirectoriesIn;
    type State = BuildSizes;
    type Change = BuildSizeChange;
}

/// What names the build directories: the factory that their worktrees are in, by its own name. As a query:
/// `?factory=kp`, and an empty one for the worktrees in no factory.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BuildDirectoriesIn {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory: Option<FactoryName>,
}

/// What the build directories of each worktree take, by the path of the worktree. One that was not
/// measured yet, or could not be, is missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSizes {
    pub worktrees: Vec<BuildSize>,
}

/// What the build directories of one worktree take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSize {
    /// The worktree.
    pub path: PathBuf,
    /// All of its `target` and `node_modules` that git ignores, together. 0 when it has none.
    pub bytes: u64,
    /// Each of them, by path.
    pub directories: Vec<BuildDirectory>,
}

/// One build directory of a worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildDirectory {
    /// Below the worktree: `api/target`.
    pub path: PathBuf,
    pub bytes: u64,
}

/// What became of the build directories of one worktree.
///
/// `{ "change": "measured", "path": "/git/kp/main", "bytes": 4096, "directories": [{ "path": "target", "bytes": 4096 }] }`
/// or
/// `{ "change": "gone", "path": "/git/kp/main" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum BuildSizeChange {
    /// They take this now.
    Measured(BuildSize),
    /// The worktree is not there any more, or cannot be measured any more.
    Gone { path: PathBuf },
}

impl BuildSizes {
    /// The sizes with `change` applied, kept by path.
    pub fn apply(&mut self, change: BuildSizeChange) {
        let path = match &change {
            BuildSizeChange::Measured(size) => &size.path,
            BuildSizeChange::Gone { path } => path,
        };
        let at = self.worktrees.binary_search_by(|held| held.path.cmp(path));
        match (change, at) {
            (BuildSizeChange::Measured(size), Ok(at)) => self.worktrees[at] = size,
            (BuildSizeChange::Measured(size), Err(at)) => self.worktrees.insert(at, size),
            (BuildSizeChange::Gone { .. }, Ok(at)) => {
                self.worktrees.remove(at);
            }
            (BuildSizeChange::Gone { .. }, Err(_)) => {}
        }
    }
}
