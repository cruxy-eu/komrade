//! What the hub of a project keeps of a workspace.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use kibernetika_apimachinery::{Finalizer, ObjectMeta, Resource};
use komrade_kernel::{BranchName, MachineName, Repository, WorkspaceAddress};

use crate::contracts::IfWorkIsLost;
use crate::workspaces::End;

/// One directory on one machine for one piece of work.
///
/// Which branch is checked out in it is found, and never kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    /// When its removal was asked for, and what is to be cleaned up before it is gone.
    pub metadata: ObjectMeta,
    /// Its identity: its project, its folders and its name. It never changes, and is never used again.
    pub address: WorkspaceAddress,
    /// When it was started or adopted, for good. It tells two workspaces apart that had one address: that of one which
    /// was not made after all can be another one's later. A clone that was forgotten with its project has it again when
    /// it is adopted again. None on one that was kept before this was.
    pub placed_at: Option<DateTime<Utc>>,
    /// The machine it is bound to, for good.
    pub machine: MachineName,
    /// Where it is on that machine, below the directory of its project there.
    pub directory: WorkspaceDir,
    /// What that directory is. It is decided when the workspace is made, and never changes.
    pub layout: Layout,
    /// What it is called in a list. It starts as its prompt, shortened, or as its name.
    pub title: String,
    /// What it was started with. None for an adopted one.
    pub prompt: Option<String>,
    /// What it asked for. [`machine`](Self::machine) is what it got.
    pub placement: Placement,
    /// The workspace it was started from, in the same project. None once that one is removed.
    pub parent: Option<WorkspaceAddress>,
    /// What its first session is started with, when it asks for one.
    pub first_session: Option<FirstSession>,
    /// The repositories it touches, none of them twice. None when its clone names no repository.
    pub repositories: Vec<WorkspaceRepository>,
    /// When it was archived: its worktrees go, and its branches and this record stay.
    pub archived_at: Option<DateTime<Utc>>,
    /// What its machine began and did not finish. None once its worktrees were all made, and once they were all
    /// removed: one that is missing then was not cut off, and one that is there then is somebody's.
    pub unfinished: Option<Unfinished>,
}

/// Everything of a [`Workspace`] as a store kept it, for [`Workspace::from_parts`]. Each field is the one of that name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceParts {
    pub metadata: ObjectMeta,
    pub address: WorkspaceAddress,
    pub placed_at: Option<DateTime<Utc>>,
    pub machine: MachineName,
    pub directory: WorkspaceDir,
    pub layout: Layout,
    pub title: String,
    pub prompt: Option<String>,
    pub placement: Placement,
    pub parent: Option<WorkspaceAddress>,
    pub first_session: Option<FirstSession>,
    pub repositories: Vec<WorkspaceRepository>,
    pub archived_at: Option<DateTime<Utc>>,
    pub unfinished: Option<Unfinished>,
}

/// Why a workspace was not made again from what was kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceError {
    #[error("the repository `{repository}` is in it twice")]
    RepositoryTwice { repository: Repository },
}

/// What the directory of a workspace is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The worktree of its one repository. An adopted worktree is one, whatever its project has.
    IsWorktree,
    /// The directory above a worktree for each of its repositories, also while it has one: another can join.
    HoldsWorktrees,
}

/// What a machine does to the worktrees of a workspace. It is kept before the first is touched, so that a daemon
/// which starts knows what was cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfinished {
    /// They are being made.
    Making,
    /// The one of `repository`, which joins the workspace, is being made. The others are none of its business.
    Adding { repository: Repository },
    /// They are being removed, because the workspace is archived or removed.
    Ending {
        /// What was asked for the work in them that is nowhere else.
        if_work_is_lost: IfWorkIsLost,
    },
}

/// Where a workspace may run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Placement {
    /// Its hub picks a machine.
    #[default]
    Anywhere,
    Machine {
        machine: MachineName,
    },
}

/// What the first session of a workspace is started with.
///
/// Agents come with step B1 of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstSession {
    /// My shell alone.
    Shell,
}

/// What holds a workspace back from being gone: its worktrees, which its machine removes.
pub const WORKTREES: &str = "komrade.io/worktrees";

