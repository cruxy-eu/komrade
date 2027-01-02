//! What an archive says whose file is damaged: that it is, and not that it may be read the next time.

use std::fs;
use std::path::Path;

use komrade_archive_sqlite::SqliteArchive;
use komrade_journal::{JournalStore, JournalStoreError, JournalStores};
use komrade_kernel::JournalId;
use komrade_questions::{QuestionStore, QuestionStoreError, QuestionStores};
use komrade_walkie_talkie::{Holder, MailStore, MailStoreError, MailStores, RequestId, Writer};

/// The size of a page of the database.
const PAGE: usize = 4096;

/// An archive at `database` that opens, and of which no table can be read.
async fn damaged(database: &Path) -> SqliteArchive {
    drop(SqliteArchive::open(database).await.expect("it opens"));
    let path = database.to_str().expect("a path of text");
    let opened = turso::Builder::new_local(path).build().await;
    let connection = opened.and_then(|it| it.connect()).expect("a connection");
    let mut written = connection
        .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
        .await
        .expect("the log is written into the file");
    while written.next().await.expect("a row").is_some() {}
    // The list of the tables is on more pages than the first one, and an archive without it does not open.
    let mut listed = connection
        .query("SELECT rootpage FROM sqlite_schema", ())
        .await
        .expect("the list of the tables");
    let mut file = fs::read(database).expect("the file");
    while let Some(row) = listed.next().await.expect("a row") {
        let page: i64 = row.get(0).expect("the first page of a table");
        let page = usize::try_from(page).expect("the number of a page");
        file[(page - 1) * PAGE..page * PAGE].fill(0);
    }
    drop((written, listed, connection));
    fs::write(database, file).expect("written");
    let archive = SqliteArchive::open(database).await;
    archive.expect("its list of the tables is sound")
}

#[tokio::test]
async fn a_damaged_file_is_said_to_be_one_and_stays_as_it_is() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let database = directory.path().join("archive.db");
    let archive = damaged(&database).await;
    let before = fs::read(&database).expect("the file");

    let mailbox = archive.mail().mailbox(&Holder::Me).await;
    let journal = archive.journal().load(1).await;
    let id = JournalId::new("7f3a9c").expect("the ID of a journal");
    let page = archive.journal().page(&id, None, 1).await;
    let questions = archive.questions().page(None, 1).await;
    let open = archive.questions().load(1).await;

    let says_so = |reason: &str| reason.contains("the file of the archive is damaged");
    assert!(
        matches!(&mailbox, Err(MailStoreError::Unreadable { reason, .. }) if says_so(reason)),
        "{mailbox:?}"
    );
    for read in [journal.err(), page.err()] {
        assert!(
            matches!(&read, Some(JournalStoreError::Unreadable { reason }) if says_so(reason)),
            "{read:?}"
        );
    }
    for read in [questions.err(), open.err()] {
        assert!(
            matches!(&read, Some(QuestionStoreError::Damaged { reason }) if says_so(reason)),
            "{read:?}"
        );
    }
    assert_eq!(fs::read(&database).expect("the file"), before);
}

#[tokio::test]
async fn a_damaged_file_does_not_say_that_a_message_was_sent() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let archive = damaged(&directory.path().join("archive.db")).await;
    let request = RequestId::new("r-00000001").expect("the ID of a request");

    let sent = archive.mail().sent_with(&Writer::Me, &request).await;

    assert!(
        matches!(sent, Err(MailStoreError::Unavailable { .. })),
        "{sent:?}"
    );
}
