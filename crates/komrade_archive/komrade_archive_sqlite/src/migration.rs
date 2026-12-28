//! Brings the database of an archive to the version that this build knows, and copies it first.
//!
//! The copy is made before the database is opened: the lock that turso has on an open database goes when this process
//! closes any other handle on that file, so nothing here reads the file once it is open.
//! Another daemon may write to it until then, so the copy counts only once the database is locked and its files are as
//! they were before they were copied.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use turso::transaction::TransactionBehavior;
use turso::{Builder, Connection, Database};

use crate::OpenArchiveError;
use crate::schema::{self, Step};

/// What SQLite adds to the name of a database for its log: what was written and is not in the database file yet.
pub(crate) const LOG: &str = "-wal";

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

/// An archive as it is before this process opens it.
pub(crate) struct Before<'a> {
    steps: &'a [Step],
    database: &'a Path,
    backups: &'a Path,
    files: Files,
    found: Found,
}

/// What `steps` have to do for an archive.
enum Found {
    /// There is no archive yet, or an empty file.
    Nothing,
    UpToDate,
    /// It has an earlier version, and this is a copy of it.
    Earlier(Staged),
}

/// How the database file and its log were last written: how long each is, and when that was. Empty is as good as gone.
///
/// It is told without opening them, so it can be asked while the database is open and locked.
#[derive(PartialEq, Eq)]
struct Files([Option<(u64, SystemTime)>; 2]);

impl Files {
    fn of(database: &Path) -> Self {
        Self(["", LOG].map(|suffix| {
            let file = fs::metadata(next_to(database, suffix)).ok()?;
            (file.len() > 0).then_some((file.len(), file.modified().ok()?))
        }))
    }
}

/// A copy of an archive under a name of its own, which is removed unless it is kept.
struct Staged {
    path: PathBuf,
    version: i64,
}

impl Staged {
    /// Makes the copy the one of its version, in place of an earlier one.
    fn keep(self, backups: &Path) -> std::io::Result<PathBuf> {
        let copy = backups.join(format!("archive-schema-{}.db", self.version));
        fs::rename(&self.path, &copy)?;
        File::open(backups)?.sync_all()?;
        Ok(copy)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // A copy that nobody needs would take the room that the disk may lack.
        if let Err(error) = remove(&self.path) {
            tracing::warn!(staged = %self.path.display(), %error, "an unfinished copy of the archive is left behind");
        }
    }
}

impl<'a> Before<'a> {
    /// Looks at the archive at `database`, and copies it to a file in `backups` when `steps` are going to change it:
    /// one file, with what was only in the log. The archive is only read.
    ///
    /// This process may not have the database open. Another one may: [`open`](Self::open) finds out.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::Newer`] when its version is past the last of `steps`, and [`OpenArchiveError::NotCopied`],
    /// also when the copy does not pass the integrity check of the database.
    pub(crate) async fn look(
        steps: &'a [Step],
        database: &'a Path,
        backups: &'a Path,
    ) -> Result<Self, OpenArchiveError> {
        let known = schema::newest(steps);
        let mut before = Self {
            steps,
            database,
            backups,
            files: Files::of(database),
            found: Found::Nothing,
        };
        if before.files == Files([None, None]) {
            return Ok(before);
        }
        let in_file =
            version_in_file(database).map_err(|error| before.not_copied(error.to_string()))?;
        before.found = match in_file {
            Some(version) if version > known => return Err(newer(database, version, known)),
            Some(version) if version == known => Found::UpToDate,
            // The log may still hold a later version than the file.
            Some(_) | None => {
                let staged = stage(database, backups)
                    .await
                    .map_err(|reason| before.not_copied(reason))?;
                match staged.version {
                    version if version > known => return Err(newer(database, version, known)),
                    version if version == known => Found::UpToDate,
                    _ => Found::Earlier(staged),
                }
            }
        };
        Ok(before)
    }

