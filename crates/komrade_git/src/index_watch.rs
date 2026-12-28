//! Hears when git writes the index of one worktree: a file was added, removed or committed, or another branch was
//! checked out.
//!
//! It watches the git directory of that worktree and not what is under it, so no working tree. It has no timer: the
//! system says when a file changed.

use std::path::Path;
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use thiserror::Error;
use tokio::sync::watch;

use crate::command::git_directory_of;

/// How long the index is not written before that is told: a rebase writes it for each commit.
const SETTLED_AFTER: Duration = Duration::from_millis(500);

/// How long it is held back at most while git goes on writing.
const TOLD_WITHIN: Duration = Duration::from_secs(5);

/// Why the index of a worktree is not watched.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("the index of the worktree cannot be watched: {reason}")]
pub struct IndexWatchError {
    pub reason: String,
}

/// A watch over the index of one worktree, until it is dropped.
#[derive(Debug)]
pub struct IndexWatch {
    _watcher: RecommendedWatcher,
    /// How often it was written so far.
    written: watch::Receiver<u64>,
}

impl IndexWatch {
    /// A watch over the index of the worktree at `worktree`. What is read of it after this is what
    /// [`changed`](Self::changed) tells of when it is another one.
    ///
    /// It looks at the disk.
    ///
    /// # Errors
    ///
    /// [`IndexWatchError`] when no worktree is there, or the system does not watch it.
    pub fn new(worktree: &Path) -> Result<Self, IndexWatchError> {
        let directory = git_directory_of(worktree).map_err(|error| IndexWatchError {
            reason: error.to_string(),
        })?;
        let not_watched = |error: notify::Error| IndexWatchError {
            reason: error.to_string(),
        };
        let (writes, written) = watch::channel(0);
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            // After an error it may have been written.
            if event.is_ok_and(|event| !is_of_index(&event)) {
                return;
            }
            writes.send_modify(|writes| *writes += 1);
        })
        .map_err(not_watched)?;
        watcher
            .watch(&directory, RecursiveMode::NonRecursive)
            .map_err(not_watched)?;
        Ok(Self {
            _watcher: watcher,
            written,
        })
    }

    /// Waits until the index was written since this last returned, and git has settled.
    ///
    /// When it is dropped before it returns, what it saw is told the next time.
    pub async fn changed(&mut self) {
        let mut seen = self.written.clone();
        if seen.changed().await.is_err() {
            // The system stopped telling, so there is nothing to wait for.
            return std::future::pending().await;
        }
        let settled = async {
            while let Ok(Ok(())) = tokio::time::timeout(SETTLED_AFTER, seen.changed()).await {}
        };
        // What git still writes after that is told the next time.
        let _ = tokio::time::timeout(TOLD_WITHIN, settled).await;
        self.written.mark_unchanged();
    }
}

/// Whether the index may have been written. git writes `index.lock` next to it, and gives that its name.
fn is_of_index(event: &Event) -> bool {
    if event.need_rescan() {
        return true;
    }
    !matches!(event.kind, EventKind::Access(_))
        && event
            .paths
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == "index"))
}

#[cfg(test)]
mod tests {
    use notify::event::{AccessKind, CreateKind};

    use super::*;

    #[test]
    fn only_the_index_that_git_wrote_is_a_change() {
        let of = |kind, path: &str| is_of_index(&Event::new(kind).add_path(path.into()));
        let create = EventKind::Create(CreateKind::File);

        assert!(of(create, "/git/kp/.git/index"));
        assert!(!of(create, "/git/kp/.git/index.lock"));
        assert!(!of(create, "/git/kp/.git/FETCH_HEAD"));
        assert!(!of(
            EventKind::Access(AccessKind::Any),
            "/git/kp/.git/index"
        ));
    }
}
