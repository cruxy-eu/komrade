//! Telling a repository's own clone from a linked worktree, by its `.git`.

use std::path::Path;

/// What a worktree is on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeKind {
    /// A linked worktree, whose `.git` is a file pointing at its
    /// repository; removing it leaves the repository.
    Linked,
    /// A repository's own clone, its main worktree with its `.git`
    /// directory inside it; removing it removes the repository.
    Clone,
}

impl WorktreeKind {
    /// The kind of the worktree at `path`: a clone when its `.git` is a
    /// directory, linked otherwise.
    pub fn at(path: &Path) -> Self {
        if path.join(".git").is_dir() {
            Self::Clone
        } else {
            Self::Linked
        }
    }
}
