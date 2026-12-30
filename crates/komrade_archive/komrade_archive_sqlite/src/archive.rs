//! The archive of a daemon in one database file.

use std::path::{Path, PathBuf};

use komrade_archive::ArchiveContext;
use komrade_fleet::FleetStores;
use komrade_journal::JournalStores;
use komrade_questions::QuestionStores;
use komrade_review::ReviewStores;
use komrade_session::SessionStores;
use komrade_walkie_talkie::MailStores;
use komrade_workspaces::WorkspaceStores;
use turso::Database;

use crate::change_marks::SqliteChangeMarksStore;
use crate::connection::SharedDatabase;
use crate::diffs::SqliteDiffStore;
use crate::fleet_directory::SqliteDirectoryStore;
use crate::former;
use crate::former_files::{FormerFiles, NoFormerFiles};
use crate::journal::SqliteJournalStore;
use crate::known_content::SqliteKnownContentStore;
use crate::known_pull_requests::SqliteKnownPullRequestsStore;
use crate::layouts::SqliteLayoutStore;
use crate::mail::SqliteMailStore;
use crate::migration::Before;
use crate::polling::SqlitePollingStore;
use crate::questions::SqliteQuestionStore;
use crate::review_logs::SqliteReviewStore;
use crate::schema;
use crate::sessions::SqliteSessionStore;
use crate::token_key::SqliteTokenKeyStore;
use crate::workspaces::SqliteWorkspaceStore;

/// The archive of a daemon in one SQLite database: the stores of every feature, over one file.
///
/// It is an [`ArchiveContext`], so it has a store for everything a komrade keeps, and a feature takes it as
/// its own stores: review as [`ReviewStores`], the fleet as [`FleetStores`], workspaces as [`WorkspaceStores`], the
/// sessions as [`SessionStores`], the Walkie Talkie as [`MailStores`], the journal as [`JournalStores`], and the questions
/// as [`QuestionStores`].
/// The tables of one feature know nothing of another's: each store has its own, named after its feature.
///
/// One process has the file open at a time. A clone is the same archive.
#[derive(Clone)]
pub struct SqliteArchive {
    known_pull_requests: SqliteKnownPullRequestsStore,
    known_content: SqliteKnownContentStore,
    change_marks: SqliteChangeMarksStore,
    review_logs: SqliteReviewStore,
    kept_diffs: SqliteDiffStore,
    directory: SqliteDirectoryStore,
    polling: SqlitePollingStore,
    workspaces: SqliteWorkspaceStore,
    layouts: SqliteLayoutStore,
    sessions: SqliteSessionStore,
    token_key: SqliteTokenKeyStore,
    mail: SqliteMailStore,
    journal: SqliteJournalStore,
    questions: SqliteQuestionStore,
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
    /// The database of before the archive is there, and another process has it open: an older daemon still runs.
    /// Nothing was moved or changed.
    #[error(
        "`{}` was not moved to `{}`, because another process has it open",
        former.display(),
        database.display()
    )]
    FormerInUse { former: PathBuf, database: PathBuf },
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
    /// The archive has an earlier version, and no sound copy of it could be kept, so it was not changed. A copy that was
    /// kept before is still there.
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
    /// The archive has no sessions yet, and those that were kept elsewhere before could not be read, so it was not
    /// changed.
    #[error(
        "the archive `{}` is left as it is, because the sessions that it is to take over could not be read: {reason}",
        database.display()
    )]
    SessionsNotRead { database: PathBuf, reason: String },
    /// The archive could not be brought from one version to the next. It still has the version `from`, whole.
    #[error("the archive `{}` could not be brought from version {from} to {to}: {reason}", database.display())]
    NotMigrated {
        database: PathBuf,
        from: i64,
        to: i64,
        reason: String,
    },
}

