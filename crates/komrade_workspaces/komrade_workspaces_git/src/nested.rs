//! The other git repositories and worktrees in a worktree: they would go with it, and git says nothing of what is in
//! them, or nothing at all.
//!
//! One look lists each directory once, by the names and the kinds of what it holds: it opens no file and asks for the
//! size or the time of none. Git is asked only where there is a repository.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_git::command::{
    output_in, submodules_kept_in, unpushed_commits, unpushed_in_clone, unpushed_in_git_directory,
    unpushed_in_submodules,
};
use komrade_workspaces::{Nested, WorkToLose};

use crate::cut_off::{entries, submodules_in};
use crate::work_of;

/// Something in a worktree that does not go without being named.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Found {
    pub(crate) path: PathBuf,
    pub(crate) kind: FoundKind,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FoundKind {
    /// A clone or a linked worktree.
    Checkout,
    Bare,
    /// A directory that could not be listed, so what is in it is not known.
    NotSearched {
        reason: String,
    },
}

/// Every other repository and worktree in the one at `worktree`, at any depth, by their paths.
///
/// A submodule is none: its work is looked at with that of the checkout it is in, also when git only keeps its clone. A
/// link in the index that `.gitmodules` does not name is no submodule. No symbolic link is followed.
///
/// The git directory of each clone in it is looked into too: a worktree may be in there.
///
/// # Errors
///
/// When `worktree` itself cannot be listed.
pub(crate) fn nested_in(worktree: &Path) -> Result<Vec<Found>> {
    let mut found = Vec::new();
    let mut submodules = submodules_of(worktree);
    // The git directories whose commits are counted with those of the repository they are in.
    let mut counted = BTreeSet::new();
    let mut to_search = list(worktree)?.directories;
    while let Some(path) = to_search.pop() {
        if path.file_name() == Some(OsStr::new(".git")) {
            counted.insert(path.clone());
        }
        let listed = match list(&path) {
            Ok(listed) => listed,
            // A build may be at work there.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                let reason = format!("it could not be searched: {error}");
                let kind = FoundKind::NotSearched { reason };
                found.push(Found { path, kind });
                continue;
            }
        };
        to_search.extend(listed.directories);
        if matches!(listed.holds, Holds::Bare) {
            // One that is not known to be a submodule's counts as another repository.
            counted.extend(submodules_kept_in(&path).unwrap_or_default());
        }
        match listed.holds {
            Holds::Checkout => {
                submodules.extend(submodules_of(&path));
                if !submodules.contains(&path) {
                    let kind = FoundKind::Checkout;
                    found.push(Found { path, kind });
                }
            }
            Holds::Bare if !counted.contains(&path) => {
                let kind = FoundKind::Bare;
                found.push(Found { path, kind });
            }
            Holds::Bare | Holds::NoRepository => {}
        }
    }
    found.sort();
    Ok(found)
}

