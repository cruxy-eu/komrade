//! Removing a whole clone: its checkout, and its `.git` with every branch, stash and tag.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_kernel::WorkspaceAddress;
use komrade_workspaces::{
    CloneToRemove, IfWorkIsLost, LeftBehind, ReadWorktreeError, RemoveWorktreeError, WorkAt,
};

use crate::cut_off::AtWork;
use crate::nested::{places_in, read_nested, search, work_in_checkout};
use crate::partial::Partial;
use crate::worktrees_elsewhere::worktrees_elsewhere;
use crate::{Place, clone_of, is_a_link, is_all_named, link_to, not_removed, place_of, read};

pub(crate) fn work_in(
    path: &Path,
    within: &Path,
    places: &BTreeMap<PathBuf, WorkspaceAddress>,
) -> Result<WorkAt, ReadWorktreeError> {
    is_whole_clone(path, within)?;
    let stays = |reason: String| ReadWorktreeError::Stays {
        path: path.into(),
        reason,
    };
    let searched = search(path).map_err(|error| stays(error.to_string()))?;
    let worktrees = worktrees_elsewhere(path, within, &searched).map_err(stays)?;
    let mut nested = read_nested(searched.nested);
    nested.extend(places_in(path, places, &nested));
    let read = || Ok::<_, GitError>((read(path)?, work_in_checkout(path)?));
    match read() {
        Ok((found, work)) => Ok(WorkAt {
            path: path.into(),
            is_there: true,
            repository: found.repository().cloned(),
            branch: found.branch,
            head: None,
            work,
            nested,
            worktrees,
        }),
        Err(error) => Err(ReadWorktreeError::NotRead {
            path: path.into(),
            reason: error.to_string(),
            nested,
            worktrees,
        }),
    }
}

pub(crate) fn remove(
    clone: &CloneToRemove,
    within: &Path,
) -> Result<Option<LeftBehind>, RemoveWorktreeError> {
    let CloneToRemove {
        path,
        if_work_is_lost,
        named,
    } = clone;
    is_whole_clone(path, within).map_err(|error| match error {
        ReadWorktreeError::NothingFound { path, reason } => {
            RemoveWorktreeError::NothingFound { path, reason }
        }
        ReadWorktreeError::WithoutGit { path } => RemoveWorktreeError::WithoutGit { path },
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
    let hidden = partial.directory().to_owned();
    let emptied = partial.remove();
    moved?;
    let left = emptied.err().filter(|_| hidden.exists());
    Ok(left.map(|error| LeftBehind {
        path: hidden,
        reason: error.to_string(),
    }))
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
    is_all_named(path, within, named)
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
        Place::NoProject { reason } => return Err(stays(reason)),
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
