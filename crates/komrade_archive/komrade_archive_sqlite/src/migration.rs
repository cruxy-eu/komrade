//! Brings the database of an archive to the version that this build knows, and copies it first.
//!
//! The copy is made before the database is opened: the lock that turso has on an open database goes when this process
//! closes any other handle on that file, so nothing here reads the file once it is open.
//! Another daemon may write to it until then, so the copy counts only once the database is locked and its files are as
//! they were before they were copied.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use turso::transaction::TransactionBehavior;
use turso::{Builder, Connection, Database};

use crate::former_files::{FormerFiles, ToTakeOver};
use crate::schema::{self, Step};
use crate::{OpenArchiveError, polling, private, sessions};

/// What SQLite adds to the name of a database for its log: what was written and is not in the database file yet.
pub(crate) const LOG: &str = "-wal";

/// What the file of an SQLite database begins with.
const MAGIC: &[u8] = b"SQLite format 3\0";
/// Where the version is in the file of a database, as four bytes, the highest first.
const VERSION_AT: usize = 60;
/// How much of the file tells its version.
const HEADER: u64 = VERSION_AT as u64 + 4;

/// What the name of a copy that is being made begins with. The ID of the process that makes it follows, so two of them
/// never write to one file.
const STAGED: &str = "archive.db.copying-";

/// What the name of a copy begins with. Its version follows.
const COPY: &str = "archive-schema-";

/// The path of the file that SQLite keeps next to `database` under its name with `suffix`.
pub(crate) fn next_to(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Makes the names in the directory of `path` last: which files are there, and what they are called.
pub(crate) fn sync_directory_of(path: &Path) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(directory)?.sync_all()
}

