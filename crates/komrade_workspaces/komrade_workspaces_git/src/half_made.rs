//! A worktree that git was cut off while making: what tells it from every other directory.
//!
//! Git locks a worktree with a reason of its own while it makes it, and unlocks it once it is whole.
//! So one that has that lock, and that no git works on any more, was cut off.

use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{Error, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use komrade_git::command::run_git_at;

use crate::partial::hold_in;

/// Why git says that a worktree is locked while it makes it.
const REASON: &str = "initializing";

/// A worktree that git has not finished, or never will.
#[derive(Debug)]
pub(crate) struct HalfMade {
    path: PathBuf,
}

impl HalfMade {
    /// The one at `path`, when git began it there.
    pub(crate) fn at(path: &Path) -> Option<Self> {
        let link = fs::read_to_string(path.join(".git")).ok()?;
        let of_git = path.join(link.trim_end().strip_prefix("gitdir: ")?);
        let reason = fs::read_to_string(of_git.join("locked")).ok()?;
        let is_at = fs::read_to_string(of_git.join("gitdir")).ok()?;
        let is_there = of_git.join(is_at.trim_end()).canonicalize().ok()?
            == path.join(".git").canonicalize().ok()?;
        (reason.trim() == REASON && is_there).then(|| Self { path: path.into() })
    }

    /// How many files in it git did not put there: none when it holds the files of its commit alone, each whole or
    /// cut off, and maybe not all of them.
    pub(crate) fn files_of_others(&self) -> Result<usize> {
        // Its own index is written last, so the files are compared with one of their commit.
        let directory = tempfile::tempdir()?;
        let index = directory.path().join("index");
        self.git(&index, &[OsStr::new("read-tree"), OsStr::new("HEAD")])?;
        let status = [
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--ignored",
            "--no-renames",
        ]
        .map(OsStr::new);
        let status = self.git(&index, &status)?;
        let mut count = 0;
        for entry in status.split(|byte| *byte == 0) {
            let is_gits = match entry {
                [] | [b' ', b'D', b' ', ..] => true,
                [b' ', b'M', b' ', file @ ..] => {
                    self.is_cut_off(&index, Path::new(OsStr::from_bytes(file)))?
                }
                _ => false,
            };
            count += usize::from(!is_gits);
        }
        Ok(count)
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
        let path = self
            .path
            .to_str()
            .ok_or_else(|| Error::other(format!("`{}` is no UTF-8 text", self.path.display())))?;
        // Once for its files, and once for its lock.
        run_git_at(clone, &["worktree", "remove", "--force", "--force", path])
            .map(|_| ())
            .map_err(|error| Error::other(error.to_string()))
    }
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
