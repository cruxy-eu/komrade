//! A worktree whose making or removal was begun, and may have been cut off: what tells it from every other directory.
//!
//! Git locks a worktree with a reason of its own while it makes it, and unlocks it once it is whole.
//! komrade locks one with another reason before it removes the first file, and removes the `.git` in it last.
//! So one with either lock was cut off, unless somebody still works on it.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File, TryLockError};
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use komrade_git::GitError;
use komrade_git::command::run_git_at;
use komrade_kernel::BranchName;

use tempfile::TempDir;

use crate::link_to;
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
    /// Where git keeps what it knows of it.
    of_git: PathBuf,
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
            of_git,
            begun,
        })
    }

    /// Begins the removal of the worktree at `path`, which is whole. One that somebody locked is refused.
    pub(crate) fn begin_removal(clone: &Path, path: &Path) -> Result<Self> {
        let target = as_text(path)?;
        run_git_at(clone, &["worktree", "lock", "--reason", REMOVING, target]).map_err(as_io)?;
        Self::at(path).ok_or_else(|| Error::other("git did not lock it"))
    }

    pub(crate) fn begun(&self) -> Begun {
        self.begun
    }

    /// How many files in it are neither git's nor known to be of no worth: none when it holds the files of its commit
    /// alone, and maybe not all of them.
    ///
    /// While it was made, git may have cut a file off, and one that somebody shortened looks the same. When it was
    /// being removed, its files were looked at before, so those that git ignores do not count, as they did not then.
    pub(crate) fn files_of_others(&self) -> Result<usize> {
        let files = Files::of(&self.path, &self.of_git)?;
        Ok(files.of_others(self.begun)?.len())
    }

    /// Takes the lock of a removal back that has removed nothing yet.
    pub(crate) fn take_back(self, clone: &Path) -> Result<()> {
        run_git_at(clone, &["worktree", "unlock", as_text(&self.path)?])
            .map(|_| ())
            .map_err(as_io)
    }

    /// Removes it, with everything in it. Its branch stays in `clone`.
    pub(crate) fn clear(self, clone: &Path) -> Result<()> {
        Files::of(&self.path, &self.of_git)?.empty_submodules()?;
        remove_all_but_its_link(&self.path)?;
        // Once for its files, and once for its lock.
        let target = as_text(&self.path)?;
        run_git_at(clone, &["worktree", "remove", "--force", "--force", target])
            .map(|_| ())
            .map_err(as_io)
    }
}

/// Whether somebody locked the worktree at `path`: git lets nobody remove it then.
pub(crate) fn is_locked_by_somebody(path: &Path) -> bool {
    let is_locked = || {
        let link = fs::read_to_string(path.join(".git")).ok()?;
        let of_git = path.join(link.trim_end().strip_prefix("gitdir: ")?);
        Some(of_git.join("locked").exists())
    };
    is_locked().unwrap_or_default() && CutOff::at(path).is_none()
}

/// The files of one checkout, a worktree or a submodule in one, next to those of its commit.
struct Files<'a> {
    path: &'a Path,
    /// Its own index, which git writes last.
    its_own: PathBuf,
    /// One of its commit.
    index: PathBuf,
    _directory: TempDir,
}

