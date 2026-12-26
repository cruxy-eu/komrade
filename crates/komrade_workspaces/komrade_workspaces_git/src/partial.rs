//! Where a clone is while it is made, and while it is removed: a hidden directory of its own, next to the place of the
//! clone.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use rustix::io::{FdFlags, fcntl_setfd};
use tokio::process::Command;

/// What the name of such a directory has between the name of its clone and what makes it unique.
const MARK: &str = ".cloning-";

/// The file in it that is locked for as long as anything works on the clone. It also tells that the directory is
/// komrade's.
const LOCK: &str = "komrade.lock";

/// The directory of one clone that is being made or removed. No other try has it, also not one of a daemon that crashed.
#[derive(Debug)]
pub(crate) struct Partial {
    directory: PathBuf,
    lock: File,
}

impl Partial {
    /// One for the clone at `path`, or that goes there. What was left next to that by clones whose making or removal was
    /// broken off is removed.
    pub(crate) fn make(path: &Path) -> Result<Self> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            let reason = format!("`{}` names no directory", path.display());
            return Err(Error::new(ErrorKind::InvalidInput, reason));
        };
        fs::create_dir_all(parent)?;
        remove_leftovers(parent);
        let mut prefix = OsString::from(".");
        prefix.push(name);
        prefix.push(MARK);
        let directory = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(parent)?;
        // It has its name only once it is locked, so the cleanup of another clone never takes it first.
        let unnamed = directory.path().join("lock");
        let lock = File::create_new(&unnamed)?;
        lock.try_lock()?;
        fs::rename(unnamed, directory.path().join(LOCK))?;
        Ok(Self {
            directory: directory.keep(),
            lock,
        })
    }

    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    /// Where the clone is meanwhile, and where nothing is yet.
    pub(crate) fn clone_path(&self) -> PathBuf {
        self.directory.join("clone")
    }

    /// Has the process of `command` hold the lock too, with all that it starts, so that the directory is in use for
    /// as long as one of them runs, also when this daemon is gone.
    pub(crate) fn hold_in(&self, command: &mut Command) -> Result<()> {
        hold_in(&self.lock, command.as_std_mut())
    }

    /// Removes the directory, with what is still in it.
    pub(crate) fn remove(self) -> Result<()> {
        remove(&self.directory)
    }
}

/// Has the process of `command` hold `lock` too, with all that it starts.
pub(crate) fn hold_in(lock: &File, command: &mut std::process::Command) -> Result<()> {
    let lock = lock.try_clone()?;
    let keep_open = move || fcntl_setfd(&lock, FdFlags::empty()).map_err(Into::into);
    // SAFETY: between the fork and the exec only what is safe in a signal handler may run, and this is one system
    // call, which allocates nothing and takes no lock of this process.
    unsafe {
        command.pre_exec(keep_open);
    }
    Ok(())
}

/// Removes what clones that were broken off left in `parent`: each directory of komrade's that nothing works on.
fn remove_leftovers(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // The type is the entry's own, so a link to a directory is none.
        let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !is_directory || !name.starts_with('.') || !name.contains(MARK) {
            continue;
        }
        let directory = entry.path();
        // It is held until the directory is gone.
        let Some(_lock) = lock_of_none(&directory) else {
            continue;
        };
        if let Err(error) = remove(&directory) {
            tracing::warn!(%error, path = %directory.display(), "what is left of a clone could not be removed");
        }
    }
}

/// The lock of `directory`, when it is one of komrade's and nobody holds it.
fn lock_of_none(directory: &Path) -> Option<File> {
    let path = directory.join(LOCK);
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let lock = OpenOptions::new().write(true).open(path).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

/// Removes `directory`, and its lock last: without that, nobody would know it as komrade's again.
fn remove(directory: &Path) -> Result<()> {
    match fs::remove_dir_all(directory.join("clone")) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::remove_dir_all(directory)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use backon::{BlockingRetryable, ConstantBuilder};

    use super::*;

    #[test]
    fn only_what_nothing_works_on_and_is_komrades_is_removed() {
        let factory = tempfile::tempdir().expect("a temporary directory");
        let docs = factory.path().join("docs");
        let left = Partial::make(&docs).expect("a directory");
        let in_use = Partial::make(&docs).expect("another one");
        let of_the_user = factory.path().join(".docs.cloning-notes");
        fs::create_dir_all(left.clone_path().join("half")).expect("a directory");
        fs::create_dir_all(&of_the_user).expect("a directory");
        let leftover = left.directory().to_owned();
        // A process that another test starts at this moment holds a copy of the lock until it runs its program.
        left.lock.unlock().expect("nothing works on it");
        drop(left);

        remove_leftovers(factory.path());

        assert!(!leftover.exists());
        assert!(in_use.directory().exists());
        assert!(of_the_user.exists());
    }

    #[test]
    fn clones_that_begin_at_once_do_not_take_each_others_lock() {
        let factory = tempfile::tempdir().expect("a temporary directory");
        let docs = factory.path().join("docs");

        let made: Vec<Result<Partial>> = std::thread::scope(|scope| {
            let begun: Vec<_> = (0..16)
                .map(|_| scope.spawn(|| Partial::make(&docs)))
                .collect();
            let ended = begun.into_iter().map(|begun| begun.join());
            ended.map(|made| made.expect("no panic")).collect()
        });

        for partial in made {
            let partial = partial.expect("a directory");
            assert!(partial.directory().exists());
        }
    }

    #[tokio::test]
    async fn what_a_process_still_works_on_stays_when_its_daemon_is_gone() {
        let factory = tempfile::tempdir().expect("a temporary directory");
        let partial = Partial::make(&factory.path().join("docs")).expect("a directory");
        let directory = partial.directory().to_owned();
        let mut command = Command::new("sleep");
        command.arg("60").kill_on_drop(true);
        partial.hold_in(&mut command).expect("the lock is shared");
        let mut orphan = command.spawn().expect("it starts");
        drop((partial, command));

        remove_leftovers(factory.path());
        let while_it_runs = directory.exists();
        orphan.kill().await.expect("it ends");
        // A process that another test started before the lock was dropped here has a copy of it too, until it runs its
        // program. Unlocking would take the lock from the orphan as well, so the cleanup is tried until that one let go.
        let cleaned_up = || {
            remove_leftovers(factory.path());
            if directory.exists() {
                Err("it is still there")
            } else {
                Ok(())
            }
        };
        let until_let_go = ConstantBuilder::new()
            .with_delay(Duration::from_millis(10))
            .with_max_times(500);

        assert!(while_it_runs);
        assert_eq!(cleaned_up.retry(until_let_go).call(), Ok(()));
    }
}
