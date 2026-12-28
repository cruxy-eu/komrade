//! The archive of a daemon in one database file.

use std::path::{Path, PathBuf};

use komrade_archive::ArchiveContext;
use komrade_fleet::FleetStores;
use komrade_review::ReviewStores;
use komrade_workspaces::WorkspaceStores;

use crate::change_marks::SqliteChangeMarksStore;
use crate::fleet_directory::SqliteDirectoryStore;
use crate::known_pull_requests::SqliteKnownPullRequestsStore;
use crate::migration::{self, next_to};
use crate::schema;
use crate::workspaces::SqliteWorkspaceStore;

/// The archive of a daemon in one SQLite database: the stores of every feature, over one file.
///
/// It is an [`ArchiveContext`], so it has a store for everything a komrade keeps, and a feature takes it as
/// its own stores: review as [`ReviewStores`], the fleet as [`FleetStores`], workspaces as [`WorkspaceStores`].
/// The tables of one feature know nothing of another's: each store has its own, named after its feature.
///
/// One process has the file open at a time. A clone is the same archive.
#[derive(Clone)]
pub struct SqliteArchive {
    known_pull_requests: SqliteKnownPullRequestsStore,
    change_marks: SqliteChangeMarksStore,
    directory: SqliteDirectoryStore,
    workspaces: SqliteWorkspaceStore,
}

/// Why the database of an archive was not opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenArchiveError {
    /// The directory that the database is to be in is not there, and could not be made.
    #[error("the directory of the archive `{}` could not be made: {reason}", database.display())]
    NoDirectory { database: PathBuf, reason: String },
    /// The database of before the archive is there, and could not be moved to where the archive is.
    #[error("`{}` could not be moved to `{}`: {reason}", former.display(), database.display())]
    NotMoved {
        former: PathBuf,
        database: PathBuf,
        reason: String,
    },
    /// The file could not be opened as a database: it is no database, it is damaged, it cannot be read or written,
    /// or another process has it open.
    #[error("the archive `{}` could not be opened: {reason}", database.display())]
    Unusable { database: PathBuf, reason: String },
    /// A later komrade wrote the archive, and this one does not know its version. Nothing was written to it.
    #[error(
        "the archive `{}` has version {version}, and this komrade knows versions up to {known}: a newer komrade wrote \
         it, and it is left as it is",
        database.display()
    )]
    Newer {
        database: PathBuf,
        version: i64,
        known: i64,
    },
    /// The archive has an earlier version, and no copy of it could be kept, so it was not changed.
    #[error(
        "the archive `{}` is left as it is, because it could not be copied to `{}` before its tables change: {reason}",
        database.display(),
        backups.display()
    )]
    NotCopied {
        database: PathBuf,
        backups: PathBuf,
        reason: String,
    },
    /// The archive could not be brought from one version to the next. It still has the version `from`, whole.
    #[error("the archive `{}` could not be brought from version {from} to {to}: {reason}", database.display())]
    NotMigrated {
        database: PathBuf,
        from: i64,
        to: i64,
        reason: String,
    },
}

/// The files that SQLite keeps next to a database, by what it adds to its name: the log of what was written
/// and is not in the database yet, and what the connections to it share.
const NEXT_TO_A_DATABASE: [&str; 2] = ["-wal", "-tshm"];

