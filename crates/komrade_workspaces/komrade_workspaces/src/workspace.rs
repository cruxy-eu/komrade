//! What the hub of a factory keeps of a workspace.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use kibernetika_apimachinery::{Finalizer, ObjectMeta, Resource};
use komrade_kernel::{BranchName, MachineName, Repository, WorkspaceAddress};

/// One directory on one machine for one piece of work.
///
/// Which branch is checked out in it is found, and never kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// When its removal was asked for, and what is to be cleaned up before it is gone.
    pub metadata: ObjectMeta,
    /// Its identity: its factory, its folders and its name. It never changes, and is never used again.
    pub address: WorkspaceAddress,
    /// The machine it is bound to, for good.
    pub machine: MachineName,
    /// Where it is on that machine, below the directory of its factory there.
    pub directory: WorkspaceDir,
    /// The repositories it touches, none of them twice. None when its clone names no repository.
    pub repositories: Vec<WorkspaceRepository>,
    /// When it was archived: its worktrees go, and its branches and this record stay.
    pub archived_at: Option<DateTime<Utc>>,
}

/// What holds a workspace back from being gone: its worktrees, which its machine removes.
pub const WORKTREES: &str = "komrade.io/worktrees";

impl Workspace {
    /// The metadata of a workspace that has worktrees.
    pub fn with_worktrees() -> ObjectMeta {
        let mut metadata = ObjectMeta::default();
        metadata.add_finalizer(Finalizer::new(WORKTREES));
        metadata
    }

    /// Where its worktrees are on a machine on which its factory is at `factory`: its directory itself, and one in
    /// it for each repository when it has several.
    pub fn worktrees(&self, factory: &Path) -> Vec<PathBuf> {
        let directory = self.directory.below(factory);
        if self.repositories.len() < 2 {
            return vec![directory];
        }
        self.repositories
            .iter()
            .map(|touched| directory.join(touched.repository.name()))
            .collect()
    }
}

impl Resource for Workspace {
    fn metadata(&self) -> &ObjectMeta {
        &self.metadata
    }

    fn metadata_mut(&mut self) -> &mut ObjectMeta {
        &mut self.metadata
    }
}

/// A repository that a workspace touches, with the stack of branches that its worktree carries, the lowest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRepository {
    pub repository: Repository,
    pub branches: Vec<BranchName>,
}

/// The directory of a workspace, from the directory of its factory: `0.19/feat_authz`.
///
/// It is kept, because an adopted worktree stays where it is, and its name need not be the one of its directory.
/// It is empty for a workspace that is the directory of its factory itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkspaceDir(PathBuf);

/// What can be wrong with a [`WorkspaceDir`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceDirError {
    #[error("the directory of a workspace is below the one of its factory: `{text}`")]
    NotBelow { text: String },
}

impl WorkspaceDir {
    /// # Errors
    ///
    /// [`WorkspaceDirError`] when `path` is absolute, or has a `.` at its start or a `..` in it.
    pub fn new(path: &Path) -> Result<Self, WorkspaceDirError> {
        if path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            Ok(Self(path.components().collect()))
        } else {
            Err(WorkspaceDirError::NotBelow {
                text: path.display().to_string(),
            })
        }
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Where it is on a machine on which its factory is at `factory`.
    pub fn below(&self, factory: &Path) -> PathBuf {
        // Joining nothing would add a slash at the end.
        if self.0.as_os_str().is_empty() {
            factory.to_path_buf()
        } else {
            factory.join(&self.0)
        }
    }
}

impl fmt::Display for WorkspaceDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_of_a_workspace_is_below_the_one_of_its_factory() {
        let authz = WorkspaceDir::new(Path::new("0.19/feat_authz")).expect("a directory");
        let itself = WorkspaceDir::new(Path::new("")).expect("a directory");

        assert_eq!(
            authz.below(Path::new("/git/kp")),
            Path::new("/git/kp/0.19/feat_authz")
        );
        assert_eq!(
            itself.below(Path::new("/git/kp")).as_os_str(),
            "/git/kp",
            "no slash at the end"
        );
        for path in ["/git/kp", "../kp", "0.19/../../x"] {
            assert_eq!(
                WorkspaceDir::new(Path::new(path)),
                Err(WorkspaceDirError::NotBelow { text: path.into() })
            );
        }
    }
}
