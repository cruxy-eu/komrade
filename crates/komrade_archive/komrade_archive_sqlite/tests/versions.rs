//! The version of an archive: an earlier one is copied and brought up to date, and a later one is left as it is.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use komrade_archive_sqlite::{FormerFiles, OpenArchiveError, SqliteArchive};
use komrade_fleet::{FleetStores, PollingChoice, PollingStore};
use komrade_review::{ChangeMarksStore, KnownPullRequestsStore, ReviewStores};
use komrade_session::{Session, SessionStore, SessionStores};
use komrade_session_files::read_left_in;
use komrade_walkie_talkie::{Holder, MailStore, MailStores, Mailbox};
use komrade_workspaces::{
    ForgottenClone, LayoutStore, PaneLayout, WorkspaceStore, WorkspaceStores,
};
use tempfile::TempDir;
use turso::{Builder, Connection};

/// What takes the tables of an archive back from each version to the one before it, the newest first. A new step of the
/// schema is a new line here, and no test needs to know of it.
const BACK_FROM: &[(i64, &[&str])] = &[
    (22, &["DROP TABLE questions_deleted"]),
    // The same as 18.
    (21, &[]),
    // The same as 18.
    (20, &[]),
    // The same as 18.
    (19, &[]),
    // It says that a document may hold more.
    (18, &[]),
    (17, &["DROP TABLE review_kept_diffs"]),
    (16, &["DROP TABLE review_known_content"]),
    // The same as 18.
    (15, &[]),
    // It changed nothing that is there.
    (14, &[]),
    (13, &["DROP TABLE review_logs"]),
    // It changed rows alone.
    (12, &[]),
    (11, &["DROP TABLE questions"]),
    (
        10,
        &["DROP TABLE journal_entries", "DROP TABLE journal_book"],
    ),
    // It changed rows alone.
    (9, &[]),
    (
        8,
        &["ALTER TABLE workspaces_forgotten DROP COLUMN placed_at"],
    ),
    (
        7,
        &[
            "DROP TABLE mail_messages",
            "DROP TABLE mailboxes",
            "CREATE TABLE mail_messages (position INTEGER PRIMARY KEY, id TEXT NOT NULL, safehouse TEXT NOT NULL, \
             writer TEXT NOT NULL, sender TEXT NOT NULL, recipient TEXT NOT NULL, request TEXT NOT NULL, \
             message TEXT NOT NULL, body TEXT NOT NULL)",
            "CREATE INDEX mail_messages_by_id ON mail_messages (id)",
            "CREATE TABLE mailboxes (address TEXT PRIMARY KEY, mailbox TEXT NOT NULL)",
        ],
    ),
    (
        6,
        &[
            "DROP TABLE mail_book",
            "DROP TABLE mail_messages",
            "DROP TABLE mailboxes",
        ],
    ),
    (5, &["DROP TABLE sessions_token_key"]),
    (4, &["DROP TABLE workspace_layouts"]),
    (3, &["DROP TABLE polling"]),
    (2, &["DROP TABLE sessions"]),
];

/// The version that a later komrade gives an archive.
const LATER: i64 = 1000;

/// The database of review as komrade v0.1.0 wrote it, statement by statement: its two tables, what a forge last said,
/// and the marks of a change. Its documents are those that the tests of v0.1.0 fix.
const V0_1_0: [&str; 4] = [
    "CREATE TABLE IF NOT EXISTS review_known_pull_requests (
    host TEXT PRIMARY KEY,
    root TEXT NOT NULL
)",
    "CREATE TABLE IF NOT EXISTS review_change_marks (
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    root TEXT NOT NULL,
    PRIMARY KEY (repository, branch)
)",
    r#"INSERT INTO review_known_pull_requests (host, root) VALUES ('example.com', '{"status":{"kind":"current","at":"2026-11-30T09:02:00Z"},"pull_requests":[{"repository":"example.com/acme/widgets","number":104,"title":"Add the login form","author":"me","draft":true,"head":"feature/login","head_commit":"1111111111111111111111111111111111111111","base":"main","from_fork":false,"checks":{"passed":3,"failed":1,"running":2},"updated_at":"2026-11-30T08:30:00Z","url":"https://example.com/acme/widgets/pull/104","concern":"opened-by-me","fetch":{"address":"https://example.com/acme/widgets.git","head_ref":"refs/pull/104/head"},"stack":{"id":"stack-7","position":2,"size":3}}]}')"#,
    r#"INSERT INTO review_change_marks (repository, branch, root) VALUES ('example.com/acme/widgets', 'feature/login', '{"read":"1111111111111111111111111111111111111111","gone_since":null}')"#,
];

