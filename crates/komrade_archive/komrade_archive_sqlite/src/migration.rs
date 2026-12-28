//! Brings the database of an archive to the version that this build knows, and copies it first.
//!
//! The copy is made before the database is opened: the lock that turso has on an open database goes when this process
//! closes any other handle on that file, so nothing here reads the file once it is open.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use turso::transaction::TransactionBehavior;
use turso::{Builder, Connection, Database};

use crate::OpenArchiveError;
use crate::schema::{self, Step};

/// What SQLite adds to the name of a database for its log: what was written and is not in the database file yet.
const LOG: &str = "-wal";

/// What the file of an SQLite database begins with.
const MAGIC: &[u8] = b"SQLite format 3\0";
/// Where the version is in the file of a database, as four bytes, the highest first.
const VERSION_AT: usize = 60;

/// The path of the file that SQLite keeps next to `database` under its name with `suffix`.
pub(crate) fn next_to(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Keeps a copy of the archive at `database` in the directory `backups` when `steps` are going to change it, as
/// `archive-schema-<version>.db`: one file, with what was only in the log.
///
/// Nothing may have the database open. It is only read.
///
/// # Errors
///
/// [`OpenArchiveError::Newer`] when its version is past the last of `steps`, and [`OpenArchiveError::NotCopied`].
pub(crate) async fn copy_before(
    steps: &[Step],
    database: &Path,
    backups: &Path,
) -> Result<(), OpenArchiveError> {
    let not_copied = |reason: String| OpenArchiveError::NotCopied {
        database: database.to_path_buf(),
        backups: backups.to_path_buf(),
        reason,
    };
    let known = schema::newest(steps);
    match version_in_file(database).map_err(|error| not_copied(error.to_string()))? {
        Some(version) if version > known => return Err(newer(database, version, known)),
        Some(version) if version == known => return Ok(()),
        // The log may still hold a later version than the file.
        Some(_) | None => {}
    }
    if [database.to_path_buf(), next_to(database, LOG)]
        .iter()
        .all(|file| fs::metadata(file).map_or(true, |file| file.len() == 0))
    {
        return Ok(());
    }
    let staged = backups.join("archive.db.copying");
    let copied = match stage(database, backups, &staged).await {
        Ok(version) if version > known => Err(newer(database, version, known)),
        Ok(version) if version == known => Ok(None),
        Ok(version) => {
            let copy = backups.join(format!("archive-schema-{version}.db"));
            fs::rename(&staged, &copy)
                .and_then(|()| File::open(backups)?.sync_all())
                .map(|()| Some(copy))
                .map_err(|error| not_copied(error.to_string()))
        }
        Err(reason) => Err(not_copied(reason)),
    };
    // A copy that stays half made would take the room that the disk may lack.
    if let Err(error) = remove(&staged) {
        tracing::warn!(staged = %staged.display(), %error, "an unfinished copy of the archive is left behind");
    }
    if let Some(copy) = copied? {
        tracing::info!(
            database = %database.display(),
            copy = %copy.display(),
            "the archive was copied before its tables change"
        );
    }
    Ok(())
}

/// Makes `staged` one file with all that `database` and its log hold, and answers its version.
async fn stage(database: &Path, backups: &Path, staged: &Path) -> Result<i64, String> {
    fs::create_dir_all(backups).map_err(|error| error.to_string())?;
    remove(staged).map_err(|error| error.to_string())?;
    for suffix in ["", LOG] {
        match fs::copy(next_to(database, suffix), next_to(staged, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.to_string()),
            Ok(_) | Err(_) => {}
        }
    }
    let version = {
        let connection = connect(&open(staged).await?)?;
        empty_the_log(&connection).await?;
        version_of(&connection).await?
    };
    let log = next_to(staged, LOG);
    if fs::metadata(&log).is_ok_and(|log| log.len() > 0) {
        return Err("the log of the copy did not go into it".to_owned());
    }
    File::open(staged)
        .and_then(|staged| staged.sync_all())
        .map_err(|error| error.to_string())?;
    Ok(version)
}

/// Removes the database at `path` and its log, when they are there.
fn remove(path: &Path) -> std::io::Result<()> {
    for suffix in ["", LOG] {
        match fs::remove_file(next_to(path, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            Ok(()) | Err(_) => {}
        }
    }
    Ok(())
}

/// The version that the file at `database` says, without its log: none when the file is not there or is no database.
fn version_in_file(database: &Path) -> std::io::Result<Option<i64>> {
    let mut header = [0; VERSION_AT + 4];
    match File::open(database).and_then(|mut file| file.read_exact(&mut header)) {
        Ok(()) if header.starts_with(MAGIC) => {}
        Ok(()) => return Ok(None),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::UnexpectedEof) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    let [.., first, second, third, fourth] = header;
    Ok(Some(
        i32::from_be_bytes([first, second, third, fourth]).into(),
    ))
}

/// Takes each of `steps` that the archive at `database`, which `connection` has open, did not have yet.
///
/// # Errors
///
/// [`OpenArchiveError::Newer`] when its version is past the last of `steps`, before anything is written, and
/// [`OpenArchiveError::NotMigrated`] for the step that failed. The steps before that one stay.
pub(crate) async fn bring_up_to_date(
    connection: &mut Connection,
    steps: &[Step],
    database: &Path,
) -> Result<(), OpenArchiveError> {
    let found = version_of(connection)
        .await
        .map_err(|reason| OpenArchiveError::Unusable {
            database: database.to_path_buf(),
            reason,
        })?;
    let known = schema::newest(steps);
    if found > known {
        return Err(newer(database, found, known));
    }
    let mut version = found;
    for step in steps.iter().filter(|step| step.version > found) {
        take(connection, step)
            .await
            .map_err(|error| OpenArchiveError::NotMigrated {
                database: database.to_path_buf(),
                from: version,
                to: step.version,
                reason: error.to_string(),
            })?;
        version = step.version;
    }
    // With the version in the file itself, the next opening knows it without a copy.
    if version > found
        && let Err(reason) = empty_the_log(connection).await
    {
        tracing::warn!(database = %database.display(), %reason, "the log of the archive was not emptied");
    }
    Ok(())
}

/// Takes one step: its statements and its version are written together, or none of them.
async fn take(connection: &mut Connection, step: &Step) -> turso::Result<()> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await?;
    match write(&transaction, step).await {
        Ok(()) => transaction.commit().await,
        Err(error) => {
            if let Err(error) = transaction.rollback().await {
                tracing::warn!(%error, "a step of the archive was not rolled back");
            }
            Err(error)
        }
    }
}

async fn write(connection: &Connection, step: &Step) -> turso::Result<()> {
    for statement in step.statements {
        connection.execute(statement, ()).await?;
    }
    connection
        .pragma_update("user_version", step.version)
        .await?;
    Ok(())
}

pub(crate) async fn open(database: &Path) -> Result<Database, String> {
    let path = database.to_str().ok_or("its path is not UTF-8")?;
    Builder::new_local(path)
        .build()
        .await
        .map_err(|error| error.to_string())
}

pub(crate) fn connect(database: &Database) -> Result<Connection, String> {
    database.connect().map_err(|error| error.to_string())
}

/// The version that an open archive has, its log counted.
async fn version_of(connection: &Connection) -> Result<i64, String> {
    first(connection, "PRAGMA user_version").await
}

/// Writes all that is in the log into the database file, and empties the log.
async fn empty_the_log(connection: &Connection) -> Result<(), String> {
    match first(connection, "PRAGMA wal_checkpoint(TRUNCATE)").await? {
        0 => Ok(()),
        _ => Err("the log could not be written into the database".to_owned()),
    }
}

/// The first number that `query` answers.
async fn first(connection: &Connection, query: &str) -> Result<i64, String> {
    let read = async {
        let mut rows = connection.query(query, ()).await?;
        let mut number = None;
        while let Some(row) = rows.next().await? {
            if number.is_none() {
                number = Some(row.get::<i64>(0)?);
            }
        }
        Ok::<_, turso::Error>(number)
    };
    read.await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("`{query}` has no answer"))
}