/// Whether `file` is there. Only what the system says is not there is not: a link to a disk that is not mounted, or a
/// file that cannot be looked at, may be the archive, and nothing is made or moved in its place.
///
/// # Errors
///
/// [`OpenArchiveError::Unusable`] when it cannot be told.
pub(crate) fn is_there(file: &Path) -> Result<bool, OpenArchiveError> {
    match fs::symlink_metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(unusable(file, error.to_string())),
        Ok(_) => {}
    }
    match fs::metadata(file) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Err(unusable(file, "it is a link that leads nowhere".to_owned()))
        }
        Err(error) => Err(unusable(file, error.to_string())),
    }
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
    /// It has an earlier version, and its copy is kept.
    Copied,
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
    fn keep(self, backups: &Path) -> io::Result<PathBuf> {
        let copy = backups.join(format!("{COPY}{}.db", self.version));
        fs::rename(&self.path, &copy)?;
        sync_directory_of(&copy)?;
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
    /// [`OpenArchiveError::Unusable`] when the file cannot be read or is no database, [`OpenArchiveError::Newer`]
    /// when its version is past the last of `steps`, and [`OpenArchiveError::NotCopied`], also when the copy does not
    /// pass the integrity check of the database.
    pub(crate) async fn look(
        steps: &'a [Step],
        database: &'a Path,
        backups: &'a Path,
    ) -> Result<Self, OpenArchiveError> {
        for suffix in ["", LOG] {
            is_there(&next_to(database, suffix))?;
        }
        remove_abandoned(backups);
        // A copy has the rights of what it is copied from.
        private::tighten(database).map_err(|error| {
            let reason = format!("others may read it, and that could not be changed: {error}");
            unusable(database, reason)
        })?;
        private::tighten_in(backups, |name| {
            name.starts_with(COPY) || name.starts_with(STAGED)
        });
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
        let header = header_of(database).map_err(|error| unusable(database, error.to_string()))?;
        before.found = match header {
            Header::Version(version) if version > known => {
                return Err(newer(database, version, known));
            }
            Header::Version(version) if version == known => Found::UpToDate,
            Header::NoDatabase if !has_a_log(database) => {
                return Err(unusable(database, "it is no database".to_owned()));
            }
            // The log may still hold a later version than the file, or the first page of it.
            Header::Version(_) | Header::Nothing | Header::NoDatabase => {
                let staged = stage(database, backups)
                    .await
                    .map_err(|error| match error {
                        NotStaged::NotOpened(reason) if matches!(header, Header::NoDatabase) => {
                            unusable(database, reason)
                        }
                        NotStaged::NotOpened(reason) | NotStaged::Failed(reason) => {
                            before.not_copied(reason)
                        }
                    })?;
                match staged.version {
                    version if version > known => return Err(newer(database, version, known)),
                    version if version == known => Found::UpToDate,
                    _ => Found::Earlier(staged),
                }
            }
        };
        Ok(before)
    }

    /// Keeps the copy as `archive-schema-<version>.db`, when one was made.
    /// The caller has the archive locked, and nothing may have been written to it since it was copied.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::NotCopied`]. An earlier copy is still there.
    pub(crate) fn keep_copy(&mut self) -> Result<(), OpenArchiveError> {
        if Files::of(self.database) != self.files {
            return Err(
                self.not_copied("another process wrote to it while it was copied".to_owned())
            );
        }
        if !matches!(self.found, Found::Earlier(_)) {
            return Ok(());
        }
        if let Found::Earlier(staged) = std::mem::replace(&mut self.found, Found::Copied) {
            let copy = staged
                .keep(self.backups)
                .map_err(|error| self.not_copied(error.to_string()))?;
            tracing::info!(
                database = %self.database.display(),
                copy = %copy.display(),
                "the archive was copied before its tables change"
            );
        }
        Ok(())
    }

    /// The same archive once its files were moved to `database`, by the caller, who has it locked.
    pub(crate) fn moved_to(self, database: &'a Path) -> Self {
        Self {
            database,
            files: Files::of(database),
            ..self
        }
    }

    /// Opens the archive, which locks it, and takes each step that it did not have yet.
    /// The step that brings the sessions, and the one that brings the polling, takes over what `former_files` reads of
    /// them. It is asked for each once the archive is locked, before anything changes, and only when that step is to be
    /// taken.
    /// Only now is a copy kept, unless [`keep_copy`](Self::keep_copy) did: while the archive is locked.
    ///
    /// # Errors
    ///
    /// [`OpenArchiveError::Unusable`], also when another process has it open, [`OpenArchiveError::Newer`],
    /// [`OpenArchiveError::NotCopied`], [`OpenArchiveError::SessionsNotRead`] and [`OpenArchiveError::NotMigrated`].
    /// Only the last may have changed the archive, by the steps before the one that failed.
    pub(crate) async fn open(
        mut self,
        former_files: impl FormerFiles,
    ) -> Result<Database, OpenArchiveError> {
        let database = self.database;
        private::make(database).map_err(|error| unusable(database, error.to_string()))?;
        let opened = open(database)
            .await
            .map_err(|error| unusable(database, error.to_string()))?;
        let mut connection =
            connect(&opened).map_err(|error| unusable(database, error.to_string()))?;
        let version = version_of(&connection)
            .await
            .map_err(|reason| unusable(database, reason))?;
        let known = schema::newest(self.steps);
        if version > known {
            return Err(newer(self.database, version, known));
        }
        if version == known {
            return Ok(opened);
        }
        if matches!(self.found, Found::UpToDate) {
            return Err(self.not_copied("another process put an earlier one there".to_owned()));
        }
        self.keep_copy()?;
        let takes_step_to =
            |since: i64| version < since && self.steps.iter().any(|step| step.version == since);
        let mut former = ToTakeOver::default();
        if takes_step_to(schema::SESSIONS_SINCE) {
            former.sessions =
                former_files
                    .sessions()
                    .map_err(|reason| OpenArchiveError::SessionsNotRead {
                        database: database.to_path_buf(),
                        reason,
                    })?;
        }
        if takes_step_to(schema::POLLING_SINCE) {
            former.polling = former_files.polling();
        }
        bring_up_to_date(&mut connection, self.steps, database, version, &former).await?;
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

/// Why no sound copy of an archive was made.
enum NotStaged {
    /// What was copied does not open as a database.
    NotOpened(String),
    Failed(String),
}

/// Copies `database` and its log to one file in `backups` that holds all of both, and passes the integrity check.
async fn stage(database: &Path, backups: &Path) -> Result<Staged, NotStaged> {
    let failed = |error: io::Error| NotStaged::Failed(error.to_string());
    fs::create_dir_all(backups)
        .and_then(|()| sync_directory_of(backups))
        .map_err(failed)?;
    let mut staged = Staged {
        path: backups.join(format!("{STAGED}{}", std::process::id())),
        version: 0,
    };
    remove(&staged.path).map_err(failed)?;
    for suffix in ["", LOG] {
        match fs::copy(next_to(database, suffix), next_to(&staged.path, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(failed(error)),
            Ok(_) | Err(_) => {}
        }
    }
    private::make(&staged.path).map_err(failed)?;
    staged.version = {
        let not_opened = |error: turso::Error| NotStaged::NotOpened(error.to_string());
        let opened = open(&staged.path).await.map_err(not_opened)?;
        let connection = connect(&opened).map_err(not_opened)?;
        let version = async {
            empty_the_log(&connection).await?;
            check(&connection).await?;
            version_of(&connection).await
        };
        version.await.map_err(NotStaged::Failed)?
    };
    if has_a_log(&staged.path) {
        return Err(NotStaged::Failed(
            "the log of the copy did not go into it".to_owned(),
        ));
    }
    File::open(&staged.path)
        .and_then(|file| file.sync_all())
        .map_err(failed)?;
    Ok(staged)
}

/// Removes what processes that are gone left of the copies they were making in `backups`.
/// One that still runs may be making its copy now, so its files stay.
fn remove_abandoned(backups: &Path) {
    // Where there is no such directory, or none that can be read, nothing was left.
    let entries = fs::read_dir(backups).into_iter().flatten().flatten();
    for entry in entries {
        let abandoned = entry.file_name().to_str().and_then(maker_of).is_some_and(
            |maker| matches!(test_kill_process(maker), Err(error) if error == Errno::SRCH),
        );
        if !abandoned {
            continue;
        }
        match fs::remove_file(entry.path()) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                tracing::warn!(left = %entry.path().display(), %error, "an unfinished copy of the archive is left behind");
            }
            Ok(()) | Err(_) => {}
        }
    }
}

/// The process that makes the copy which the file `name` is a part of, if it is one of those.
fn maker_of(name: &str) -> Option<Pid> {
    let name = name.strip_prefix(STAGED)?;
    let id: i32 = name.strip_suffix(LOG).unwrap_or(name).parse().ok()?;
    Pid::from_raw(id).filter(|_| id > 0)
}

/// Removes the database at `path` and its log, when they are there.
fn remove(path: &Path) -> io::Result<()> {
    for suffix in ["", LOG] {
        match fs::remove_file(next_to(path, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            Ok(()) | Err(_) => {}
        }
    }
    Ok(())
}

/// Whether the log next to `database` holds something.
fn has_a_log(database: &Path) -> bool {
    fs::metadata(next_to(database, LOG)).is_ok_and(|log| log.len() > 0)
}

/// What the file of a database says by itself, without its log.
enum Header {
    /// The file is not there, or is empty.
    Nothing,
    NoDatabase,
    Version(i64),
}

fn header_of(database: &Path) -> io::Result<Header> {
    let mut header = Vec::new();
    match File::open(database) {
        Ok(file) => file.take(HEADER).read_to_end(&mut header)?,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Header::Nothing),
        Err(error) => return Err(error),
    };
    Ok(match header[..] {
        [] => Header::Nothing,
        [.., first, second, third, fourth]
            if header.len() as u64 == HEADER && header.starts_with(MAGIC) =>
        {
            Header::Version(i32::from_be_bytes([first, second, third, fourth]).into())
        }
        _ => Header::NoDatabase,
    })
}

/// Takes each of `steps` that the archive of version `found` at `database`, which `connection` has open, did not have.
/// The steps before one that fails stay.
async fn bring_up_to_date(
    connection: &mut Connection,
    steps: &[Step],
    database: &Path,
    found: i64,
    former: &ToTakeOver,
) -> Result<(), OpenArchiveError> {
    let mut version = found;
    for step in steps.iter().filter(|step| step.version > found) {
        take(connection, step, former)
            .await
            .map_err(|reason| OpenArchiveError::NotMigrated {
                database: database.to_path_buf(),
                from: version,
                to: step.version,
                reason,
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
async fn take(connection: &mut Connection, step: &Step, former: &ToTakeOver) -> Result<(), String> {
    let failed = |error: turso::Error| error.to_string();
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(failed)?;
    match write(&transaction, step, former).await {
        Ok(()) => transaction.commit().await.map_err(failed),
        Err(reason) => {
            if let Err(error) = transaction.rollback().await {
                tracing::warn!(%error, "a step of the archive was not rolled back");
            }
            Err(reason)
        }
    }
}

async fn write(connection: &Connection, step: &Step, former: &ToTakeOver) -> Result<(), String> {
    let failed = |error: turso::Error| error.to_string();
    for statement in step.statements {
        connection.execute(statement, ()).await.map_err(failed)?;
    }
    if step.version == schema::SESSIONS_SINCE {
        sessions::take_over(connection, &former.sessions)
            .await
            .map_err(|error| error.reason)?;
    }
    if step.version == schema::POLLING_SINCE
        && let Some(choice) = former.polling
    {
        polling::save(connection, choice)
            .await
            .map_err(|error| error.reason)?;
    }
    connection
        .pragma_update("user_version", step.version)
        .await
        .map_err(failed)?;
    Ok(())
}

async fn open(database: &Path) -> turso::Result<Database> {
    let path = database
        .to_str()
        .ok_or_else(|| turso::Error::Misuse("its path is not UTF-8".to_owned()))?;
    Builder::new_local(path).build().await
}

fn connect(database: &Database) -> turso::Result<Connection> {
    database.connect()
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

fn unusable(database: &Path, reason: String) -> OpenArchiveError {
    OpenArchiveError::Unusable {
        database: database.to_path_buf(),
        reason,
    }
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
    use komrade_fleet::PollingChoice;
    use komrade_session::Session;
    use tempfile::TempDir;

    use super::*;
    use crate::NoFormerFiles;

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

    /// These sessions were kept before, and a daemon that was told to stop.
    struct Left<'a>(&'a [Session]);

    impl FormerFiles for Left<'_> {
        fn sessions(&self) -> Result<Vec<Session>, String> {
            Ok(self.0.to_vec())
        }

        fn polling(&self) -> Option<PollingChoice> {
            Some(PollingChoice {
                stopped: true,
                github: true,
            })
        }
    }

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
            .open(NoFormerFiles)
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
    async fn an_archive_that_the_steps_before_the_key_made_gets_a_table_for_it() {
        let data = data();
        let of_before = &schema::STEPS[..4];
        assert_eq!(schema::newest(of_before), 4);
        migrate(&data, of_before).await.expect("made");
        let before = state(&data.database, "sessions_token_key").await;

        migrate(&data, schema::STEPS)
            .await
            .expect("brought up to date");

        assert_eq!(before, (4, None));
        let now = state(&data.database, "sessions_token_key").await;
        assert_eq!(now, (schema::newest(schema::STEPS), Some(0)));
        let copy = data.backups.join("archive-schema-4.db");
        assert_eq!(state(&copy, "sessions_token_key").await, (4, None));
    }

    #[tokio::test]
    async fn an_archive_of_before_the_journal_gets_its_tables_and_keeps_what_it_has() {
        let data = data();
        let of_before = &schema::STEPS[..9];
        assert_eq!(schema::newest(of_before), 9);
        migrate(&data, of_before).await.expect("made");
        for statement in [
            "INSERT INTO mail_book (id, mark, last_number) VALUES (1, '7f3a9c', 813)",
            "INSERT INTO mailboxes (holder, mailbox) VALUES ('me', '{}')",
        ] {
            write_to(&data.database, statement).await;
        }
        assert_eq!(state(&data.database, "journal_entries").await, (9, None));

        migrate(&data, schema::STEPS)
            .await
            .expect("brought up to date");

        let newest = schema::newest(schema::STEPS);
        for (table, rows) in [
            ("mail_book", 1),
            ("mailboxes", 1),
            ("journal_book", 0),
            ("journal_entries", 0),
        ] {
            let now = state(&data.database, table).await;
            assert_eq!(now, (newest, Some(rows)), "{table}");
        }
        let copy = data.backups.join("archive-schema-9.db");
        assert_eq!(state(&copy, "mail_book").await, (9, Some(1)));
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
            write(&transaction, &TWO, &ToTakeOver::default())
                .await
                .expect("written");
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
    async fn no_session_is_taken_over_when_one_cannot_be_kept() {
        use std::os::unix::ffi::OsStringExt;

        let data = data();
        let session = |id: &str, path: PathBuf| {
            Session::builder()
                .id(id)
                .path(path)
                .branch("")
                .created_at(chrono::DateTime::UNIX_EPOCH)
                .build()
        };
        let no_text = std::ffi::OsString::from_vec(vec![b'/', 0xff]);
        let sessions = [
            session("one", "/widgets".into()),
            session("two", no_text.into()),
        ];
        let open = async |sessions: &[Session]| {
            let before = Before::look(schema::STEPS, &data.database, &data.backups).await?;
            before.open(Left(sessions)).await.map(drop)
        };

        let failed = open(&sessions).await;
        let after = state(&data.database, "sessions").await;
        let again = open(&sessions[..1]).await;

        assert!(
            matches!(
                &failed,
                Err(OpenArchiveError::NotMigrated { from: 1, to: 2, .. })
            ),
            "{failed:?}"
        );
        assert_eq!(after, (1, None));
        assert_eq!(again, Ok(()));
        let newest = schema::newest(schema::STEPS);
        assert_eq!(state(&data.database, "sessions").await, (newest, Some(1)));
        assert_eq!(state(&data.database, "polling").await, (newest, Some(1)));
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

    #[tokio::test]
    async fn what_a_process_that_is_gone_was_copying_is_removed_and_the_copy_of_another_stays() {
        let data = data();
        migrate(&data, &[ONE]).await.expect("version 1");
        let mut ended = std::process::Command::new("true").spawn().expect("started");
        ended.wait().expect("it ends");
        fs::create_dir_all(&data.backups).expect("made");
        let half = |maker: u32, suffix: &str| {
            let path = data.backups.join(format!("{STAGED}{maker}{suffix}"));
            fs::write(&path, "half a copy").expect("written");
            path
        };
        let left = [half(ended.id(), ""), half(ended.id(), LOG)];
        // The first process of a machine always runs.
        let of_another = [half(1, ""), half(1, LOG)];

        migrate(&data, &[ONE, TWO]).await.expect("version 2");

        assert!(left.iter().all(|path| !path.exists()));
        assert!(of_another.iter().all(|path| path.exists()));
        let copy = data.backups.join("archive-schema-1.db");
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

        let refused = before.open(NoFormerFiles).await.err();

        assert!(
            matches!(&refused, Some(OpenArchiveError::NotCopied { .. })),
            "{refused:?}"
        );
        assert_eq!(state(&data.database, "one").await, (1, Some(2)));
        assert_eq!(fs::read(&copy).expect("a copy"), kept);
        let names: Vec<PathBuf> = fs::read_dir(&data.backups)
            .expect("the copies")
            .map(|entry| entry.expect("a copy").path())
            .collect();
        assert_eq!(names, std::slice::from_ref(&copy));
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