/// The sessions in the files in `directory`, as the daemon reads them.
fn read_left(directory: &Path) -> Result<Vec<Session>, String> {
    read_left_in(directory)
        .map(|left| left.sessions)
        .map_err(|error| error.reason)
}

/// What was kept next to the archive before it had it.
struct Left<'a>(&'a Data);

impl FormerFiles for Left<'_> {
    fn sessions(&self) -> Result<Vec<Session>, String> {
        read_left(&self.0.file("sessions"))
    }

    fn polling(&self) -> Option<PollingChoice> {
        let text = std::fs::read_to_string(self.0.file("polling")).ok()?;
        match text.as_str() {
            "stopped" => Some(STOPPED),
            "started" => Some(PollingChoice::default()),
            _ => None,
        }
    }
}

const STOPPED: PollingChoice = PollingChoice {
    stopped: true,
    github: true,
};

/// Where a daemon has its archive.
struct Data {
    directory: TempDir,
}

impl Data {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    /// Leaves what the daemon was told to poll as `text`, which stands for the choice that [`Left`] reads of it.
    fn left_polling(&self, text: &str) {
        std::fs::write(self.file("polling"), text).expect("written");
    }

    /// Opens the archive as the daemon does.
    async fn open(&self) -> Result<SqliteArchive, OpenArchiveError> {
        SqliteArchive::open_moving(
            self.file("archive.db"),
            self.file("workspace.db"),
            self.file("backups"),
            Left(self),
        )
        .await
    }

    /// Leaves an archive of `version` here, with what `statements` write in it.
    async fn left_at(&self, version: i64, statements: &[&str]) {
        drop(self.open().await.expect("the archive opens"));
        let set_version = format!("PRAGMA user_version = {version}");
        let back = BACK_FROM.iter().filter(|(from, _)| *from > version);
        let back = back.flat_map(|(_, statements)| statements.iter().copied());
        let all: Vec<&str> = back
            .chain(statements.iter().copied())
            .chain([set_version.as_str()])
            .collect();
        write_to_the_file(&self.file("archive.db"), &all).await;
    }

    /// Writes `statements` to a database, and leaves its files here under `name` as a daemon that was killed does:
    /// what was written is in the log alone.
    async fn left_behind(&self, name: &str, statements: &[&str]) {
        let writing = tempfile::tempdir().expect("a temporary directory");
        let written = writing.path().join("written.db");
        let connection = connect(&written).await;
        write(&connection, statements).await;
        for suffix in ["", "-wal"] {
            std::fs::copy(
                format!("{}{suffix}", written.display()),
                self.file(&format!("{name}{suffix}")),
            )
            .expect("the file is copied while the database is open");
        }
        let log = std::fs::metadata(self.file(&format!("{name}-wal"))).expect("a log");
        assert!(log.len() > 0, "the log holds what was written");
    }

    /// Every file here, with what is in it.
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        std::fs::read_dir(self.directory.path())
            .expect("the directory")
            .map(|entry| entry.expect("an entry").path())
            .filter(|path| path.is_file())
            .map(|path| (path.clone(), std::fs::read(&path).expect("a file")))
            .collect()
    }

    fn copies(&self) -> Vec<PathBuf> {
        match std::fs::read_dir(self.file("backups")) {
            Ok(entries) => entries
                .map(|entry| entry.expect("an entry").path())
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

async fn connect(database: &Path) -> Connection {
    Builder::new_local(database.to_str().expect("a path"))
        .build()
        .await
        .expect("a database")
        .connect()
        .expect("a connection")
}

async fn write(connection: &Connection, statements: &[&str]) {
    for statement in statements {
        connection.execute(statement, ()).await.expect("written");
    }
}

/// Writes `statements` to `database`, and leaves nothing of them in its log.
async fn write_to_the_file(database: &Path, statements: &[&str]) {
    let connection = connect(database).await;
    write(&connection, statements).await;
    let mut rows = connection
        .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
        .await
        .expect("a checkpoint");
    while rows.next().await.expect("a row").is_some() {}
}

async fn number(database: &Path, query: &str) -> i64 {
    let connection = connect(database).await;
    let mut rows = connection.query(query, ()).await.expect("an answer");
    let row = rows.next().await.expect("a row").expect("a row");
    row.get(0).expect("a number")
}

async fn version(database: &Path) -> i64 {
    number(database, "PRAGMA user_version").await
}

/// That `archive` holds what [`V0_1_0`] wrote.
async fn assert_holds_what_v0_1_0_wrote(archive: &SqliteArchive) {
    let known = archive.known_pull_requests().load().await.expect("loaded");
    let marks = archive.change_marks().load().await.expect("loaded");
    let titles: Vec<&str> = known
        .iter()
        .flat_map(|known| known.pull_requests())
        .map(|pull_request| pull_request.title.as_str())
        .collect();
    let marked: Vec<String> = marks
        .marks
        .iter()
        .map(|marks| marks.change().branch.to_string())
        .collect();
    assert_eq!(titles, ["Add the login form"]);
    assert_eq!(marked, ["feature/login"]);
}

#[tokio::test]
async fn an_archive_of_v0_1_0_is_copied_and_brought_up_to_date_with_what_was_in_its_log() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;

    let archive = data.open().await.expect("the archive opens");

    assert_holds_what_v0_1_0_wrote(&archive).await;
    drop(archive);
    assert!(version(&data.file("archive.db")).await > 0);
    let copy = data.file("backups/archive-schema-0.db");
    assert_eq!(data.copies(), std::slice::from_ref(&copy));
    assert_eq!(version(&copy).await, 0);
    let rows = "SELECT count(*) FROM review_change_marks";
    assert_eq!(number(&copy, rows).await, 1);
}

#[tokio::test]
async fn a_copy_that_is_put_back_by_hand_is_the_archive_again() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    drop(data.open().await.expect("the archive opens"));
    for file in ["archive.db", "archive.db-wal"] {
        std::fs::remove_file(data.file(file)).expect("removed");
    }

    std::fs::copy(
        data.file("backups/archive-schema-0.db"),
        data.file("archive.db"),
    )
    .expect("put back");

    let archive = data.open().await.expect("the archive opens");
    assert_holds_what_v0_1_0_wrote(&archive).await;
}