impl<'a> Files<'a> {
    fn of(path: &'a Path, of_git: &Path) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let files = Self {
            path,
            its_own: of_git.join("index"),
            index: directory.path().join("index"),
            _directory: directory,
        };
        let of_commit = if files.has_commit() {
            "HEAD"
        } else {
            "--empty"
        };
        files.git(&["read-tree", of_commit])?;
        Ok(files)
    }

    /// Whether there is a commit: a new branch may have none yet.
    fn has_commit(&self) -> bool {
        self.git(&["rev-parse", "--verify", "--quiet", "HEAD"])
            .is_ok()
    }

    /// Those that git did not put there, by their paths.
    fn of_others(&self, begun: Begun) -> Result<BTreeSet<PathBuf>> {
        let mut of_others = self.staged()?;
        if begun == Begun::Removing {
            self.restore_ignores()?;
        }
        let ignored = match begun {
            Begun::Making => "--ignored=traditional",
            Begun::Removing => "--ignored=no",
        };
        let status = self.git(&[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            ignored,
            "--no-renames",
            "--ignore-submodules=all",
        ])?;
        for entry in entries(&status) {
            let file = Path::new(OsStr::from_bytes(entry.get(3..).unwrap_or_default()));
            let is_gits = match entry {
                [b' ', b'D', ..] => true,
                [b' ', b'M', ..] if begun == Begun::Making => self.is_cut_off(file)?,
                _ => false,
            };
            if !is_gits {
                of_others.insert(file.into());
            }
        }
        for (commit, submodule) in self.submodules()? {
            of_others.extend(
                self.of_others_in(&submodule, &commit, begun)?
                    .into_iter()
                    .map(|file| submodule.join(file)),
            );
        }
        Ok(of_others)
    }

    /// Those in `submodule`, which the commit has at `commit`. Git says nothing of one whose `.git` is gone.
    fn of_others_in(
        &self,
        submodule: &Path,
        commit: &str,
        begun: Begun,
    ) -> Result<BTreeSet<PathBuf>> {
        let path = self.path.join(submodule);
        let itself = || Ok(BTreeSet::from([PathBuf::new()]));
        if link_to(&path, self.path).is_some() {
            return itself();
        }
        let is_directory = match path.symlink_metadata() {
            Ok(there) => there.is_dir(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeSet::new()),
            Err(error) => return Err(error),
        };
        if !is_directory {
            return itself();
        }
        if path.join(".git").symlink_metadata().is_err() {
            return match fs::read_dir(&path)?.next() {
                Some(_) => itself(),
                None => Ok(BTreeSet::new()),
            };
        }
        let head = run_git_at(&path, &["rev-parse", "--verify", "--quiet", "HEAD"]);
        if head.ok().as_deref() != Some(commit) {
            return itself();
        }
        Files::of(&path, &git_directory(&path)?)?.of_others(begun)
    }

    /// Empties each submodule but for its `.git`, those in it first: for as long as a file is left in one, git can
    /// tell whose it is.
    fn empty_submodules(&self) -> Result<()> {
        for (_, submodule) in self.submodules()? {
            let path = self.path.join(submodule);
            let is_one = link_to(&path, self.path).is_none() && path.join(".git").exists();
            if is_one {
                Files::of(&path, &git_directory(&path)?)?.empty_submodules()?;
                remove_all_but_its_link(&path)?;
            }
        }
        Ok(())
    }

    /// The commit and the path of each submodule.
    fn submodules(&self) -> Result<Vec<(String, PathBuf)>> {
        let list = self.git(&["ls-files", "--stage", "-z"])?;
        Ok(submodules_in(&list))
    }

    /// What is staged, and not in its commit.
    fn staged(&self) -> Result<BTreeSet<PathBuf>> {
        if !self.its_own.exists() {
            return Ok(BTreeSet::new());
        }
        let list: &[&str] = if self.has_commit() {
            &[
                "diff",
                "--cached",
                "--name-only",
                "--no-renames",
                "--ignore-submodules=none",
                "-z",
                "HEAD",
            ]
        } else {
            &["ls-files", "-z"]
        };
        let list: Vec<_> = list.iter().map(OsStr::new).collect();
        let staged = self.git_over(&self.its_own, &list)?;
        Ok(entries(&staged)
            .map(|file| PathBuf::from(OsStr::from_bytes(file)))
            .collect())
    }

    /// Writes each `.gitignore` of its commit that is not there any more: without it, what it ignores looks like
    /// somebody's.
    fn restore_ignores(&self) -> Result<()> {
        let gone = self.git(&["ls-files", "-z", "--deleted", "--", ":(glob)**/.gitignore"])?;
        for file in entries(&gone) {
            let args = [
                OsStr::new("checkout-index"),
                OsStr::new("--"),
                OsStr::from_bytes(file),
            ];
            self.git_over(&self.index, &args)?;
        }
        Ok(())
    }

    /// Whether `file` is the start of what its commit has there.
    fn is_cut_off(&self, file: &Path) -> Result<bool> {
        let path = self.path.join(file);
        if !path.symlink_metadata()?.is_file() {
            return Ok(false);
        }
        let mut name = OsStr::new("HEAD:").to_owned();
        name.push(file);
        let args = [OsStr::new("cat-file"), OsStr::new("--filters"), &name];
        let whole = self.git_over(&self.index, &args)?;
        Ok(whole.starts_with(&fs::read(path)?))
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        let args: Vec<_> = args.iter().map(OsStr::new).collect();
        self.git_over(&self.index, &args)
    }

    fn git_over(&self, index: &Path, args: &[&OsStr]) -> Result<Vec<u8>> {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.path)
            .args(["-c", "core.fsmonitor=false"])
            .args(args)
            .env("GIT_INDEX_FILE", index)
            .output()?;
        succeeded(output)
    }
}

/// The commit and the path of each submodule in `list`, which is what `git ls-files --stage -z` wrote.
pub(crate) fn submodules_in(list: &[u8]) -> Vec<(String, PathBuf)> {
    entries(list)
        .filter_map(|entry| {
            let of_link = entry.strip_prefix(b"160000 ")?;
            let tab = of_link.iter().position(|byte| *byte == b'\t')?;
            let (commit, path) = of_link.split_at(tab);
            let commit = String::from_utf8_lossy(commit);
            let commit = commit.split(' ').next()?.to_owned();
            Some((commit, PathBuf::from(OsStr::from_bytes(path.get(1..)?))))
        })
        .collect()
}

/// What git wrote with a NUL after each entry.
pub(crate) fn entries(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
}

/// Where git keeps what it knows of the checkout at `path`.
fn git_directory(path: &Path) -> Result<PathBuf> {
    run_git_at(path, &["rev-parse", "--absolute-git-dir"])
        .map(PathBuf::from)
        .map_err(as_io)
}

fn as_io(error: GitError) -> Error {
    Error::other(error.to_string())
}