impl SqliteArchive {
    /// Opens the archive in the database file at `database`, as `archive.db` in komrade's data directory, and keeps
    /// its copies in the directory `backups` next to it.
    ///
    /// A file that is not there is made, with its directory, and holds nothing.
    /// An archive of an earlier version is brought to the version of this build in steps, each whole or not at all.
    /// Before that it is copied to `archive-schema-<version>.db` in `backups`: one file, which holds all of it. There
    /// is one copy for each version that an archive was brought from, and none is ever removed.
    ///
    /// To put one back, stop the daemon, remove the database *and the `-wal` next to it*, and copy the file to where
    /// the database was: a log that stays is read as if it belonged to the copy.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError`] says which part failed. The archive has the version it had, or that of the last step
    /// that was taken whole.
    pub async fn open(database: impl AsRef<Path>) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        Self::open_made(database, &database.with_file_name("backups")).await
    }

    /// Opens the archive at `database` as [`open`](Self::open) does, with its copies in `backups`, after moving the
    /// database that a daemon kept at `former` before the archive had its name, `workspace.db`, to `database`, with
    /// the files next to it.
    ///
    /// It moves the database once: when `former` is there and `database` is not.
    /// The database file itself is moved last, so a move that was cut off is finished by the next opening.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::NotMoved`] when a file could not be moved, and the errors of [`open`](Self::open).
    pub async fn open_moving(
        database: impl AsRef<Path>,
        former: impl AsRef<Path>,
        backups: impl AsRef<Path>,
    ) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        move_former(former.as_ref(), database)?;
        Self::open_made(database, backups.as_ref()).await
    }

    async fn open_made(database: &Path, backups: &Path) -> Result<Self, OpenArchiveError> {
        let unusable = |reason| OpenArchiveError::Unusable {
            database: database.to_path_buf(),
            reason,
        };
        migration::copy_before(schema::STEPS, database, backups).await?;
        let opened = migration::open(database).await.map_err(unusable)?;
        let mut connection = migration::connect(&opened).map_err(unusable)?;
        migration::bring_up_to_date(&mut connection, schema::STEPS, database).await?;
        Ok(Self {
            known_pull_requests: SqliteKnownPullRequestsStore::new(opened.clone()),
            change_marks: SqliteChangeMarksStore::new(opened.clone()),
            directory: SqliteDirectoryStore::new(opened.clone()),
            workspaces: SqliteWorkspaceStore::new(opened),
        })
    }
}

fn make_directory(database: &Path) -> Result<(), OpenArchiveError> {
    let Some(directory) = database.parent() else {
        return Ok(());
    };
    std::fs::create_dir_all(directory).map_err(|error| OpenArchiveError::NoDirectory {
        database: database.to_path_buf(),
        reason: error.to_string(),
    })
}

/// Moves the database at `former` and the files next to it to `database`, unless `database` is there.
fn move_former(former: &Path, database: &Path) -> Result<(), OpenArchiveError> {
    if !former.exists() {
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
    let moves = NEXT_TO_A_DATABASE
        .iter()
        .map(|suffix| (next_to(former, suffix), next_to(database, suffix)))
        .filter(|(from, _)| from.exists())
        .chain([(former.to_path_buf(), database.to_path_buf())]);
    for (from, to) in moves {
        std::fs::rename(&from, &to).map_err(|error| OpenArchiveError::NotMoved {
            former: from.clone(),
            database: to.clone(),
            reason: error.to_string(),
        })?;
    }
    tracing::info!(
        former = %former.display(),
        database = %database.display(),
        "the database of before the archive was moved to it"
    );
    Ok(())
}

impl ReviewStores for SqliteArchive {
    type KnownPullRequestsStore = SqliteKnownPullRequestsStore;
    type ChangeMarksStore = SqliteChangeMarksStore;

    fn known_pull_requests(&self) -> &SqliteKnownPullRequestsStore {
        &self.known_pull_requests
    }

    fn change_marks(&self) -> &SqliteChangeMarksStore {
        &self.change_marks
    }
}

impl FleetStores for SqliteArchive {
    type DirectoryStore = SqliteDirectoryStore;

    fn directory(&self) -> &SqliteDirectoryStore {
        &self.directory
    }
}

impl WorkspaceStores for SqliteArchive {
    type WorkspaceStore = SqliteWorkspaceStore;

    fn workspaces(&self) -> &SqliteWorkspaceStore {
        &self.workspaces
    }
}

impl ArchiveContext for SqliteArchive {}
