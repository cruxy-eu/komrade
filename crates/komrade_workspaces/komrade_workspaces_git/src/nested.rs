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
    changes_in_rebase, changes_not_looked_at, output_in, submodules_kept_in, unpushed_commits,
    unpushed_in_clone, unpushed_in_git_directory, unpushed_in_submodules,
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

/// What a look into a worktree or a clone found.
pub(crate) struct Searched {
    /// Every other repository and worktree in it, by their paths.
    pub(crate) nested: Vec<Found>,
    /// The git directory of every repository in it, also of a submodule.
    pub(crate) git_directories: BTreeSet<PathBuf>,
    /// What the clones somewhere else keep of the linked worktrees in it, and of the one that was looked into.
    pub(crate) kept_elsewhere: Vec<PathBuf>,
}

/// Looks for every other repository and worktree in the one at `worktree`, at any depth.
///
/// A submodule is none: its work is looked at with that of the checkout it is in, also when git only keeps its clone. A
/// link in the index that `.gitmodules` does not name is no submodule. No symbolic link is followed.
///
/// The git directory of each clone in it is looked into too: a worktree may be in there.
///
/// # Errors
///
/// When `worktree` itself cannot be listed.
pub(crate) fn search(worktree: &Path) -> Result<Searched> {
    let mut found = Vec::new();
    let mut git_directories = BTreeSet::new();
    let mut kept_elsewhere = Vec::from_iter(kept_of(worktree));
    let mut submodules = submodules_of(worktree);
    // The git directories whose commits are counted with those of the repository they are in.
    let mut counted = BTreeSet::new();
    let mut to_search = list(worktree)?.directories;
    while let Some(path) = to_search.pop() {
        if path.file_name() == Some(OsStr::new(".git")) {
            counted.insert(path.clone());
            git_directories.insert(path.clone());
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
            git_directories.insert(path.clone());
            // One that is not known to be a submodule's counts as another repository.
            let of_submodules = submodules_kept_in(&path).unwrap_or_default();
            git_directories.extend(of_submodules.iter().cloned());
            counted.extend(of_submodules);
        }
        match listed.holds {
            Holds::Checkout => {
                kept_elsewhere.extend(kept_of(&path));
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
    Ok(Searched {
        nested: found,
        git_directories,
        kept_elsewhere,
    })
}

/// Whether a repository or a worktree is at `directory` or in it, or may be: it cannot be searched whole.
pub(crate) fn may_hold_one(directory: &Path) -> bool {
    let holds_one = || -> Result<bool> {
        let is_one = !matches!(list(directory)?.holds, Holds::NoRepository);
        Ok(is_one || !search(directory)?.nested.is_empty())
    };
    match holds_one() {
        Ok(holds_one) => holds_one,
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

/// Each of those that were `found`, with the work in it.
pub(crate) fn read_nested(found: Vec<Found>) -> Vec<Nested> {
    let nested = found.into_iter().map(|found| {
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
    nested.collect()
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
    let commits = if kept_of(path).is_some() {
        // Its branches, stashes and tags stay in its clone.
        unpushed_commits(path)?.all()
    } else {
        let mut commits = unpushed_in_clone(path)?;
        commits += unpushed_in_submodules(path)?;
        commits
    };
    let uncommitted =
        lines_in(path, &status)? + changes_in_rebase(path)? + changes_not_looked_at(path)?;
    Ok(work_of(uncommitted, commits))
}

/// The directory that its clone keeps of the checkout at `path`, when that is a linked worktree and the clone is there.
fn kept_of(path: &Path) -> Option<PathBuf> {
    let link = fs::read(path.join(".git")).ok()?;
    let kept = path.join(OsStr::from_bytes(
        link.trim_ascii_end().strip_prefix(b"gitdir: ")?,
    ));
    kept.join("commondir").exists().then_some(kept)
}

fn lines_in(path: &Path, args: &[&str]) -> std::result::Result<usize, GitError> {
    let output = output_in(path, args)?;
    Ok(output
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .count())
}

/// The first of those that were `found` that is not among `named`.
///
/// # Errors
///
/// When it is a directory that could not be searched: there may be a repository in it.
pub(crate) fn first_not_named(
    found: Vec<Found>,
    named: &BTreeSet<PathBuf>,
) -> Result<Option<PathBuf>> {
    let other = found.into_iter().find(|found| !named.contains(&found.path));
    match other {
        Some(Found {
            path,
            kind: FoundKind::NotSearched { reason },
        }) => Err(Error::other(format!("`{}`: {reason}", path.display()))),
        Some(Found { path, .. }) => Ok(Some(path)),
        None => Ok(None),
    }
}
