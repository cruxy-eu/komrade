//! Removing a whole clone: its checkout, and its `.git` with every branch, stash and tag.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_git::command::output_in;
use komrade_workspaces::{
    CloneAt, CloneToRemove, IfWorkIsLost, ReadWorktreeError, RemoveWorktreeError, WorkAt,
};

use crate::cut_off::AtWork;
use crate::nested::{read_nested_in, work_in_checkout};
use crate::partial::Partial;
use crate::{Place, clone_of, holds_no_other, is_a_link, link_to, not_removed, place_of, read};

pub(crate) fn work_in(path: &Path, within: &Path) -> Result<CloneAt, ReadWorktreeError> {
    is_whole_clone(path, within)?;
    let nested = read_nested_in(path);
    let read = || {
        let found = read(path)?;
        let work = work_in_checkout(path)?;
        Ok::<_, GitError>((found, work, worktrees_elsewhere(path, within)?))
    };
    let not_read = |reason: String, nested| ReadWorktreeError::NotRead {
        path: path.into(),
        reason,
        nested,
    };
    let (found, work, worktrees) = match read() {
        Ok(read) => read,
        Err(error) => return Err(not_read(error.to_string(), nested.unwrap_or_default())),
    };
    Ok(CloneAt {
        at: WorkAt {
            path: path.into(),
            is_there: true,
            repository: found.repository().cloned(),
            branch: found.branch,
            head: None,
            work,
            nested: nested.map_err(|error| not_read(error.to_string(), Vec::new()))?,
        },
        worktrees,
    })
}

pub(crate) fn remove(clone: &CloneToRemove, within: &Path) -> Result<(), RemoveWorktreeError> {
    let CloneToRemove {
        path,
        if_work_is_lost,
        named,
    } = clone;
    is_whole_clone(path, within).map_err(|error| match error {
        ReadWorktreeError::NothingFound { path, reason } => {
            RemoveWorktreeError::NothingFound { path, reason }
        }
        ReadWorktreeError::NotRead { reason, .. } | ReadWorktreeError::Stays { reason, .. } => {
            not_removed(path, reason)
        }
    })?;
    // Held until it is gone, when git can say what to hold.
    let _alone = clone_of(path)
        .ok()
        .map(|common| AtWork::alone(&common))
        .transpose()
        .map_err(|error| not_removed(path, error))?;
    let partial = Partial::make(path).map_err(|error| not_removed(path, error))?;
    let moved = may_go(path, within, *if_work_is_lost, named).and_then(|()| {
        // In one step, so that what is cut off leaves no half of it at its path.
        std::fs::rename(path, partial.clone_path()).map_err(|error| not_removed(path, error))
    });
    let emptied = partial.remove();
    moved?;
    if let Err(error) = emptied {
        tracing::warn!(%error, path = %path.display(), "a clone is gone, and not all of its disk is free: the next clone next to it removes the rest");
    }
    Ok(())
}

/// Whether the clone at `path` can go without losing anything that nobody agreed to.
fn may_go(
    path: &Path,
    within: &Path,
    if_work_is_lost: IfWorkIsLost,
    named: &BTreeSet<PathBuf>,
) -> Result<(), RemoveWorktreeError> {
    if if_work_is_lost == IfWorkIsLost::Refuse {
        let work = work_in_checkout(path).map_err(|error| not_removed(path, error))?;
        if !work.is_none() {
            return Err(RemoveWorktreeError::WorkWouldBeLost {
                path: path.into(),
                work,
            });
        }
    }
    match worktrees_elsewhere(path, within) {
        Ok(worktrees) => {
            if let Some(worktree) = worktrees.difference(named).next() {
                let worktree = worktree.display();
                let reason =
                    format!("its worktree `{worktree}` would lose it, and nobody agreed to that");
                return Err(not_removed(path, reason));
            }
        }
        // Git cannot read it, and I agreed to lose it as it is.
        Err(_) if if_work_is_lost == IfWorkIsLost::LoseIt => {}
        Err(error) => return Err(not_removed(path, error)),
    }
    holds_no_other(path, named)
}

/// Whether the main checkout of a clone is at `path`, with its git directory in it.
fn is_whole_clone(path: &Path, within: &Path) -> Result<(), ReadWorktreeError> {
    let stays = |reason: String| ReadWorktreeError::Stays {
        path: path.into(),
        reason,
    };
    if let Some(link) = link_to(path, within) {
        return Err(stays(is_a_link(&link)));
    }
    let nothing = |reason: String| ReadWorktreeError::NothingFound {
        path: path.into(),
        reason,
    };
    match place_of(path, within).map_err(|error| stays(error.to_string()))? {
        Place::Checkout => {}
        Place::Gone => return Err(nothing("no clone is there any more".into())),
        Place::Unseen { reason } => return Err(nothing(reason)),
        Place::NoFactory { reason } => return Err(stays(reason)),
    }
    let is_directory = path
        .join(".git")
        .symlink_metadata()
        .is_ok_and(|git| git.is_dir());
    if is_directory {
        Ok(())
    } else {
        Err(stays("it is no whole clone".into()))
    }
}

/// The linked worktrees of the clone at `path` that are not in it: each that is there, and each that somebody locked,
/// as one does with a worktree on a disk that is not always there.
///
/// Git names each with every link in its path followed. One below `within` is named from there.
fn worktrees_elsewhere(path: &Path, within: &Path) -> Result<BTreeSet<PathBuf>, GitError> {
    let listed = output_in(path, &["worktree", "list", "--porcelain", "-z"])?;
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let (clone, root) = (resolved(path), resolved(within));
    let mut worktrees = BTreeSet::new();
    let mut last = None;
    for line in listed.split(|byte| *byte == 0) {
        if let Some(worktree) = line.strip_prefix(b"worktree ") {
            let worktree = PathBuf::from(OsStr::from_bytes(worktree));
            last = (!worktree.starts_with(&clone)).then(|| match worktree.strip_prefix(&root) {
                Ok(below) => within.join(below),
                Err(_) => worktree,
            });
        }
        let is_locked = line == b"locked" || line.starts_with(b"locked ");
        if let Some(worktree) = last.take_if(|it| is_locked || it.join(".git").exists()) {
            worktrees.insert(worktree);
        }
    }
    Ok(worktrees)
}