    /// Opens the archive, which locks it, and takes each step that it did not have yet.
    /// Only now is a copy kept, as `archive-schema-<version>.db`: while the archive is locked, and when nothing was
    /// written to it since it was copied.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::Unusable`], also when another process has it open, [`OpenArchiveError::Newer`],
    /// [`OpenArchiveError::NotCopied`] and [`OpenArchiveError::NotMigrated`]. The first three leave the archive and
    /// an earlier copy as they are.
    pub(crate) async fn open(mut self) -> Result<Database, OpenArchiveError> {
        let unusable = |reason| OpenArchiveError::Unusable {
            database: self.database.to_path_buf(),
            reason,
        };
        let opened = open(self.database).await.map_err(unusable)?;
        let mut connection = connect(&opened).map_err(unusable)?;
        let version = version_of(&connection).await.map_err(unusable)?;
        let known = schema::newest(self.steps);
        if version > known {
            return Err(newer(self.database, version, known));
        }
        if version == known {
            return Ok(opened);
        }
        let found = std::mem::replace(&mut self.found, Found::UpToDate);
        if matches!(found, Found::UpToDate) || Files::of(self.database) != self.files {
            return Err(
                self.not_copied("another process wrote to it while it was copied".to_owned())
            );
        }
        if let Found::Earlier(staged) = found {
            let copy = staged
                .keep(self.backups)
                .map_err(|error| self.not_copied(error.to_string()))?;
            tracing::info!(
                database = %self.database.display(),
                copy = %copy.display(),
                "the archive was copied before its tables change"
            );
        }
        bring_up_to_date(&mut connection, self.steps, self.database, version).await?;
        Ok(opened)
    }

    fn not_copied(&self, reason: String) -> OpenArchiveError {
        OpenArchiveError::NotCopied {
            database: self.database.to_path_buf(),
            backups: self.backups.to_path_buf(),
            reason,
        }
    }
}