#[tokio::test]
async fn a_new_archive_and_one_that_is_up_to_date_are_not_copied() {
    let data = Data::new();
    for _ in 0..2 {
        drop(data.open().await.expect("the archive opens"));
    }

    assert!(version(&data.file("archive.db")).await > 0);
    assert_eq!(data.copies(), Vec::<PathBuf>::new());
}

#[tokio::test]
async fn an_archive_of_a_later_komrade_is_refused_and_not_touched() {
    let later = format!("PRAGMA user_version = {LATER}");
    let in_its_log = Data::new();
    in_its_log
        .left_behind("archive.db", &[V0_1_0[0], &later])
        .await;
    let in_its_log_past_our_version = Data::new();
    drop(in_its_log_past_our_version.open().await.expect("it opens"));
    let database = in_its_log_past_our_version.file("archive.db");
    write(&connect(&database).await, &[&later]).await;
    let in_its_file = Data::new();
    write_to_the_file(&in_its_file.file("archive.db"), &[V0_1_0[0], &later]).await;

    for data in [in_its_log, in_its_log_past_our_version, in_its_file] {
        let before = data.files();

        let refused = data.open().await.err().expect("it is refused");

        assert!(
            matches!(&refused, OpenArchiveError::Newer { version: LATER, .. }),
            "{refused:?}"
        );
        assert!(refused.to_string().contains("newer komrade"), "{refused}");
        assert_eq!(data.files(), before);
        assert_eq!(data.copies(), Vec::<PathBuf>::new());
    }
}

#[tokio::test]
async fn an_archive_that_cannot_be_copied_is_not_changed() {
    let data = Data::new();
    data.left_behind("archive.db", &V0_1_0).await;
    std::fs::write(data.file("backups"), "a file where the copies would be").expect("written");
    let before = data.files();

    let refused = data.open().await.err().expect("it is not opened");

    assert!(
        matches!(&refused, OpenArchiveError::NotCopied { .. }),
        "{refused:?}"
    );
    assert_eq!(data.files(), before);
}

#[tokio::test]
async fn a_copy_that_a_killed_daemon_left_half_made_is_made_again() {
    let data = Data::new();
    data.left_behind("archive.db", &V0_1_0).await;
    std::fs::create_dir(data.file("backups")).expect("made");
    // It had the ID that this process has now.
    let half = format!("archive.db.copying-{}", std::process::id());
    for half in [format!("{half}-wal"), half] {
        std::fs::write(data.file("backups").join(half), "half a copy").expect("written");
    }

    let archive = data.open().await.expect("the archive opens");

    assert_holds_what_v0_1_0_wrote(&archive).await;
    assert_eq!(data.copies(), [data.file("backups/archive-schema-0.db")]);
}

#[tokio::test]
async fn a_database_of_before_that_cannot_be_copied_is_not_moved() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    std::fs::write(data.file("backups"), "a file where the copies would be").expect("written");
    let before = data.files();

    let refused = data.open().await.err().expect("it is not opened");

    assert!(
        matches!(&refused, OpenArchiveError::NotCopied { database, .. } if *database == data.file("workspace.db")),
        "{refused:?}"
    );
    assert_eq!(data.files(), before);
}

