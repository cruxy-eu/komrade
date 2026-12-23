//! The archive of a daemon in one database file.

use std::path::{Path, PathBuf};

use komrade_archive::ArchiveContext;
use komrade_fleet::FleetStores;
use komrade_review::ReviewStores;
use komrade_workspaces::WorkspaceStores;
use turso::Builder;

use crate::change_marks::{self, SqliteChangeMarksStore};
use crate::fleet_directory::{self, SqliteDirectoryStore};
use crate::known_pull_requests::{self, SqliteKnownPullRequestsStore};
use crate::workspaces::{self, SqliteWorkspaceStore};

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
    /// The database was opened, and the tables of the stores could not be made in it.
    #[error("the archive `{}` could not be laid out: {reason}", database.display())]
    NotLaidOut { database: PathBuf, reason: String },
}

/// The files that SQLite keeps next to a database, by what it adds to its name: the log of what was written
/// and is not in the database yet, and what the connections to it share.
const NEXT_TO_A_DATABASE: [&str; 2] = ["-wal", "-tshm"];

impl SqliteArchive {
    /// Opens the archive in the database file at `database`, as `archive.db` in komrade's data directory.
    ///
    /// A file that is not there is made, with its directory, and holds nothing.
    /// The tables of every store are made when they are not there, so a database of an earlier build opens.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError`] says which part failed. Nothing of the file is changed by an opening that fails.
    pub async fn open(database: impl AsRef<Path>) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        Self::open_made(database).await
    }

    /// Opens the archive at `database` as [`open`](Self::open) does, after moving the database that a daemon kept
    /// at `former` before the archive had its name, `workspace.db`, to `database`, with the files next to it.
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
    ) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        move_former(former.as_ref(), database)?;
        Self::open_made(database).await
    }

    async fn open_made(database: &Path) -> Result<Self, OpenArchiveError> {
        let unusable = |reason: String| OpenArchiveError::Unusable {
            database: database.to_path_buf(),
            reason,
        };
        let path = database
            .to_str()
            .ok_or_else(|| unusable("its path is not UTF-8".into()))?;
        let opened = Builder::new_local(path)
            .build()
            .await
            .map_err(|error| unusable(error.to_string()))?;
        let connection = opened
            .connect()
            .map_err(|error| unusable(error.to_string()))?;
        for schema in [
            known_pull_requests::SCHEMA,
            change_marks::SCHEMA,
            fleet_directory::SCHEMA,
            workspaces::SCHEMA,
            workspaces::FORGOTTEN_SCHEMA,
        ] {
            connection
                .execute(schema, ())
                .await
                .map_err(|error| OpenArchiveError::NotLaidOut {
                    database: database.to_path_buf(),
                    reason: error.to_string(),
                })?;
        }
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
    let next_to = |path: &Path, suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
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
