//! Keeps the files of the archive from everyone but me: they hold the key of the tokens.
//!
//! Turso and a copy make a file with the rights that the process gives by default, so each is made here first.
//! No directory is touched: one may be shared on purpose, or be somebody else's.

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use crate::migration::{LOG, next_to};

/// The rights of everyone but the owner.
const OTHERS: u32 = 0o077;

/// Makes `database` and its log, empty, where they are not there, for the one who opens it next.
/// One that is there is not opened: closing it again would drop the lock of turso.
pub(crate) fn make(database: &Path) -> io::Result<()> {
    for suffix in ["", LOG] {
        let made = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(next_to(database, suffix));
        match made {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            Ok(_) | Err(_) => {}
        }
    }
    Ok(())
}

/// Takes the rights of others away from `database`, its log, and whatever else is next to it under its name.
///
/// # Errors
///
/// When that fails for the database or its log, in which the key is written. Of another file only the log says it.
pub(crate) fn tighten(database: &Path) -> io::Result<()> {
    for suffix in ["", LOG] {
        take_from_others(&next_to(database, suffix))?;
    }
    if let (Some(directory), Some(name)) = (database.parent(), database.file_name()) {
        let beside = format!("{}-", name.to_string_lossy());
        tighten_in(directory, |file| file.starts_with(&beside));
    }
    Ok(())
}

/// Takes the rights of others away from the files in `directory` whose names are `ours`. What cannot be changed is
/// logged.
pub(crate) fn tighten_in(directory: &Path, ours: impl Fn(&str) -> bool) {
    // Where there is no such directory, or none that can be read, there is nothing to tighten.
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    for entry in entries {
        if !entry.file_name().to_str().is_some_and(&ours) {
            continue;
        }
        let file = entry.path();
        if let Err(error) = take_from_others(&file) {
            tracing::warn!(file = %file.display(), %error, "others may read a file of the archive");
        }
    }
}

/// Changes nothing about a file that is not there, or a directory.
fn take_from_others(file: &Path) -> io::Result<()> {
    let found = match fs::metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        found => found?,
    };
    let mode = found.permissions().mode();
    if !found.is_file() || mode & OTHERS == 0 {
        return Ok(());
    }
    fs::set_permissions(file, Permissions::from_mode(mode & !OTHERS))
}