fn newer(database: &Path, version: i64, known: i64) -> OpenArchiveError {
    OpenArchiveError::Newer {
        database: database.to_path_buf(),
        version,
        known,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const ONE: Step = Step {
        version: 1,
        statements: &["CREATE TABLE one (id INTEGER PRIMARY KEY)"],
    };
    const TWO: Step = Step {
        version: 2,
        statements: &[
            "CREATE TABLE two (id INTEGER PRIMARY KEY)",
            "INSERT INTO one (id) VALUES (2)",
        ],
    };
    /// It fails after its first two statements.
    const TWO_THAT_FAILS: Step = Step {
        version: 2,
        statements: &[
            "CREATE TABLE two (id INTEGER PRIMARY KEY)",
            "INSERT INTO one (id) VALUES (2)",
            "INSERT INTO no_such_table (id) VALUES (1)",
        ],
    };

    struct Files {
        _directory: TempDir,
        database: PathBuf,
        backups: PathBuf,
    }

    fn files() -> Files {
        let directory = tempfile::tempdir().expect("a temporary directory");
        Files {
            database: directory.path().join("archive.db"),
            backups: directory.path().join("backups"),
            _directory: directory,
        }
    }

    /// Opens the archive as a daemon that knows `steps` does.
    async fn migrate(files: &Files, steps: &[Step]) -> Result<(), OpenArchiveError> {
        copy_before(steps, &files.database, &files.backups).await?;
        let database = open(&files.database).await.expect("a database");
        let mut connection = connect(&database).expect("a connection");
        bring_up_to_date(&mut connection, steps, &files.database).await
    }

    /// The version of the database at `path`, and how many rows `one` has, with none for no such table.
    async fn state(path: &Path, table: &str) -> (i64, Option<i64>) {
        let connection = connect(&open(path).await.expect("a database")).expect("a connection");
        let version = version_of(&connection).await.expect("a version");
        let rows = first(&connection, &format!("SELECT count(*) FROM {table}")).await;
        (version, rows.ok())
    }

    #[tokio::test]
    async fn a_step_that_fails_leaves_nothing_and_the_next_opening_takes_it_again() {
        let files = files();
        let failed = migrate(&files, &[ONE, TWO_THAT_FAILS]).await;
        let one = state(&files.database, "one").await;
        let two = state(&files.database, "two").await;

        let again = migrate(&files, &[ONE, TWO]).await;

        assert!(
            matches!(
                &failed,
                Err(OpenArchiveError::NotMigrated { from: 1, to: 2, .. })
            ),
            "{failed:?}"
        );
        assert_eq!((one, two), ((1, Some(0)), (1, None)));
        assert_eq!(again, Ok(()));
        assert_eq!(state(&files.database, "one").await, (2, Some(1)));
        assert_eq!(state(&files.database, "two").await, (2, Some(0)));
    }

    #[tokio::test]
    async fn a_daemon_that_is_killed_within_a_step_leaves_the_version_before_it() {
        let files = files();
        migrate(&files, &[ONE]).await.expect("version 1");
        let killed = files.backups.with_file_name("killed.db");
        {
            let database = open(&files.database).await.expect("a database");
            let mut connection = connect(&database).expect("a connection");
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .expect("a transaction");
            write(&transaction, &TWO).await.expect("written");
            transaction.cacheflush().expect("in the log");
            for suffix in ["", LOG] {
                fs::copy(next_to(&files.database, suffix), next_to(&killed, suffix))
                    .expect("the files as a kill leaves them");
            }
        }

        assert_eq!(state(&killed, "one").await, (1, Some(0)));
        assert_eq!(state(&killed, "two").await, (1, None));
    }

    #[tokio::test]
    async fn the_copy_of_a_version_is_replaced_when_its_step_is_tried_again() {
        let files = files();
        migrate(&files, &[ONE]).await.expect("version 1");
        let copy = files.backups.join("archive-schema-1.db");
        for _ in 0..2 {
            assert!(migrate(&files, &[ONE, TWO_THAT_FAILS]).await.is_err());
        }

        let kept: Vec<PathBuf> = fs::read_dir(&files.backups)
            .expect("the copies")
            .map(|entry| entry.expect("a copy").path())
            .collect();

        assert_eq!(kept, std::slice::from_ref(&copy));
        assert_eq!(state(&copy, "one").await, (1, Some(0)));
    }
}