/// Whether a repository or a worktree is at `directory` or in it, or may be: it cannot be searched whole.
pub(crate) fn may_hold_one(directory: &Path) -> bool {
    let holds_one = || -> Result<bool> {
        let is_one = !matches!(list(directory)?.holds, Holds::NoRepository);
        Ok(is_one || !nested_in(directory)?.is_empty())
    };
    match holds_one() {
        Ok(holds_one) => holds_one,
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

/// The same, each with the work in it.
pub(crate) fn read_nested_in(worktree: &Path) -> Result<Vec<Nested>> {
    let nested = nested_in(worktree)?.into_iter().map(|found| {
        let work = match found.kind {
            FoundKind::Checkout => work_in_checkout(&found.path).map_err(|error| error.to_string()),
            FoundKind::Bare => unpushed_in_git_directory(&found.path)
                .map(|commits| work_of(0, commits))
                .map_err(|error| error.to_string()),
            FoundKind::NotSearched { reason } => Err(reason),
        };
        Nested {
            path: found.path,
            work,
        }
    });
    Ok(nested.collect())
}

/// What a directory is by its entries, and the directories in it to look into.
struct Listed {
    holds: Holds,
    directories: Vec<PathBuf>,
}

enum Holds {
    Checkout,
    Bare,
    NoRepository,
}

fn list(directory: &Path) -> Result<Listed> {
    let mut directories = Vec::new();
    let mut is_checkout = false;
    let mut of_a_bare_one = 0;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            is_checkout = true;
        }
        of_a_bare_one += usize::from(name == "HEAD" || name == "objects" || name == "refs");
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => directories.push(entry.path()),
            Ok(_) => {}
            // It went since it was listed.
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let holds = if is_checkout {
        Holds::Checkout
    } else if of_a_bare_one == 3 {
        Holds::Bare
    } else {
        Holds::NoRepository
    };
    Ok(Listed { holds, directories })
}

/// Where the submodules of the checkout at `path` are. None when git cannot say: what is there then counts as another
/// repository.
fn submodules_of(path: &Path) -> BTreeSet<PathBuf> {
    let read = || -> std::result::Result<BTreeSet<PathBuf>, GitError> {
        let links = submodules_in(&output_in(path, &["ls-files", "--stage", "-z"])?);
        if links.is_empty() {
            return Ok(BTreeSet::new());
        }
        // From the index: a removal that was cut off may have taken the file.
        let named = output_in(
            path,
            &[
                "config",
                "--blob",
                ":.gitmodules",
                "-z",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
        )?;
        let named: BTreeSet<&Path> = entries(&named)
            .filter_map(|entry| {
                let end_of_key = entry.iter().position(|byte| *byte == b'\n')?;
                Some(Path::new(OsStr::from_bytes(entry.get(end_of_key + 1..)?)))
            })
            .collect();
        Ok(links
            .into_iter()
            .filter(|(_, link)| named.contains(link.as_path()))
            .map(|(_, link)| path.join(link))
            .collect())
    };
    read().unwrap_or_default()
}

/// The work that would go with the clone or the linked worktree at `path`.
pub(crate) fn work_in_checkout(path: &Path) -> std::result::Result<WorkToLose, GitError> {
    let status = [
        "-c",
        "core.fsmonitor=false",
        "status",
        "--porcelain",
        "--untracked-files=normal",
        "--ignore-submodules=none",
    ];
    let commits = if is_linked(path) {
        // Its branches, stashes and tags stay in its clone.
        unpushed_commits(path)?.all()
    } else {
        let mut commits = unpushed_in_clone(path)?;
        commits += unpushed_in_submodules(path)?;
        commits
    };
    Ok(work_of(lines_in(path, &status)?, commits))
}

/// Whether the checkout at `path` is a worktree of a clone that is somewhere else.
fn is_linked(path: &Path) -> bool {
    fs::read_to_string(path.join(".git")).is_ok_and(|link| {
        link.trim_end()
            .strip_prefix("gitdir: ")
            .is_some_and(|of_git| path.join(of_git).join("commondir").exists())
    })
}

fn lines_in(path: &Path, args: &[&str]) -> std::result::Result<usize, GitError> {
    let output = output_in(path, args)?;
    Ok(output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .count())
}

/// The first other repository in `worktree` that is not among `named`.
///
/// # Errors
///
/// When a directory that is not among them cannot be searched: there may be one in it.
pub(crate) fn first_not_named(
    worktree: &Path,
    named: &BTreeSet<PathBuf>,
) -> Result<Option<PathBuf>> {
    let other = nested_in(worktree)?
        .into_iter()
        .find(|found| !named.contains(&found.path));
    match other {
        Some(Found {
            path,
            kind: FoundKind::NotSearched { reason },
        }) => Err(Error::other(format!("`{}`: {reason}", path.display()))),
        Some(Found { path, .. }) => Ok(Some(path)),
        None => Ok(None),
    }
}