/// Removes everything in the worktree at `path` but its `.git`: for as long as a file is left, it is known as a
/// worktree.
pub(crate) fn remove_all_but_its_link(path: &Path) -> Result<()> {
    if path.is_symlink() {
        return Err(Error::other(format!(
            "`{}` is a symbolic link",
            path.display()
        )));
    }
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

/// A worktree that git still knows, and that is not at its path any more: it was deleted or moved by hand.
#[derive(Debug)]
pub(crate) struct Gone {
    path: PathBuf,
    of_git: PathBuf,
    lock: Option<String>,
}

impl Gone {
    /// The one that was at `path`, where nothing is now, in the clone with the git directory `common`. None when that
    /// one knows of none there.
    pub(crate) fn from(common: &Path, path: &Path) -> Result<Option<Self>> {
        let wanted = real(&path.join(".git"));
        let Some(entries) = if_there(fs::read_dir(common.join("worktrees")))? else {
            return Ok(None);
        };
        for entry in entries {
            let of_git = entry?.path();
            let link = if_there(fs::read_to_string(of_git.join("gitdir")))?;
            if link.is_some_and(|link| real(&of_git.join(link.trim_end())) == wanted) {
                return Ok(Some(Self {
                    path: path.into(),
                    lock: if_there(fs::read_to_string(of_git.join("locked")))?,
                    of_git,
                }));
            }
        }
        Ok(None)
    }

    /// Whether it was gone before git had made it.
    pub(crate) fn was_being_made(&self) -> bool {
        self.lock.as_deref().map(str::trim) == Some(MAKING)
    }

    /// Whether somebody locked it, or something that was cut off left it locked.
    pub(crate) fn is_locked(&self) -> bool {
        self.lock.is_some()
    }

    /// Whether it was gone before komrade had removed it.
    pub(crate) fn was_being_removed(&self) -> bool {
        self.lock.as_deref().map(str::trim) == Some(REMOVING)
    }

    /// Has git forget it, when it was on `branch`. Refused when somebody locked it, and when git has something of it
    /// that is nowhere else.
    pub(crate) fn forget(self, clone: &Path, branch: &BranchName) -> Result<()> {
        let refused = |reason: &str| {
            Err(Error::other(format!(
                "git still knows the worktree that was there, and {reason}"
            )))
        };
        if let Some(lock) = &self.lock
            && ![MAKING, REMOVING].contains(&lock.trim())
        {
            return refused("it is locked");
        }
        let head = fs::read_to_string(self.of_git.join("HEAD"))?;
        if head.trim_end().strip_prefix("ref: refs/heads/") != Some(branch.as_str()) {
            return refused("it was not on the same branch");
        }
        if self.of_git.join("modules").exists() {
            return refused("it has the clones of its submodules");
        }
        if self.of_git.join("index").exists() {
            let output = Command::new("git")
                .arg("--git-dir")
                .arg(&self.of_git)
                .args([
                    "diff",
                    "--cached",
                    "--quiet",
                    "--ignore-submodules=none",
                    "HEAD",
                ])
                .output()?;
            if output.status.code() == Some(1) {
                return refused("changes are staged in it");
            }
            succeeded(output)?;
        }
        self.clear(clone)
    }

    /// Has git forget it, whatever it has of it.
    pub(crate) fn clear(self, clone: &Path) -> Result<()> {
        let target = as_text(&self.path)?;
        run_git_at(clone, &["worktree", "remove", "--force", "--force", target])
            .map(|_| ())
            .map_err(as_io)
    }
}

/// What was `read`, or none when nothing is there.
fn if_there<T>(read: Result<T>) -> Result<Option<T>> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(error) if [ErrorKind::NotFound, ErrorKind::NotADirectory].contains(&error.kind()) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// `path` with no symbolic link in the part of it that is there.
pub(crate) fn real(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => real(parent).join(name),
            _ => path.into(),
        })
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

impl Drop for AtWork {
    /// Lets go for every process that has the lock too: one that this daemon starts for something else has it for a
    /// moment, until it runs its program. A daemon that is killed does not come here, and its git keeps the lock.
    fn drop(&mut self) {
        if let Err(error) = self.lock.unlock() {
            tracing::debug!(%error, "the hold on a clone goes with its last process");
        }
    }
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

pub(crate) fn succeeded(output: std::process::Output) -> Result<Vec<u8>> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let reason = String::from_utf8_lossy(&output.stderr);
        Err(Error::other(reason.trim().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_is_free_once_the_work_is_done_whatever_process_still_has_its_lock() {
        let clone = tempfile::tempdir().expect("a temporary directory");
        let at_work = AtWork::begin(clone.path()).expect("held");
        let mut command = Command::new("sleep");
        command.arg("60");
        hold_in(&at_work.lock, &mut command).expect("the lock is shared");
        let mut other = command.spawn().expect("it runs");

        let meanwhile = AtWork::alone(clone.path());
        drop(at_work);
        let then = AtWork::alone(clone.path());
        other.kill().expect("killed");
        other.wait().expect("it ended");

        assert!(meanwhile.is_err());
        assert!(then.is_ok(), "{then:?}");
    }
}