#[tokio::test]
async fn a_file_that_is_no_database_is_unusable_whatever_is_next_to_it() {
    let text = "this is a text file, and no database\n";
    let (short, long, with_a_log) = (Data::new(), Data::new(), Data::new());
    with_a_log.left_behind("archive.db", &V0_1_0).await;
    std::fs::write(with_a_log.file("archive.db-wal"), "and no log").expect("written");
    std::fs::write(short.file("archive.db"), text).expect("written");
    for data in [&long, &with_a_log] {
        std::fs::write(data.file("archive.db"), text.repeat(200)).expect("written");
    }

    for data in [short, long, with_a_log] {
        let before = data.files();

        let refused = data.open().await.err().expect("it is not opened");

        assert!(
            matches!(&refused, OpenArchiveError::Unusable { .. }),
            "{refused:?}"
        );
        assert_eq!(data.files(), before);
        assert_eq!(data.copies(), Vec::<PathBuf>::new());
    }
}

/// The files of two sessions as komrade v0.1.0 wrote them, and one that is no session.
const SESSIONS_OF_V0_1_0: [(&str, &str); 3] = [
    (
        "a1b2c3d4.toml",
        r#"id = "a1b2c3d4"
path = "/widgets/login"
branch = "feature/login"
prompt = "add the login form"
created_at = "2026-11-30T08:30:00Z"
source_path = "/widgets/main"
source_branch = "main"
pty_name = "login-2"
owner = "issue/42"
"#,
    ),
    (
        "b2c3d4e5.toml",
        r#"id = "b2c3d4e5"
path = "/notes/v0.13:fix"
prompt = ""
created_at = "2026-11-30T09:00:00Z"
"#,
    ),
    ("broken.toml", "id = "),
];

impl Data {
    fn left_sessions_of_v0_1_0(&self) {
        std::fs::create_dir(self.file("sessions")).expect("made");
        for (name, text) in SESSIONS_OF_V0_1_0 {
            std::fs::write(self.file("sessions").join(name), text).expect("written");
        }
    }

    /// The files of the sessions, with what is in them.
    fn session_files(&self) -> BTreeMap<String, String> {
        std::fs::read_dir(self.file("sessions"))
            .expect("the directory")
            .map(|entry| entry.expect("an entry"))
            .map(|entry| {
                let text = std::fs::read_to_string(entry.path()).expect("a file");
                (entry.file_name().into_string().expect("a name"), text)
            })
            .collect()
    }
}

/// The ID of each session and the name of its terminal, the newest first.
async fn sessions_of(archive: &SqliteArchive) -> Vec<(String, String)> {
    let sessions = archive.sessions().load().await.expect("loaded");
    sessions
        .iter()
        .map(|session| (session.id.to_string(), session.terminal().to_string()))
        .collect()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(id, terminal)| (id.to_string(), terminal.to_string()))
        .collect()
}

const TAKEN_OVER: [(&str, &str); 2] = [("b2c3d4e5", "v0_13_fix"), ("a1b2c3d4", "login-2")];

#[tokio::test]
async fn the_sessions_of_v0_1_0_are_taken_over_whole_and_their_files_stay_as_they_are() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    data.left_sessions_of_v0_1_0();
    let files = data.session_files();
    let in_files = read_left(&data.file("sessions"));

    let archive = data.open().await.expect("the archive opens");

    assert_eq!(sessions_of(&archive).await, pairs(&TAKEN_OVER));
    assert_eq!(archive.sessions().load().await.ok(), in_files.ok());
    assert_eq!(data.session_files(), files);
    assert_holds_what_v0_1_0_wrote(&archive).await;
}

#[tokio::test]
async fn sessions_are_taken_over_once_whatever_becomes_of_them_and_of_their_files() {
    let data = Data::new();
    data.left_sessions_of_v0_1_0();
    let archive = data.open().await.expect("the archive opens");
    let ended = "a1b2c3d4".into();
    archive.sessions().remove(&ended).await.expect("removed");
    drop(archive);
    let made_by_v0_1_0 = SESSIONS_OF_V0_1_0[0].1.replace("a1b2c3d4", "c3d4e5f6");
    std::fs::write(data.file("sessions/c3d4e5f6.toml"), made_by_v0_1_0).expect("written");

    let archive = data.open().await.expect("the archive opens again");

    assert_eq!(sessions_of(&archive).await, pairs(&TAKEN_OVER[..1]));
}

#[tokio::test]
async fn the_archive_can_be_taken_back_from_the_version_of_this_build() {
    let data = Data::new();
    drop(data.open().await.expect("the archive opens"));

    let newest = BACK_FROM.first().map(|(from, _)| *from);

    assert_eq!(newest, Some(version(&data.file("archive.db")).await));
}