impl Workspace {
    /// The workspace again, from what a store kept of it.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError`] when what was kept breaks an invariant of a workspace.
    pub fn from_parts(parts: WorkspaceParts) -> Result<Self, WorkspaceError> {
        let WorkspaceParts {
            metadata,
            address,
            placed_at,
            machine,
            directory,
            layout,
            title,
            prompt,
            placement,
            parent,
            first_session,
            repositories,
            archived_at,
            unfinished,
        } = parts;
        let mut seen = BTreeSet::new();
        if let Some(twice) = repositories.iter().find(|it| !seen.insert(&it.repository)) {
            let repository = twice.repository.clone();
            return Err(WorkspaceError::RepositoryTwice { repository });
        }
        Ok(Self {
            metadata,
            address,
            placed_at,
            machine,
            directory,
            layout,
            title,
            prompt,
            placement,
            parent,
            first_session,
            repositories,
            archived_at,
            unfinished,
        })
    }

    /// The metadata of a workspace that has worktrees.
    pub fn with_worktrees() -> ObjectMeta {
        let mut metadata = ObjectMeta::default();
        metadata.add_finalizer(Finalizer::new(WORKTREES));
        metadata
    }

    /// Where its worktrees are on a machine on which its project is at `project`: its directory itself, or one in
    /// it for each repository, as its layout says.
    pub fn worktrees(&self, project: &Path) -> Vec<PathBuf> {
        let directory = self.directory.below(project);
        if !self.has_directory_above() {
            return vec![directory];
        }
        self.repositories
            .iter()
            .map(|touched| directory.join(touched.repository.name()))
            .collect()
    }

    /// Whether it has a worktree of `repository`, or is to have one.
    pub fn touches(&self, repository: &Repository) -> bool {
        self.repositories
            .iter()
            .any(|touched| touched.repository == *repository)
    }

    /// Whether the directory of a worktree of `repository` in it is the one of a repository that it touches. The file
    /// system may take two names for one that differ in case alone.
    pub fn has_directory_for(&self, repository: &Repository) -> bool {
        self.repositories.iter().any(|touched| {
            let name = touched.repository.name();
            name.eq_ignore_ascii_case(repository.name())
        })
    }

    /// Whether its worktrees are to go, and that was not finished.
    pub fn is_ending(&self) -> bool {
        self.metadata.is_deleted() || matches!(self.unfinished, Some(Unfinished::Ending { .. }))
    }

    /// How it ends, when its worktrees are to go.
    pub fn how_it_ends(&self) -> Option<End> {
        if !self.is_ending() {
            None
        } else if self.archived_at.is_some() && !self.metadata.is_deleted() {
            Some(End::Archive)
        } else {
            Some(End::Remove)
        }
    }

    /// Whether there can be worktrees of it. Once it was archived there are none, and one that is made at their place
    /// since is somebody's.
    pub fn may_have_worktrees(&self) -> bool {
        self.archived_at.is_none() || self.unfinished.is_some()
    }

    /// Whether its directory holds a worktree for each of its repositories, and is none itself.
    pub fn has_directory_above(&self) -> bool {
        self.layout == Layout::HoldsWorktrees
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
    /// The branch that the lowest one was started from. None when that was the default branch, or is not known: the
    /// branch of an adopted worktree does not say.
    pub base: Option<BranchName>,
}

/// The directory of a workspace, from the directory of its project: `0.19/feat_authz`.
///
/// It is kept, because an adopted worktree stays where it is, and its name need not be the one of its directory.
/// It is empty for a workspace that is the directory of its project itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorkspaceDir(PathBuf);

/// What can be wrong with a [`WorkspaceDir`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceDirError {
    #[error("the directory of a workspace is below the one of its project: `{text}`")]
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

    /// Where a workspace that is started at `address` is: its folders are directories. An adopted one may be
    /// somewhere else.
    pub(crate) fn proposed(address: &WorkspaceAddress) -> Self {
        let folders = address.folders.iter().map(ToString::to_string);
        Self(folders.chain([address.name.to_string()]).collect())
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Where it is on a machine on which its project is at `project`.
    pub fn below(&self, project: &Path) -> PathBuf {
        // Joining nothing would add a slash at the end.
        if self.0.as_os_str().is_empty() {
            project.to_path_buf()
        } else {
            project.join(&self.0)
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
    fn the_directory_of_a_workspace_is_below_the_one_of_its_project() {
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