/// Copies `database` and its log to one file in `backups` that holds all of both, and passes the integrity check.
async fn stage(database: &Path, backups: &Path) -> Result<Staged, String> {
    fs::create_dir_all(backups).map_err(|error| error.to_string())?;
    let mut staged = Staged {
        path: backups.join("archive.db.copying"),
        version: 0,
    };
    remove(&staged.path).map_err(|error| error.to_string())?;
    for suffix in ["", LOG] {
        match fs::copy(next_to(database, suffix), next_to(&staged.path, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.to_string()),
            Ok(_) | Err(_) => {}
        }
    }
    staged.version = {
        let connection = connect(&open(&staged.path).await?)?;
        empty_the_log(&connection).await?;
        check(&connection).await?;
        version_of(&connection).await?
    };
    if fs::metadata(next_to(&staged.path, LOG)).is_ok_and(|log| log.len() > 0) {
        return Err("the log of the copy did not go into it".to_owned());
    }
    File::open(&staged.path)
        .and_then(|file| file.sync_all())
        .map_err(|error| error.to_string())?;
    Ok(staged)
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

/// Takes each of `steps` that the archive of version `found` at `database`, which `connection` has open, did not have.
/// The steps before one that fails stay.
async fn bring_up_to_date(
    connection: &mut Connection,
    steps: &[Step],
    database: &Path,
    found: i64,
) -> Result<(), OpenArchiveError> {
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
    if let Err(reason) = empty_the_log(connection).await {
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

async fn open(database: &Path) -> Result<Database, String> {
    let path = database.to_str().ok_or("its path is not UTF-8")?;
    Builder::new_local(path)
        .build()
        .await
        .map_err(|error| error.to_string())
}

fn connect(database: &Database) -> Result<Connection, String> {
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

/// That the integrity check of the database finds nothing wrong, or what it found first.
async fn check(connection: &Connection) -> Result<(), String> {
    let damaged = |found: String| format!("it is damaged: {found}");
    let read = async {
        let mut rows = connection.query("PRAGMA integrity_check", ()).await?;
        let mut first = None;
        while let Some(row) = rows.next().await? {
            if first.is_none() {
                first = Some(row.get::<String>(0)?);
            }
        }
        Ok::<_, turso::Error>(first)
    };
    match read.await.map_err(|error| damaged(error.to_string()))? {
        Some(answer) if answer == "ok" => Ok(()),
        Some(found) => Err(damaged(found)),
        None => Err("the integrity check has no answer".to_owned()),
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

    struct Data {
        _directory: TempDir,
        database: PathBuf,
        backups: PathBuf,
    }

    fn data() -> Data {
        let directory = tempfile::tempdir().expect("a temporary directory");
        Data {
            database: directory.path().join("archive.db"),
            backups: directory.path().join("backups"),
            _directory: directory,
        }
    }

    /// Opens the archive as a daemon that knows `steps` does.
    async fn migrate(data: &Data, steps: &[Step]) -> Result<(), OpenArchiveError> {
        Before::look(steps, &data.database, &data.backups)
            .await?
            .open()
            .await?;
        Ok(())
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
        let data = data();
        let failed = migrate(&data, &[ONE, TWO_THAT_FAILS]).await;
        let one = state(&data.database, "one").await;
        let two = state(&data.database, "two").await;

        let again = migrate(&data, &[ONE, TWO]).await;

        assert!(
            matches!(
                &failed,
                Err(OpenArchiveError::NotMigrated { from: 1, to: 2, .. })
            ),
            "{failed:?}"
        );
        assert_eq!((one, two), ((1, Some(0)), (1, None)));
        assert_eq!(again, Ok(()));
        assert_eq!(state(&data.database, "one").await, (2, Some(1)));
        assert_eq!(state(&data.database, "two").await, (2, Some(0)));
    }

    #[tokio::test]
    async fn a_daemon_that_is_killed_within_a_step_leaves_the_version_before_it() {
        let data = data();
        migrate(&data, &[ONE]).await.expect("version 1");
        let killed = data.backups.with_file_name("killed.db");
        {
            let database = open(&data.database).await.expect("a database");
            let mut connection = connect(&database).expect("a connection");
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .expect("a transaction");
            write(&transaction, &TWO).await.expect("written");
            transaction.cacheflush().expect("in the log");
            for suffix in ["", LOG] {
                fs::copy(next_to(&data.database, suffix), next_to(&killed, suffix))
                    .expect("the files as a kill leaves them");
            }
        }

        assert_eq!(state(&killed, "one").await, (1, Some(0)));
        assert_eq!(state(&killed, "two").await, (1, None));
    }

    #[tokio::test]
    async fn the_copy_of_a_version_is_replaced_when_its_step_is_tried_again() {
        let data = data();
        migrate(&data, &[ONE]).await.expect("version 1");
        let copy = data.backups.join("archive-schema-1.db");
        for _ in 0..2 {
            assert!(migrate(&data, &[ONE, TWO_THAT_FAILS]).await.is_err());
        }

        let kept: Vec<PathBuf> = fs::read_dir(&data.backups)
            .expect("the copies")
            .map(|entry| entry.expect("a copy").path())
            .collect();

        assert_eq!(kept, std::slice::from_ref(&copy));
        assert_eq!(state(&copy, "one").await, (1, Some(0)));
    }
    /// Writes to the archive as another daemon does, and lets go of it.
    async fn write_to(database: &Path, statement: &str) {
        let connection = connect(&open(database).await.expect("a database")).expect("connected");
        connection.execute(statement, ()).await.expect("written");
        empty_the_log(&connection).await.expect("in the file");
    }

    #[tokio::test]
    async fn an_archive_that_is_written_to_after_it_was_copied_is_not_changed_and_the_copy_before_stays()
     {
        let data = data();
        migrate(&data, &[ONE]).await.expect("version 1");
        assert!(migrate(&data, &[ONE, TWO_THAT_FAILS]).await.is_err());
        let copy = data.backups.join("archive-schema-1.db");
        let kept = fs::read(&copy).expect("a copy");
        let steps = [ONE, TWO];
        write_to(&data.database, "INSERT INTO one (id) VALUES (7)").await;
        let before = Before::look(&steps, &data.database, &data.backups)
            .await
            .expect("it is copied");
        let connection =
            connect(&open(&data.database).await.expect("a database")).expect("a connection");
        connection
            .execute("INSERT INTO one (id) VALUES (8)", ())
            .await
            .expect("written");
        drop(connection);

        let refused = before.open().await.err();

        assert!(
            matches!(&refused, Some(OpenArchiveError::NotCopied { .. })),
            "{refused:?}"
        );
        assert_eq!(state(&data.database, "one").await, (1, Some(2)));
        assert_eq!(fs::read(&copy).expect("a copy"), kept);
        assert!(!data.backups.join("archive.db.copying").exists());
    }

    #[tokio::test]
    async fn a_damaged_archive_does_not_replace_the_copy_of_before_it() {
        let data = data();
        migrate(&data, &[ONE]).await.expect("version 1");
        write_to(&data.database, "INSERT INTO one (id) VALUES (7)").await;
        assert!(migrate(&data, &[ONE, TWO_THAT_FAILS]).await.is_err());
        let copy = data.backups.join("archive-schema-1.db");
        let kept = fs::read(&copy).expect("a copy");
        let mut damaged = fs::read(&data.database).expect("the archive");
        let second_page = usize::from(u16::from_be_bytes([damaged[16], damaged[17]]));
        damaged[second_page] = 0;
        fs::write(&data.database, &damaged).expect("the page of `one` is of no kind");

        let refused = migrate(&data, &[ONE, TWO]).await;

        assert!(
            matches!(&refused, Err(OpenArchiveError::NotCopied { reason, .. }) if reason.contains("damaged")),
            "{refused:?}"
        );
        assert_eq!(fs::read(&copy).expect("a copy"), kept);
        assert_eq!(fs::read(&data.database).expect("the archive"), damaged);
    }
}