#[tokio::test]
async fn an_archive_with_no_sessions_yet_takes_them_over_and_is_copied_first() {
    let data = Data::new();
    data.left_at(1, &[]).await;
    data.left_sessions_of_v0_1_0();

    let archive = data.open().await.expect("the archive opens");

    assert_eq!(sessions_of(&archive).await, pairs(&TAKEN_OVER));
    assert_eq!(data.copies(), [data.file("backups/archive-schema-1.db")]);
}

#[tokio::test]
async fn sessions_that_cannot_be_listed_stop_the_start_and_are_taken_over_by_the_next() {
    let data = Data::new();
    std::fs::write(data.file("sessions"), "a file where the directory was").expect("written");

    let refused = data.open().await.err().expect("it is not opened");
    std::fs::remove_file(data.file("sessions")).expect("removed");
    data.left_sessions_of_v0_1_0();
    let archive = data.open().await.expect("the archive opens");

    assert!(
        matches!(&refused, OpenArchiveError::SessionsNotRead { .. }),
        "{refused:?}"
    );
    assert_eq!(sessions_of(&archive).await, pairs(&TAKEN_OVER));
}

#[tokio::test]
async fn what_was_polled_is_taken_over_once_and_an_archive_with_the_sessions_is_copied_first() {
    let data = Data::new();
    data.left_sessions_of_v0_1_0();
    data.left_at(2, &[]).await;
    data.left_polling("stopped");

    let archive = data.open().await.expect("the archive opens");
    assert_eq!(archive.polling().load().await, Ok(Some(STOPPED)));
    assert_eq!(sessions_of(&archive).await, pairs(&TAKEN_OVER));
    assert_eq!(data.copies(), [data.file("backups/archive-schema-2.db")]);
    drop(archive);
    data.left_polling("started");

    let archive = data.open().await.expect("the archive opens again");
    assert_eq!(archive.polling().load().await, Ok(Some(STOPPED)));
}

#[tokio::test]
async fn an_archive_of_before_panes_were_laid_out_is_copied_and_keeps_layouts_from_then_on() {
    let data = Data::new();
    let kept = ["INSERT INTO workspaces (address, project, root) VALUES ('kp/main', 'kp', '{}')"];
    data.left_at(3, &kept).await;

    let archive = data.open().await.expect("the archive opens");
    let layout = PaneLayout::new("kp/main".parse().expect("an address"));
    let before = archive.layouts().load().await;
    archive.layouts().save(&layout).await.expect("saved");
    drop(archive);
    let again = data.open().await.expect("the archive opens again");

    assert_eq!(before, Ok(vec![]));
    assert_eq!(again.layouts().load().await, Ok(vec![layout]));
    assert_eq!(data.copies(), [data.file("backups/archive-schema-3.db")]);
}

#[tokio::test]
async fn polling_that_is_not_known_keeps_no_archive_closed_and_is_never_asked_for_again() {
    let data = Data::new();
    data.left_polling("unreadable");

    let archive = data.open().await.expect("the archive opens");
    assert_eq!(archive.polling().load().await, Ok(None));
    drop(archive);
    data.left_polling("stopped");

    let archive = data.open().await.expect("the archive opens again");
    assert_eq!(archive.polling().load().await, Ok(None));
}

/// The variable that tells [`another_daemon`] which database to hold.
const HELD: &str = "KOMRADE_TEST_ARCHIVE_HELD";

/// The other process of [`AnotherDaemon`], which starts it: it has the database open until its input ends.
#[tokio::test]
#[ignore = "another test runs it in a process of its own"]
async fn another_daemon() {
    let Some(database) = std::env::var_os(HELD) else {
        return;
    };
    let _connection = connect(Path::new(&database)).await;
    println!("\nopen");
    std::io::stdin()
        .read_to_end(&mut Vec::new())
        .expect("the end of the input");
}

/// Another process that has a database open.
struct AnotherDaemon(Child);

impl AnotherDaemon {
    fn holding(database: &Path) -> Self {
        let mut process = Command::new(std::env::current_exe().expect("this test"))
            .args(["another_daemon", "--exact", "--ignored", "--nocapture"])
            .env(HELD, database)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("another process");
        let said = BufReader::new(process.stdout.take().expect("its output"));
        assert!(
            said.lines()
                .any(|line| line.expect("a line").trim() == "open"),
            "the other process opened it"
        );
        Self(process)
    }

    fn stop(mut self) {
        drop(self.0.stdin.take());
        self.0.wait().expect("it ends");
    }
}

