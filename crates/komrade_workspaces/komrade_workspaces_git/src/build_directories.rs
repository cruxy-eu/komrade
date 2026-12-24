//! The build directories of a worktree: found, measured and removed.
//!
//! One with another repository or worktree in it stays, and is not measured: its work is not looked at.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use komrade_git::command::{ignored, output_in};
use komrade_workspaces::{BuildDirectoriesError, BuildDirectory, Cleaned};

use crate::nested::may_hold_one;

const NAMES: [&str; 2] = ["target", "node_modules"];

/// How many bytes the files in each of the build directories of `worktree` take.
pub(crate) fn measure(worktree: &Path) -> Result<Vec<BuildDirectory>, BuildDirectoriesError> {
    let found = build_directories(worktree)?.into_iter();
    Ok(found
        .filter(|path| !may_hold_one(&worktree.join(path)))
        .map(|path| BuildDirectory {
            bytes: bytes_in(&worktree.join(&path)),
            path,
        })
        .collect())
}

/// Removes them, and returns how many bytes they took. One that is gone meanwhile counts too.
pub(crate) fn clean(worktree: &Path) -> Result<Cleaned, BuildDirectoriesError> {
    let mut freed = 0;
    let mut kept = BTreeSet::new();
    for path in build_directories(worktree)? {
        let directory = worktree.join(&path);
        let bytes = bytes_in(&directory);
        // Measuring takes seconds, in which a file of it may have been committed.
        if !is_built(worktree, &path)? {
            continue;
        }
        if may_hold_one(&directory) {
            kept.insert(directory);
            continue;
        }
        match fs::remove_dir_all(&directory) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                let reason = format!("`{}`: {error}", directory.display());
                return Err(failed(worktree, reason));
            }
            _ => freed += bytes,
        }
    }
    Ok(Cleaned { bytes: freed, kept })
}

fn failed(worktree: &Path, reason: impl ToString) -> BuildDirectoriesError {
    BuildDirectoriesError {
        path: worktree.into(),
        reason: reason.to_string(),
    }
}

/// Every build directory of `worktree`, at any depth: one with the name of one that git ignores, and has no file of.
/// Their paths begin at the worktree, which git may know by another one than this.
fn build_directories(worktree: &Path) -> Result<Vec<PathBuf>, BuildDirectoriesError> {
    // Without it, git would answer for whatever repository is above the directory.
    if !worktree.join(".git").exists() {
        return Err(failed(worktree, "no worktree is there"));
    }
    let named = named_like_one(worktree);
    let ignored = ignored(worktree, &named).map_err(|error| failed(worktree, error))?;
    let mut found = Vec::new();
    for path in ignored {
        if is_built(worktree, &path)? {
            found.push(path);
        }
    }
    Ok(found)
}

/// Whether git ignores `path` in `worktree`, and has no file in it.
fn is_built(worktree: &Path, path: &Path) -> Result<bool, BuildDirectoriesError> {
    let is_ignored = !ignored(worktree, &[path.to_path_buf()])
        .map_err(|error| failed(worktree, error))?
        .is_empty();
    let text = path.to_str().ok_or_else(|| {
        failed(
            worktree,
            "a build directory has a path that is no UTF-8 text",
        )
    })?;
    let args = ["--literal-pathspecs", "ls-files", "-z", "--", text];
    let of_git = output_in(worktree, &args).map_err(|error| failed(worktree, error))?;
    Ok(is_ignored && of_git.is_empty())
}

/// Every directory in `worktree` with the name of a build directory. None of them is looked into, and neither is
/// another repository. No symbolic link is followed.
fn named_like_one(worktree: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut to_search = vec![PathBuf::new()];
    while let Some(directory) = to_search.pop() {
        for name in directories_in(&worktree.join(&directory)) {
            let path = directory.join(&name);
            if NAMES.iter().any(|build| name == *build) {
                found.push(path);
            } else if name != ".git" && !worktree.join(&path).join(".git").exists() {
                to_search.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The names of the directories in `directory`.
fn directories_in(directory: &Path) -> Vec<OsString> {
    // A build may be at work there, and what cannot be read is not removed either.
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name())
        .collect()
}

fn bytes_in(directory: &Path) -> u64 {
    let mut total = 0;
    let mut to_search = vec![directory.to_path_buf()];
    while let Some(directory) = to_search.pop() {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                to_search.push(entry.path());
            } else {
                total += metadata.len();
            }
        }
    }
    total
}
