//! Moves the database that a daemon kept before the archive had its name, `workspace.db`, to where the archive is.
//!
//! A daemon of that time may still run, so the database is locked first, with the lock that turso takes on an open
//! database. It is not opened as one: that makes a log where there is none, and the log may have been moved already.
//! The lock goes when this process closes any other handle on the database, so nothing here reads it.

use std::fs::{self, File};
use std::path::Path;
use std::sync::Arc;

use turso::core::{self, IO, LimboError, OpenFlags, SyscallIO};

use crate::OpenArchiveError;
use crate::migration::{LOG, next_to};

/// Moves the database at `former` and its log to `database`, unless `database` is there.
///
/// The log is copied, and then the database is renamed, in one step of the file system. Before that step `former` is
/// whole, also for the daemon that kept it, and after it `database` is. What a move that was cut off left is
/// overwritten or removed.
pub(crate) fn move_former(former: &Path, database: &Path) -> Result<(), OpenArchiveError> {
    let former_log = next_to(former, LOG);
    if !former.exists() {
        if database.exists() {
            remove_left_behind(&former_log);
        }
        return Ok(());
    }
    if database.exists() {
        tracing::warn!(
            former = %former.display(),
            database = %database.display(),
            "the archive is there, so the database of before it is left behind, and nothing reads it"
        );
        return Ok(());
    }
    let not_moved = |reason: String| OpenArchiveError::NotMoved {
        former: former.to_path_buf(),
        database: database.to_path_buf(),
        reason,
    };
    let locked = lock(former).map_err(|error| match error {
        LimboError::LockingError(_) => OpenArchiveError::FormerInUse {
            former: former.to_path_buf(),
            database: database.to_path_buf(),
        },
        error => not_moved(error.to_string()),
    })?;
    let log = next_to(database, LOG);
    // With no log here, one that is at `database` was moved there before the database could be.
    let has_log = fs::metadata(&former_log).is_ok_and(|file| file.len() > 0);
    let moved = if has_log {
        fs::copy(&former_log, &log).and_then(|_| File::open(&log)?.sync_all())
    } else {
        Ok(())
    }
    .and_then(|()| fs::rename(former, database));
    if let Err(error) = moved {
        if has_log {
            remove_left_behind(&log);
        }
        return Err(not_moved(error.to_string()));
    }
    remove_left_behind(&former_log);
    drop(locked);
    tracing::info!(
        former = %former.display(),
        database = %database.display(),
        "the database of before the archive was moved to it"
    );
    Ok(())
}

/// Takes the lock that turso has on a database that is open, until what this answers is dropped.
fn lock(database: &Path) -> core::Result<Arc<dyn core::File>> {
    let path = database
        .to_str()
        .ok_or_else(|| LimboError::InvalidArgument("its path is not UTF-8".to_owned()))?;
    // Without `Create`, so a file that is gone meanwhile is not made.
    SyscallIO::new()?.open_file(path, OpenFlags::None, false)
}

fn remove_left_behind(log: &Path) {
    match fs::remove_file(log) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(log = %log.display(), %error, "a log that belongs to no database is left behind");
        }
        Ok(()) | Err(_) => {}
    }
}