#[tokio::test]
async fn an_archive_that_another_daemon_has_open_is_left_alone_with_the_copy_of_before() {
    let data = Data::new();
    data.left_behind("archive.db", &V0_1_0).await;
    std::fs::create_dir(data.file("backups")).expect("made");
    let copy = data.file("backups/archive-schema-0.db");
    std::fs::write(&copy, "a copy of before").expect("written");
    let other = AnotherDaemon::holding(&data.file("archive.db"));

    let refused = data.open().await.err().expect("it is not opened");
    let kept = std::fs::read_to_string(&copy).expect("the copy");
    let copies = data.copies();
    other.stop();
    let archive = data.open().await.expect("the archive opens");

    assert!(
        matches!(&refused, OpenArchiveError::Unusable { reason, .. } if reason.contains("locked")),
        "{refused:?}"
    );
    assert_eq!(kept, "a copy of before");
    assert_eq!(copies, std::slice::from_ref(&copy));
    assert_holds_what_v0_1_0_wrote(&archive).await;
}

#[tokio::test]
async fn a_database_that_an_older_daemon_has_open_is_not_moved() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    let before = data.files();
    let older = AnotherDaemon::holding(&data.file("workspace.db"));

    let refused = data.open().await.err().expect("it is not opened");
    let after = data.files();
    let copies = data.copies();
    older.stop();
    let archive = data.open().await.expect("the archive opens");

    assert!(
        matches!(&refused, OpenArchiveError::FormerInUse { .. }),
        "{refused:?}"
    );
    assert_eq!(after, before);
    assert_eq!(copies, Vec::<PathBuf>::new());
    assert_holds_what_v0_1_0_wrote(&archive).await;
    assert!(!data.file("workspace.db").exists());
    assert!(!data.file("workspace.db-wal").exists());
}

#[tokio::test]
async fn a_move_that_was_cut_off_with_half_the_log_copied_is_made_again() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    let log = std::fs::read(data.file("workspace.db-wal")).expect("the log");
    let half = data.file("archive.db-wal.copying");
    std::fs::write(&half, &log[..log.len() / 2]).expect("half of it");

    let archive = data.open().await.expect("the archive opens");

    assert_holds_what_v0_1_0_wrote(&archive).await;
    assert!(!data.file("workspace.db").exists());
    assert!(!half.exists());
}

#[tokio::test]
async fn a_move_that_was_cut_off_with_the_log_copied_is_made_again_and_leaves_nothing() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    std::fs::copy(data.file("workspace.db-wal"), data.file("archive.db-wal")).expect("copied");

    let archive = data.open().await.expect("the archive opens");

    assert_holds_what_v0_1_0_wrote(&archive).await;
    assert!(!data.file("archive.db-wal.without-database").exists());
}

#[tokio::test]
async fn a_log_without_its_database_is_set_aside_and_joined_to_none() {
    let data = Data::new();
    data.left_behind("archive.db", &V0_1_0).await;
    std::fs::remove_file(data.file("archive.db")).expect("removed");
    let log = std::fs::read(data.file("archive.db-wal")).expect("the log");
    drop(connect(&data.file("workspace.db")).await);

    let archive = data.open().await.expect("the archive opens");

    let known = archive.known_pull_requests().load().await.expect("loaded");
    assert!(known.is_empty(), "{known:?}");
    assert!(!data.file("workspace.db").exists());
    let aside = std::fs::read(data.file("archive.db-wal.without-database"));
    assert_eq!(aside.expect("the log is aside"), log);
}

#[tokio::test]
async fn a_log_of_before_that_is_another_one_than_that_of_the_archive_is_set_aside() {
    let data = Data::new();
    drop(data.open().await.expect("the archive opens"));
    data.left_behind("workspace.db", &V0_1_0).await;
    std::fs::remove_file(data.file("workspace.db")).expect("removed");
    let log = std::fs::read(data.file("workspace.db-wal")).expect("the log");

    data.open().await.expect("the archive opens");

    let aside = std::fs::read(data.file("workspace.db-wal.without-database"));
    assert_eq!(aside.expect("the log is aside"), log);
    assert!(!data.file("workspace.db-wal").exists());
}

#[tokio::test]
async fn a_link_that_leads_nowhere_is_not_taken_for_a_file_that_is_not_there() {
    for name in [
        "archive.db",
        "archive.db-wal",
        "workspace.db",
        "workspace.db-wal",
    ] {
        let data = Data::new();
        if name.ends_with("-wal") {
            let database = name.trim_end_matches("-wal");
            drop(connect(&data.file(database)).await);
            let _ = std::fs::remove_file(data.file(name));
        }
        let elsewhere = data.file("not-mounted").join(name);
        std::os::unix::fs::symlink(&elsewhere, data.file(name)).expect("a link");

        let refused = data.open().await.err().expect("it is not opened");

        assert!(
            matches!(&refused, OpenArchiveError::Unusable { database, .. } if *database == data.file(name)),
            "{refused:?}"
        );
        let link = std::fs::read_link(data.file(name)).expect("the link stays");
        assert_eq!(link, elsewhere);
        assert_eq!(data.copies(), Vec::<PathBuf>::new());
    }
}

