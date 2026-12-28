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
/// logged. A link is left with what it leads to, which is no file of the archive.
pub(crate) fn tighten_in(directory: &Path, ours: impl Fn(&str) -> bool) {
    // Where there is no such directory, or none that can be read, there is nothing to tighten.
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    for entry in entries {
        if !entry.file_name().to_str().is_some_and(&ours) {
            continue;
        }
        // Does not follow a link, unlike `fs::metadata`.
        if entry.file_type().is_ok_and(|found| found.is_symlink()) {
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

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn mode(file: &Path) -> u32 {
        fs::metadata(file).unwrap().permissions().mode() & 0o777
    }

    fn open_to_others(file: &Path) {
        fs::write(file, "text").unwrap();
        fs::set_permissions(file, Permissions::from_mode(0o644)).unwrap();
    }

    #[test]
    fn a_database_that_is_a_link_is_tightened_where_it_is() {
        let (data, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (database, real) = (data.path().join("archive.db"), disk.path().join("real.db"));
        open_to_others(&real);
        symlink(&real, &database).unwrap();

        tighten(&database).unwrap();

        assert_eq!(mode(&real), 0o600);
    }

    #[test]
    fn a_link_under_a_name_of_the_archive_leaves_what_it_leads_to() {
        let (data, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (database, theirs) = (
            data.path().join("archive.db"),
            elsewhere.path().join("theirs"),
        );
        let ours = data.path().join("archive.db-aside");
        for file in [&database, &theirs, &ours] {
            open_to_others(file);
        }
        symlink(&theirs, data.path().join("archive.db-linked")).unwrap();

        tighten(&database).unwrap();

        assert_eq!(mode(&theirs), 0o644);
        assert_eq!(mode(&ours), 0o600);
    }

    /// Nobody may change the rights of a file of a process, not even root.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_database_whose_rights_cannot_be_changed_is_an_error() {
        let data = tempfile::tempdir().unwrap();
        let database = data.path().join("archive.db");
        symlink("/proc/self/status", &database).unwrap();

        let refused = tighten(&database).unwrap_err();

        assert_eq!(refused.kind(), ErrorKind::PermissionDenied);
    }
}
