//! The index of a worktree: which files git tracks there. No file of the worktree is opened, and no link is followed.

use std::path::{Path, PathBuf};

use komrade_git::IndexWatch;
use komrade_git::command::tracked;
use komrade_workspaces::{TrackedFiles, TrackedFilesError, WorktreeIndex};

/// The index of one worktree on this machine's disk, watched until this is dropped.
#[derive(Debug)]
pub struct GitIndex {
    worktree: PathBuf,
    watch: IndexWatch,
}

impl GitIndex {
    pub(crate) async fn open(worktree: &Path) -> Result<Self, TrackedFilesError> {
        let worktree = worktree.to_path_buf();
        on_disk(move || {
            let watch = IndexWatch::new(&worktree).map_err(not_known)?;
            Ok(Self { worktree, watch })
        })
        .await
    }
}

impl WorktreeIndex for GitIndex {
    async fn files(&mut self) -> Result<TrackedFiles, TrackedFilesError> {
        let worktree = self.worktree.clone();
        on_disk(move || {
            let paths = tracked(&worktree).map_err(not_known)?;
            Ok(TrackedFiles::at(paths))
        })
        .await
    }

    async fn changed(&mut self) {
        self.watch.changed().await;
    }
}

/// Runs `work` where it may wait for the disk.
async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, TrackedFilesError> + Send + 'static,
) -> Result<T, TrackedFilesError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(not_known(error)))
}

fn not_known(error: impl ToString) -> TrackedFilesError {
    TrackedFilesError {
        reason: error.to_string(),
    }
}