#[tokio::test]
async fn a_log_without_any_database_is_moved_aside_and_never_removed() {
    let data = Data::new();
    let mut logs = Vec::new();
    for _ in 0..2 {
        data.left_behind("archive.db", &V0_1_0).await;
        std::fs::remove_file(data.file("archive.db")).expect("removed");
        logs.push(std::fs::read(data.file("archive.db-wal")).expect("the log"));

        let archive = data.open().await.expect("the archive opens");

        let known = archive.known_pull_requests().load().await.expect("loaded");
        assert!(known.is_empty(), "{known:?}");
        drop(archive);
        std::fs::remove_file(data.file("archive.db")).expect("removed");
    }

    let aside = ["", "-2"].map(|which| {
        let name = format!("archive.db-wal.without-database{which}");
        std::fs::read(data.file(&name)).expect("the log is aside")
    });
    assert_eq!(aside.as_slice(), logs);
}

#[tokio::test]
async fn a_move_that_was_cut_off_before_the_log_was_removed_is_finished() {
    let data = Data::new();
    data.left_behind("workspace.db", &V0_1_0).await;
    std::fs::copy(data.file("workspace.db-wal"), data.file("archive.db-wal")).expect("copied");
    std::fs::rename(data.file("workspace.db"), data.file("archive.db")).expect("moved");

    let archive = data.open().await.expect("the archive opens");

    assert_holds_what_v0_1_0_wrote(&archive).await;
    assert!(!data.file("workspace.db-wal").exists());
}

/// Mail of before says what somebody was called and not who it was, so the next session of that name would read it.
#[tokio::test]
async fn mail_that_does_not_say_whose_it_is_is_let_go_and_its_numbers_are_not_used_again() {
    let data = Data::new();
    let kept = [
        "INSERT INTO mail_book (id, mark, last_number) VALUES (1, '7f3a9c', 7)",
        "INSERT INTO mail_messages VALUES (7, 'msg-7f3a9c-7', 'sh-7f3a9c-7', 'me', 'tom', 'claude@kp/main', \
         'r-00000001', '{}', '')",
        "INSERT INTO mailboxes VALUES ('claude@kp/main', '{}')",
    ];
    data.left_at(6, &kept).await;

    let archive = data.open().await.expect("the archive opens");

    let id = "msg-7f3a9c-7".parse().expect("an ID");
    assert_eq!(archive.mail().message(&id).await, Ok(None));
    let book = archive.mail().book().await.expect("the book is read");
    assert_eq!(book.map(|it| it.last.get()), Some(7));
    assert_eq!(data.copies(), [data.file("backups/archive-schema-6.db")]);
}

#[tokio::test]
async fn a_clone_that_was_forgotten_before_it_kept_when_it_was_placed_does_not_say_so() {
    let data = Data::new();
    let kept = [
        "INSERT INTO workspaces (address, project, root) VALUES ('kp/main', 'kp', NULL)",
        "INSERT INTO workspaces_forgotten (address, project, directory) VALUES ('kp/main', 'kp', '/git/kp/main')",
    ];
    data.left_at(7, &kept).await;

    let archive = data.open().await.expect("the archive opens");

    let kp = "kp".parse().expect("a name");
    let kept = archive.workspaces().load(&kp).await.expect("loaded");
    let clone = ForgottenClone {
        directory: "/git/kp/main".into(),
        placed_at: None,
    };
    let main = "kp/main".parse().expect("an address");
    assert_eq!(kept.forgotten, [(main, clone)].into());
}

