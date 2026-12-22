//! A worktree whose making or removal was begun, and may have been cut off: what tells it from every other directory.
//!
//! Git locks a worktree with a reason of its own while it makes it, and unlocks it once it is whole.
//! komrade locks one with another reason before it removes the first file, and removes the `.git` in it last.
//! So one with either lock was cut off, unless somebody still works on it.

use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{Error, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use komrade_git::command::run_git_at;

use crate::partial::hold_in;

/// Why git says that a worktree is locked while it makes it.
const MAKING: &str = "initializing";

/// Why komrade says that a worktree is locked while it removes it.
const REMOVING: &str = "komrade is removing it";

/// What was begun with a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Begun {
    Making,
    Removing,
}

/// A worktree that is not whole, because it is being made or removed, or was when that was cut off.
#[derive(Debug)]
pub(crate) struct CutOff {
    path: PathBuf,
    begun: Begun,
}

impl CutOff {
    /// The one at `path`, when something was begun with it there.
    pub(crate) fn at(path: &Path) -> Option<Self> {
        let link = fs::read_to_string(path.join(".git")).ok()?;
        let of_git = path.join(link.trim_end().strip_prefix("gitdir: ")?);
        let begun = match fs::read_to_string(of_git.join("locked")).ok()?.trim() {
            MAKING => Begun::Making,
            REMOVING => Begun::Removing,
            _ => return None,
        };
        let is_at = fs::read_to_string(of_git.join("gitdir")).ok()?;
        let is_there = of_git.join(is_at.trim_end()).canonicalize().ok()?
            == path.join(".git").canonicalize().ok()?;
        is_there.then(|| Self {
            path: path.into(),
            begun,
        })
    }

    /// Begins the removal of the worktree at `path`, which is whole. One that somebody locked is refused.
    pub(crate) fn begin_removal(clone: &Path, path: &Path) -> Result<Self> {
        let target = as_text(path)?;
        run_git_at(clone, &["worktree", "lock", "--reason", REMOVING, target])
            .map_err(|error| Error::other(error.to_string()))?;
        Ok(Self {
            path: path.into(),
            begun: Begun::Removing,
        })
    }

    pub(crate) fn begun(&self) -> Begun {
        self.begun
    }

    /// How many files in it are neither git's nor known to be of no worth: none when it holds the files of its commit
    /// alone, and maybe not all of them.
    ///
    /// While it was made, git may have cut a file off. When it was being removed, its files were looked at before, so
    /// those that git ignores do not count, as they did not then.
    pub(crate) fn files_of_others(&self) -> Result<usize> {
        // Its own index is written last, so the files are compared with one of their commit.
        let directory = tempfile::tempdir()?;
        let index = directory.path().join("index");
        self.git(&index, &[OsStr::new("read-tree"), OsStr::new("HEAD")])?;
        if self.begun == Begun::Removing {
            self.restore_ignores(&index)?;
        }
        let ignored = match self.begun {
            Begun::Making => "--ignored=traditional",
            Begun::Removing => "--ignored=no",
        };
        let status = [
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            ignored,
            "--no-renames",
        ]
        .map(OsStr::new);
        let status = self.git(&index, &status)?;
        let mut count = 0;
        for entry in status.split(|byte| *byte == 0) {
            let is_gits = match entry {
                [] | [b' ', b'D', b' ', ..] => true,
                [b' ', b'M', b' ', file @ ..] if self.begun == Begun::Making => {
                    self.is_cut_off(&index, Path::new(OsStr::from_bytes(file)))?
                }
                _ => false,
            };
            count += usize::from(!is_gits);
        }
        Ok(count)
    }

    /// Writes each `.gitignore` of its commit that is not there any more: without it, what it ignores looks like
    /// somebody's.
    fn restore_ignores(&self, index: &Path) -> Result<()> {
        let list = ["ls-files", "-z", "--deleted", "--", ":(glob)**/.gitignore"].map(OsStr::new);
        for file in self.git(index, &list)?.split(|byte| *byte == 0) {
            if !file.is_empty() {
                let file = OsStr::from_bytes(file);
                let args = [OsStr::new("checkout-index"), OsStr::new("--"), file];
                self.git(index, &args)?;
            }
        }
        Ok(())
    }

    /// Whether `file` is the start of what its commit has there.
    fn is_cut_off(&self, index: &Path, file: &Path) -> Result<bool> {
        let path = self.path.join(file);
        if !path.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let mut name = OsStr::new("HEAD:").to_owned();
        name.push(file);
        let args = [OsStr::new("cat-file"), OsStr::new("--filters"), &name];
        let whole = self.git(index, &args)?;
        Ok(whole.starts_with(&fs::read(path)?))
    }

    fn git(&self, index: &Path, args: &[&OsStr]) -> Result<Vec<u8>> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.path)
            .args(["-c", "core.fsmonitor=false"])
            .args(args)
            .env("GIT_INDEX_FILE", index)
            .output()?;
        succeeded(output)
    }

    /// Removes it, with everything in it. Its branch stays in `clone`.
    pub(crate) fn clear(self, clone: &Path) -> Result<()> {
        remove_all_but_its_link(&self.path)?;
        // Once for its files, and once for its lock.
        let target = as_text(&self.path)?;
        run_git_at(clone, &["worktree", "remove", "--force", "--force", target])
            .map(|_| ())
            .map_err(|error| Error::other(error.to_string()))
    }
}

/// Removes everything in the worktree at `path` but its `.git`: for as long as a file is left, it is known as a
/// worktree.
pub(crate) fn remove_all_but_its_link(path: &Path) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn as_text(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::other(format!("`{}` is no UTF-8 text", path.display())))
}

/// The hold on a clone for as long as komrade makes a worktree of it: the lock of its git directory, which writes
/// nothing there.
#[derive(Debug)]
pub(crate) struct AtWork {
    lock: File,
}

impl AtWork {
    /// Says that a worktree of the clone with the git directory `common` is being made.
    pub(crate) fn begin(common: &Path) -> Result<Self> {
        let lock = File::open(common)?;
        lock.lock_shared()?;
        Ok(Self { lock })
    }

    /// The hold on the clone with the git directory `common`, when no git that komrade started makes a worktree of
    /// it, also none that a daemon left behind when it ended.
    pub(crate) fn alone(common: &Path) -> Result<Self> {
        let lock = File::open(common)?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { lock }),
            Err(TryLockError::WouldBlock) => Err(Error::other("git is still at work in its clone")),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Runs `git worktree add` with `args` in `clone`. Git and what it starts hold the clone too, for as long as one
    /// of them runs.
    pub(crate) fn add_worktree(&self, clone: &Path, args: &[&str]) -> Result<()> {
        let mut git = Command::new("git");
        git.arg("-C")
            .arg(clone)
            // Its monitor would run on, and hold the clone.
            .args(["-c", "core.fsmonitor=false", "worktree", "add"])
            .args(args)
            // Git translates the reason of its lock.
            .env("LANGUAGE", "en");
        hold_in(&self.lock, &mut git)?;
        succeeded(git.output()?).map(|_| ())
    }
}

fn succeeded(output: std::process::Output) -> Result<Vec<u8>> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let reason = String::from_utf8_lossy(&output.stderr);
        Err(Error::other(reason.trim().to_owned()))
    }
}
