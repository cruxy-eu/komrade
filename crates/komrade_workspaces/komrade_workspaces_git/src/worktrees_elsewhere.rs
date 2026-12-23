//! The linked worktrees that would lose their clone, because that goes with the worktree or the clone it is in.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_git::command::{output_in_git_directory, submodules_kept_in};

use crate::nested::Searched;

/// The linked worktrees that are not in the worktree or the clone at `path`, of every repository that goes with it: of
/// each that was found in it, also when it is the clone's own or a submodule's, and of each that a clone somewhere else
/// keeps for a submodule of a worktree that goes.
///
/// # Errors
///
/// When those of one of these repositories cannot be listed, with the reason.
pub(crate) fn worktrees_elsewhere(
    path: &Path,
    within: &Path,
    searched: &Searched,
) -> Result<BTreeSet<PathBuf>, String> {
    let not_listed = |repository: &Path, error: &GitError| {
        let repository = repository.display();
        format!("the worktrees of the repository `{repository}` could not be listed: {error}")
    };
    let mut repositories = searched.git_directories.clone();
    for kept in &searched.kept_elsewhere {
        let of_submodules = submodules_kept_in(kept);
        repositories.extend(of_submodules.map_err(|error| not_listed(kept, &error))?);
    }
    let mut worktrees = BTreeSet::new();
    for repository in repositories {
        let listed = worktrees_of(&repository, path, within);
        worktrees.extend(listed.map_err(|error| not_listed(&repository, &error))?);
    }
    Ok(worktrees)
}

/// The linked worktrees of the git directory `repository` that are not in `path`: each that is there, or may be, and
/// each that somebody locked, as one does with a worktree on a disk that is not always there.
///
/// Git names each with every link in its path followed. One below `within` is named from there.
fn worktrees_of(
    repository: &Path,
    path: &Path,
    within: &Path,
) -> Result<BTreeSet<PathBuf>, GitError> {
    let mut worktrees = BTreeSet::new();
    if !keeps_worktrees(repository)? {
        return Ok(worktrees);
    }
    let listed = output_in_git_directory(repository, &["worktree", "list", "--porcelain", "-z"])?;
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    let (gone, root) = (resolved(path), resolved(within));
    // The first is the repository itself.
    let mut is_linked = false;
    let mut last = None;
    for line in listed.split(|byte| *byte == 0) {
        if let Some(worktree) = line.strip_prefix(b"worktree ") {
            let worktree = PathBuf::from(OsStr::from_bytes(worktree));
            let is_elsewhere = is_linked && !worktree.starts_with(&gone);
            last = is_elsewhere.then(|| match worktree.strip_prefix(&root) {
                Ok(below) => within.join(below),
                Err(_) => worktree,
            });
            is_linked = true;
        }
        let is_locked = line == b"locked" || line.starts_with(b"locked ");
        let may_be_there = |it: &Path| !matches!(it.join(".git").try_exists(), Ok(false));
        if let Some(worktree) = last.take_if(|it| is_locked || may_be_there(it)) {
            worktrees.insert(worktree);
        }
    }
    Ok(worktrees)
}

/// Whether the git directory `repository` has linked worktrees. Without any, git is not asked: a repository that it
/// cannot read has none to lose either.
fn keeps_worktrees(repository: &Path) -> Result<bool, GitError> {
    match fs::read_dir(repository.join("worktrees")) {
        Ok(mut kept) => Ok(kept.next().is_some()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(GitError::CommandError(error.to_string())),
    }
}
