//! The other git repositories and worktrees in a worktree: they would go with it, and git says nothing of what is in
//! them, or nothing at all.
//!
//! One look lists each directory once, by the names and the kinds of what it holds: it opens no file and asks for the
//! size or the time of none. Git is asked only where there is a repository.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use komrade_git::GitError;
use komrade_git::command::{
    output_in, submodules_kept_in, uncommitted_changes, unpushed_commits, unpushed_in_clone,
    unpushed_in_git_directory, unpushed_in_submodules,
};
use komrade_kernel::WorkspaceAddress;
use komrade_workspaces::{Nested, NestedNotKnown, WorkToLose};

use crate::cut_off::{entries, real, submodules_in};
use crate::{is_there, work_of};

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
        let work = work.map_err(|reason| NestedNotKnown::NotRead { reason });
        Nested {
            path: found.path,
            work,
        }
    });
    nested.collect()
}

/// Each of `places` in the directory at `path` that has something at it and is not among those `found` there: what a
/// workspace names is never passed over.
pub(crate) fn places_in(
    path: &Path,
    places: &BTreeMap<PathBuf, WorkspaceAddress>,
    found: &[Nested],
) -> Vec<Nested> {
    let around = real(path);
    let found: BTreeSet<_> = found.iter().map(|it| real(&it.path)).collect();
    let named = places.keys().map(|place| real(place));
    let named = named.chain(found.iter().cloned()).collect();
    let in_it = places.iter().filter(|(place, _)| {
        let at = real(place);
        at != around && at.starts_with(&around) && !found.contains(&at)
    });
    let there = in_it.filter_map(|(place, workspace)| {
        let not_known = match is_left_at(place, &named) {
            Ok(Left::Nothing) => return None,
            Ok(Left::Files) => NestedNotKnown::IsFolder {
                workspace: workspace.clone(),
            },
            Ok(Left::Repository) => NestedNotKnown::NotRead {
                reason: "it has a `.git`, and no repository was found there".to_owned(),
            },
            Err(error) => NestedNotKnown::NotRead {
                reason: format!("it could not be looked at: {error}"),
            },
        };
        Some(Nested {
            path: place.clone(),
            work: Err(not_known),
        })
    });
    there.collect()
}

/// What is at the place of a worktree.
enum Left {
    Nothing,
    Files,
    Repository,
}

/// What is at `place`, but for what is at those that are `named` themselves.
fn is_left_at(place: &Path, named: &BTreeSet<PathBuf>) -> Result<Left> {
    if is_there(&place.join(".git"))? {
        return Ok(Left::Repository);
    }
    match holds_more(&real(place), named) {
        Ok(true) => Ok(Left::Files),
        Ok(false) => Ok(Left::Nothing),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Left::Nothing),
        Err(error) => Err(error),
    }
}

/// Whether anything is in `directory` that is not at one of `named`.
fn holds_more(directory: &Path, named: &BTreeSet<PathBuf>) -> Result<bool> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if named.contains(&path) {
            continue;
        }
        let leads_to_one = named.iter().any(|it| it.starts_with(&path));
        if !(leads_to_one && entry.file_type()?.is_dir()) || holds_more(&path, named)? {
            return Ok(true);
        }
    }
    Ok(false)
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
    let commits = if kept_of(path).is_some() {
        // Its branches, stashes and tags stay in its clone.
        unpushed_commits(path)?.all()
    } else {
        let mut commits = unpushed_in_clone(path)?;
        commits += unpushed_in_submodules(path)?;
        commits
    };
    Ok(work_of(uncommitted_changes(path)?, commits))
}

/// The directory that its clone keeps of the checkout at `path`, when that is a linked worktree and the clone is there.
fn kept_of(path: &Path) -> Option<PathBuf> {
    let link = fs::read(path.join(".git")).ok()?;
    let kept = path.join(OsStr::from_bytes(
        link.trim_ascii_end().strip_prefix(b"gitdir: ")?,
    ));
    kept.join("commondir").exists().then_some(kept)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_in_a_directory_counts_only_when_something_is_at_it() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let around = root.join("around");
        for made in ["files/src", "empty", "found/.git", "hidden/.git"] {
            fs::create_dir_all(around.join(made)).unwrap();
        }
        for made in [
            "above/one/src",
            "above/deeper/two/src",
            "beside/one/src",
            "beside/notes",
        ] {
            fs::create_dir_all(around.join(made)).unwrap();
        }
        fs::create_dir_all(root.join("around-it/files")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("link")).unwrap();
        let workspace: WorkspaceAddress = "kp/inner".parse().unwrap();
        let through_a_link = root.join("link/around/files");
        let in_it = [
            "files",
            "empty",
            "found",
            "hidden",
            "gone",
            "gone/deeper",
            "above",
            "above/one",
            "above/deeper/two",
            "beside",
            "beside/one",
        ];
        let places = in_it.map(|name| around.join(name)).into_iter();
        let places = places.chain([
            around.clone(),
            root.join("around-it/files"),
            through_a_link.clone(),
        ]);
        let places = places.map(|place| (place, workspace.clone())).collect();
        let found = [Nested {
            path: around.join("found"),
            work: Ok(WorkToLose::default()),
        }];

        let there = places_in(&around, &places, &found);

        let folders = there.iter().filter(|it| it.is_folder());
        let folders: Vec<_> = folders.map(|it| it.path.clone()).collect();
        let mut expected: Vec<_> = [
            "above/deeper/two",
            "above/one",
            "beside",
            "beside/one",
            "files",
        ]
        .map(|name| around.join(name))
        .into();
        expected.push(through_a_link);
        assert_eq!(folders, expected, "`above` holds nothing that is not named");
        let others = there.iter().filter(|it| !it.is_folder());
        let others: Vec<_> = others.map(|it| it.path.clone()).collect();
        assert_eq!(others, [around.join("hidden")], "it is never passed over");
    }
}
