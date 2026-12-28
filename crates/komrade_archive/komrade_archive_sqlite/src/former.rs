//! Moves the database that a daemon kept before the archive had its name, `workspace.db`, to where the archive is.
//!
//! It is copied first, as every archive that is brought to a later version, so where no copy can be made nothing moves.
//!
//! A daemon of that time may still run, so the database is locked while it is moved, with the lock that turso takes on
//! an open database. It is not opened as one: that makes a log where there is none.
//! The lock goes when this process closes any other handle on the database, so nothing reads it while it is locked.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use turso::core::{self, IO, LimboError, OpenFlags, SyscallIO};

use crate::OpenArchiveError;
use crate::migration::{Before, LOG, has_a_log, next_to, sync_directory_of};
use crate::schema::Step;

/// Whether the database at `former` is still to be moved to `database`: it is there, and `database` is not.
/// What a move that was cut off after that left of `former` is removed.
pub(crate) fn is_to_be_moved(former: &Path, database: &Path) -> bool {
    match (former.exists(), database.exists()) {
        (true, false) => return true,
        (true, true) => tracing::warn!(
            former = %former.display(),
            database = %database.display(),
            "the archive is there, so the database of before it is left behind, and nothing reads it"
        ),
        (false, true) => remove_log_of_before(former, database),
        (false, false) => {}
    }
    false
}

/// Moves a log that is at `database` with no database aside, under a name that says so, and never over another one.
/// It may be the last of what somebody had, and it would be read into the archive that is made there.
///
/// # Errors
///
/// [`OpenArchiveError::NotMoved`], about the log.
pub(crate) fn set_aside_log_without_database(database: &Path) -> Result<(), OpenArchiveError> {
    if database.exists() || !has_a_log(database) {
        return Ok(());
    }
    let log = next_to(database, LOG);
    let mut aside = next_to(&log, ".without-database");
    let mut earlier = 1;
    while aside.exists() {
        earlier += 1;
        aside = next_to(&log, &format!(".without-database-{earlier}"));
    }
    fs::rename(&log, &aside)
        .and_then(|()| sync_directory_of(&aside))
        .map_err(|error| not_moved(&log, &aside, error.to_string()))?;
    tracing::warn!(
        log = %log.display(),
        aside = %aside.display(),
        "a log of the archive was there without its database, and was moved aside"
    );
    Ok(())
}

/// Copies the database at `former` to `backups` when `steps` are going to change it, and then moves it and its log to
/// `database`, where nothing is. It answers the archive as it is there, before this process opens it.
///
/// # Errors
///
/// [`OpenArchiveError::FormerInUse`], [`OpenArchiveError::NotMoved`], and the errors of [`Before::look`] and
/// [`Before::keep_copy`] about `former`. Each leaves `former` as it is, and where it is.
pub(crate) async fn copy_and_move<'a>(
    steps: &'a [Step],
    former: &'a Path,
    database: &'a Path,
    backups: &'a Path,
) -> Result<Before<'a>, OpenArchiveError> {
    // Copying reads the database, which would drop the lock, so it is only asked for here, and held further on.
    drop(lock(former, database)?);
    let mut before = Before::look(steps, former, backups).await?;
    let locked = lock(former, database)?;
    before.keep_copy()?;
    move_files(former, database).map_err(|error| not_moved(former, database, error.to_string()))?;
    let moved = before.moved_to(database);
    drop(locked);
    tracing::info!(
        former = %former.display(),
        database = %database.display(),
        "the database of before the archive was moved to it"
    );
    Ok(moved)
}

/// The log is copied, and then the database is renamed, in one step of the file system. Before that step `former` is
/// whole, also for the daemon that kept it, and after it `database` is. An error is one of before that step.
fn move_files(former: &Path, database: &Path) -> io::Result<()> {
    let log = next_to(database, LOG);
    let moved = copy_log(&next_to(former, LOG), &log)
        // The log is there for good before the database is, or a crash of the machine could leave it without one.
        .and_then(|()| sync_directory_of(database))
        .and_then(|()| fs::rename(former, database));
    if let Err(error) = moved {
        if let Err(error) = remove_if_there(&log) {
            tracing::warn!(log = %log.display(), %error, "a log that belongs to no database is left behind");
        }
        return Err(error);
    }
    remove_log_of_before(former, database);
    Ok(())
}

/// Copies the log at `from` to `to`. A log at `to` that no database has is replaced, and removed when there is none at
/// `from`: it would be read as if it belonged to the database that comes there.
fn copy_log(from: &Path, to: &Path) -> io::Result<()> {
    remove_if_there(to)?;
    if fs::metadata(from).is_ok_and(|log| log.len() > 0) {
        fs::copy(from, to)?;
        File::open(to)?.sync_all()?;
    }
    Ok(())
}

/// Removes the log that `former` had, now that `database` is there with a copy of it, once that is sure to last.
fn remove_log_of_before(former: &Path, database: &Path) {
    let log = next_to(former, LOG);
    if !log.exists() {
        return;
    }
    if let Err(error) = sync_directory_of(database).and_then(|()| remove_if_there(&log)) {
        tracing::warn!(log = %log.display(), %error, "the log of the database of before the archive is left behind");
    }
}

fn remove_if_there(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Takes the lock that turso has on a database that is open, until what this answers is dropped.
fn lock(former: &Path, database: &Path) -> Result<Arc<dyn core::File>, OpenArchiveError> {
    let locked = former
        .to_str()
        .ok_or_else(|| LimboError::InvalidArgument("its path is not UTF-8".to_owned()))
        // Without `Create`, so a file that is gone meanwhile is not made.
        .and_then(|path| SyscallIO::new()?.open_file(path, OpenFlags::None, false));
    locked.map_err(|error| {
        if is_held(&error) {
            return OpenArchiveError::FormerInUse {
                former: former.to_path_buf(),
                database: database.to_path_buf(),
            };
        }
        not_moved(former, database, error.to_string())
    })
}

/// Whether another process has the lock. Turso says only in words what kept it from locking a file.
fn is_held(error: &LimboError) -> bool {
    matches!(error, LimboError::LockingError(said) if said.ends_with("File is locked by another process"))
}

fn not_moved(former: &Path, database: &Path, reason: String) -> OpenArchiveError {
    OpenArchiveError::NotMoved {
        former: former.to_path_buf(),
        database: database.to_path_buf(),
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_that_the_system_has_none_left_of_is_not_held_by_another() {
        let error = LimboError::LockingError(
            "Failed locking file 'workspace.db', No locks available (os error 77)".to_owned(),
        );

        assert!(!is_held(&error));
    }
}