/// The entries of a mailbox did not say who wrote each message, so a mailbox of then would count as damaged for ever.
/// The rows are what komrade wrote at version 7: a question to me, its answer, which repeated the subject in the first
/// builds of that version, and a note.
#[tokio::test]
async fn mail_of_version_7_is_let_go_and_leaves_no_mailbox_damaged() {
    let data = Data::new();
    let kept = [
        "INSERT INTO mail_book (id, mark, last_number) VALUES (1, '7f3a9c', 3)",
        r#"INSERT INTO mail_messages
            (position, id, safehouse, writer, sender, holder, recipient, request, message, body)
            VALUES
            (1, 'msg-7f3a9c-1', 'sh-7f3a9c-1', 'session:a1b2c3d4', 'claude@kp/api', 'me', 'tom', 'r-00000001',
             '{"kind":"question","subject":"Which base?","typed_to":"tom","in_reply_to":null,"sent_at":"2026-12-27T10:00:00Z"}', ''),
            (2, 'msg-7f3a9c-2', 'sh-7f3a9c-1', 'me', 'tom', 'session:a1b2c3d4', 'claude@kp/api', 'r-00000002',
             '{"kind":"answer","subject":"Which base?","in_reply_to":"msg-7f3a9c-1","sent_at":"2026-12-27T10:01:00Z"}', 'main'),
            (3, 'msg-7f3a9c-3', 'sh-7f3a9c-3', 'session:a1b2c3d4', 'claude@kp/api', 'me', 'tom', 'r-00000003',
             '{"kind":"note","subject":"Done","typed_to":"tom","in_reply_to":null,"sent_at":"2026-12-27T10:02:00Z"}', '')"#,
        r#"INSERT INTO mailboxes (holder, mailbox) VALUES
            ('me', '{"entries":[{"message":"msg-7f3a9c-3","safehouse":"sh-7f3a9c-3","from":"claude@kp/api","position":3,"read":"unread","wants":"nothing"}],"checks":[]}'),
            ('session:a1b2c3d4', '{"entries":[{"message":"msg-7f3a9c-2","safehouse":"sh-7f3a9c-1","from":"tom","position":2,"read":"unread","wants":"nothing"}],"checks":[]}')"#,
    ];
    data.left_at(7, &kept).await;

    let archive = data.open().await.expect("the archive opens");

    let agent = Holder::Session {
        id: "a1b2c3d4".into(),
    };
    for holder in [Holder::Me, agent] {
        let empty = Mailbox::empty(holder.clone());
        assert_eq!(archive.mail().mailbox(&holder).await, Ok(empty));
    }
    for id in ["msg-7f3a9c-1", "msg-7f3a9c-2", "msg-7f3a9c-3"] {
        let id = id.parse().expect("an ID");
        assert_eq!(archive.mail().message(&id).await, Ok(None));
    }
    let book = archive.mail().book().await.expect("the book is read");
    assert_eq!(
        book.map(|it| it.last.get()),
        Some(3),
        "no number is used again"
    );
    drop(archive);
    assert_eq!(data.copies(), [data.file("backups/archive-schema-7.db")]);
    let kept = number(&data.copies()[0], "SELECT COUNT(*) FROM mail_messages").await;
    assert_eq!(kept, 3, "the copy has them");
}

#[tokio::test]
async fn mail_with_questions_is_let_go_and_the_journal_still_says_what_was_sent() {
    let data = Data::new();
    let mut kept = vec![
        "INSERT INTO mail_book (id, mark, last_number) VALUES (1, '7f3a9c', 1)".to_owned(),
        r#"INSERT INTO mail_messages
            (position, id, safehouse, writer, sender, holder, recipient, request, message, body)
            VALUES
            (1, 'msg-7f3a9c-1', 'sh-7f3a9c-1', 'session:a1b2c3d4', 'claude@kp/api', 'me', 'tom', 'r-00000001',
             '{"kind":"question","undoing":"final","subject":"Which base?","typed_to":"tom","in_reply_to":null,"sent_at":"2026-12-27T10:00:00Z"}', '')"#
            .to_owned(),
        r#"INSERT INTO mailboxes (holder, mailbox) VALUES
            ('me', '{"entries":[{"message":"msg-7f3a9c-1","safehouse":"sh-7f3a9c-1","from":"claude@kp/api","by":"session:a1b2c3d4","position":1,"read":"unread","wants":"an-answer"}],"checks":[]}')"#
            .to_owned(),
        "INSERT INTO journal_book (id, journal) VALUES (1, 'j-7f3a9c0d4f7b')"
            .to_owned(),
    ];
    let sent = [
        "note",
        "question",
        "taken-back",
        "went-on",
        "answer",
        "escalation",
    ];
    for (number, of) in (1..).zip(sent) {
        kept.push(format!(
            r#"INSERT INTO journal_entries (number, at, entry) VALUES
                ({number}, '2026-12-27T10:00:00Z', '{{"kind":{{"message-sent":{{"to":"tom","of":"{of}"}}}}}}')"#
        ));
    }
    let kept: Vec<_> = kept.iter().map(String::as_str).collect();
    data.left_at(11, &kept).await;

    let archive = data.open().await.expect("the archive opens");

    let mine = archive.mail().mailbox(&Holder::Me).await;
    assert_eq!(mine, Ok(Mailbox::empty(Holder::Me)));
    let id = "msg-7f3a9c-1".parse().expect("an ID");
    assert_eq!(archive.mail().message(&id).await, Ok(None));
    drop(archive);
    let entries = |of: &str| {
        format!(r#"SELECT count(*) FROM journal_entries WHERE entry LIKE '%"of":"{of}"%'"#)
    };
    let database = data.file("archive.db");
    assert_eq!(number(&database, &entries("note")).await, 5);
    assert_eq!(number(&database, &entries("escalation")).await, 1);
    assert_eq!(data.copies(), [data.file("backups/archive-schema-11.db")]);
}
