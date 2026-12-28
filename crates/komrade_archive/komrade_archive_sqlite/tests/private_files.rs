//! The files of an archive are for me alone: the key of the tokens is in them.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use komrade_archive_sqlite::{NoFormerFiles, SqliteArchive};
use komrade_session::{SessionStores, TokenKey, TokenKeyStore};
use rustix::fs::Mode;
use turso::Builder;

fn mode(file: &Path) -> u32 {
    let found = fs::metadata(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    found.permissions().mode() & 0o777
}

fn give_to_others(file: &Path) {
    fs::set_permissions(file, Permissions::from_mode(0o644)).unwrap();
}

/// Each file in `directory` that others have a right to.
fn open_to_others(directory: &Path) -> Vec<String> {
    let files = fs::read_dir(directory).unwrap().map(Result::unwrap);
    files
        .filter(|entry| entry.path().is_file() && mode(&entry.path()) != 0o600)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

async fn keep_a_key(archive: &SqliteArchive) {
    let key = TokenKey::from_bytes([7; TokenKey::LENGTH]);
    archive.token_key().save(&key).await.unwrap();
}

/// A database of before the versions, as an older daemon made it: open to others, with a log.
async fn left_at(database: &Path) {
    let opened = Builder::new_local(database.to_str().unwrap())
        .build()
        .await
        .unwrap();
    let connection = opened.connect().unwrap();
    connection
        .execute("CREATE TABLE before (id INTEGER)", ())
        .await
        .unwrap();
    drop((connection, opened));
    give_to_others(database);
    let log = database.with_file_name(format!(
        "{}-wal",
        database.file_name().unwrap().to_str().unwrap()
    ));
    if log.exists() {
        give_to_others(&log);
    }
}

#[tokio::test]
async fn a_new_archive_is_for_me_alone_with_its_log_and_its_directory_is_left() {
    // Under the umask of some machines every new file is for me alone, whoever makes it.
    rustix::process::umask(Mode::from_raw_mode(0o022));
    let data = tempfile::tempdir().unwrap();
    fs::set_permissions(data.path(), Permissions::from_mode(0o755)).unwrap();
    let database = data.path().join("archive.db");

    let archive = SqliteArchive::open(&database).await.unwrap();
    keep_a_key(&archive).await;

    assert_eq!(mode(&database), 0o600);
    assert_eq!(mode(&data.path().join("archive.db-wal")), 0o600);
    assert_eq!(open_to_others(data.path()), Vec::<String>::new());
    assert_eq!(mode(data.path()), 0o755);
}

#[tokio::test]
async fn an_archive_that_others_could_read_is_tightened_with_its_copies_and_nothing_else_is() {
    let data = tempfile::tempdir().unwrap();
    let (database, backups) = (data.path().join("archive.db"), data.path().join("backups"));
    left_at(&database).await;
    fs::create_dir(&backups).unwrap();
    fs::set_permissions(&backups, Permissions::from_mode(0o755)).unwrap();
    let theirs = data.path().join("theirs");
    std::os::unix::fs::symlink(&theirs, backups.join("archive-schema-3.db")).unwrap();
    let (earlier, mine) = (backups.join("archive-schema-4.db"), backups.join("notes"));
    let aside = data.path().join("archive.db-wal.without-database");
    let config = data.path().join("hq.toml");
    for file in [&earlier, &mine, &aside, &config, &theirs] {
        fs::write(file, "text").unwrap();
        give_to_others(file);
    }

    let archive = SqliteArchive::open(&database).await.unwrap();
    keep_a_key(&archive).await;

    let mut left = open_to_others(data.path());
    left.sort();
    assert_eq!(left, ["hq.toml", "theirs"]);
    let mut left = open_to_others(&backups);
    left.sort();
    assert_eq!(left, ["archive-schema-3.db", "notes"]);
    assert_eq!(mode(&backups.join("archive-schema-0.db")), 0o600);
    assert_eq!(mode(&backups), 0o755);
}

#[tokio::test]
async fn an_archive_that_is_up_to_date_is_tightened_too() {
    let data = tempfile::tempdir().unwrap();
    let database = data.path().join("archive.db");
    drop(SqliteArchive::open(&database).await.unwrap());
    give_to_others(&database);

    let archive = SqliteArchive::open(&database).await.unwrap();
    keep_a_key(&archive).await;

    assert_eq!(open_to_others(data.path()), Vec::<String>::new());
}

#[tokio::test]
async fn a_database_of_before_is_for_me_alone_once_it_is_moved() {
    let data = tempfile::tempdir().unwrap();
    let (database, former) = (
        data.path().join("archive.db"),
        data.path().join("workspace.db"),
    );
    left_at(&former).await;
    let backups = data.path().join("backups");

    let archive = SqliteArchive::open_moving(&database, &former, &backups, NoFormerFiles)
        .await
        .unwrap();
    keep_a_key(&archive).await;

    assert!(!former.exists());
    assert_ne!(fs::read_dir(&backups).unwrap().count(), 0, "it was copied");
    assert_eq!(open_to_others(data.path()), Vec::<String>::new());
    assert_eq!(open_to_others(&backups), Vec::<String>::new());
}