impl SqliteArchive {
    /// Opens the archive in the database file at `database`, as `archive.db` in komrade's data directory, and keeps
    /// its copies in the directory `backups` next to it.
    ///
    /// A file that is not there is made, with its directory, and holds nothing. A log that is there without its
    /// database is moved aside first, to its name with `.without-database`, and never removed.
    /// An archive of an earlier version is brought to the version of this build in steps, each whole or not at all.
    /// Before that it is copied to `archive-schema-<version>.db` in `backups`: one file, which holds all of it. There
    /// is one copy for each version that an archive was brought from, and none is ever removed. A step that is tried
    /// again replaces the copy of its version, but only with one that passes the integrity check of the database.
    ///
    /// The database, its log and the copies are for the user who runs this alone, also those that others could read
    /// before. The rights of a directory stay as they are.
    ///
    /// To put one back, stop the daemon, move the database away *with the `-wal` next to it*, and copy the file to
    /// where the database was: a log that stays is read as if it belonged to the copy.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError`] says which part failed. The archive has the version it had, or that of the last step
    /// that was taken whole.
    pub async fn open(database: impl AsRef<Path>) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        former::set_aside_log_without_database(database)?;
        let backups = database.with_file_name("backups");
        let before = Before::look(schema::STEPS, database, &backups).await?;
        Ok(Self::over(before.open(NoFormerFiles).await?))
    }

    /// Opens the archive at `database` as [`open`](Self::open) does, with its copies in `backups`, after moving the
    /// database that a daemon kept at `former` before the archive had its name, `workspace.db`, to `database`, with
    /// the files next to it, and takes over what `former_files` reads, which was kept elsewhere before the archive had
    /// it: the sessions, and what the daemon was last told to poll.
    ///
    /// Each is taken over once, whole or not at all: with the step that gives the archive its table.
    ///
    /// It moves the database once: when `former` is there and `database` is not.
    /// It is copied to `backups` first, so where no copy can be made, nothing is moved.
    /// It is locked while it is moved, and the database file itself is moved last: until then `former` is whole, and a
    /// move that was cut off is made again or finished by the next opening.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::FormerInUse`] when another process has `former` open, [`OpenArchiveError::NotMoved`] when a
    /// file could not be moved, [`OpenArchiveError::SessionsNotRead`] when `former_files` fails, and the errors
    /// of [`open`](Self::open).
    pub async fn open_moving(
        database: impl AsRef<Path>,
        former: impl AsRef<Path>,
        backups: impl AsRef<Path>,
        former_files: impl FormerFiles,
    ) -> Result<Self, OpenArchiveError> {
        let database = database.as_ref();
        make_directory(database)?;
        let (former, backups) = (former.as_ref(), backups.as_ref());
        let before = if former::is_to_be_moved(former, database)? {
            former::copy_and_move(schema::STEPS, former, database, backups).await?
        } else {
            Before::look(schema::STEPS, database, backups).await?
        };
        Ok(Self::over(before.open(former_files).await?))
    }

    fn over(opened: Database) -> Self {
        let opened = SharedDatabase::new(opened);
        Self {
            known_pull_requests: SqliteKnownPullRequestsStore::new(opened.clone()),
            known_content: SqliteKnownContentStore::new(opened.clone()),
            change_marks: SqliteChangeMarksStore::new(opened.clone()),
            review_logs: SqliteReviewStore::new(opened.clone()),
            kept_diffs: SqliteDiffStore::new(opened.clone()),
            directory: SqliteDirectoryStore::new(opened.clone()),
            polling: SqlitePollingStore::new(opened.clone()),
            workspaces: SqliteWorkspaceStore::new(opened.clone()),
            layouts: SqliteLayoutStore::new(opened.clone()),
            sessions: SqliteSessionStore::new(opened.clone()),
            token_key: SqliteTokenKeyStore::new(opened.clone()),
            mail: SqliteMailStore::new(opened.clone()),
            journal: SqliteJournalStore::new(opened.clone()),
            questions: SqliteQuestionStore::new(opened),
        }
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

impl ReviewStores for SqliteArchive {
    type KnownPullRequestsStore = SqliteKnownPullRequestsStore;
    type KnownContentStore = SqliteKnownContentStore;
    type ChangeMarksStore = SqliteChangeMarksStore;
    type ReviewStore = SqliteReviewStore;
    type DiffStore = SqliteDiffStore;

    fn known_pull_requests(&self) -> &SqliteKnownPullRequestsStore {
        &self.known_pull_requests
    }

    fn known_content(&self) -> &SqliteKnownContentStore {
        &self.known_content
    }

    fn change_marks(&self) -> &SqliteChangeMarksStore {
        &self.change_marks
    }

    fn review_logs(&self) -> &SqliteReviewStore {
        &self.review_logs
    }

    fn kept_diffs(&self) -> &SqliteDiffStore {
        &self.kept_diffs
    }
}

impl FleetStores for SqliteArchive {
    type DirectoryStore = SqliteDirectoryStore;
    type PollingStore = SqlitePollingStore;

    fn directory(&self) -> &SqliteDirectoryStore {
        &self.directory
    }

    fn polling(&self) -> &SqlitePollingStore {
        &self.polling
    }
}

impl WorkspaceStores for SqliteArchive {
    type WorkspaceStore = SqliteWorkspaceStore;
    type LayoutStore = SqliteLayoutStore;

    fn workspaces(&self) -> &SqliteWorkspaceStore {
        &self.workspaces
    }

    fn layouts(&self) -> &SqliteLayoutStore {
        &self.layouts
    }
}

impl SessionStores for SqliteArchive {
    type SessionStore = SqliteSessionStore;
    type TokenKeyStore = SqliteTokenKeyStore;

    fn sessions(&self) -> &SqliteSessionStore {
        &self.sessions
    }

    fn token_key(&self) -> &SqliteTokenKeyStore {
        &self.token_key
    }
}

impl MailStores for SqliteArchive {
    type MailStore = SqliteMailStore;

    fn mail(&self) -> &SqliteMailStore {
        &self.mail
    }
}

impl JournalStores for SqliteArchive {
    type JournalStore = SqliteJournalStore;

    fn journal(&self) -> &SqliteJournalStore {
        &self.journal
    }
}

impl QuestionStores for SqliteArchive {
    type QuestionStore = SqliteQuestionStore;

    fn questions(&self) -> &SqliteQuestionStore {
        &self.questions
    }
}

impl ArchiveContext for SqliteArchive {}
