//! The journal of a daemon, in the tables `journal_book` and `journal_entries`.

use std::num::NonZeroU64;

use komrade_journal::{
    CUT_AT_ONCE, Cut, Entry, EntryNumber, JournalStore, JournalStoreError, Keep, KeptEntry,
    KeptJournal, Page, Span, Timestamp,
};
use komrade_kernel::JournalId;
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row, Value};

use crate::connection::{SharedDatabase, damage, first_row};
use crate::kept_entry::{self, EntryRow, KeptEntryError};

/// The `id` of the row that holds the book: a daemon has one journal.
const ROW: i64 = 1;

/// [`JournalStore`] in the database of the archive: one row for each entry, which is written once and never again.
///
/// An entry that this build cannot read stays as it is. A clone is the same store.
#[derive(Clone)]
pub struct SqliteJournalStore {
    database: SharedDatabase,
}

impl SqliteJournalStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(error: turso::Error) -> JournalStoreError {
    match damage(&error) {
        Some(reason) => unreadable(reason),
        None => JournalStoreError::Unavailable {
            reason: error.to_string(),
        },
    }
}

fn unreadable(reason: impl ToString) -> JournalStoreError {
    JournalStoreError::Unreadable {
        reason: reason.to_string(),
    }
}

/// Why the entry `number` has no form to keep. That is no fault of the database, so no later try helps.
fn not_writable(number: EntryNumber) -> impl Fn(KeptEntryError) -> JournalStoreError {
    move |error| JournalStoreError::NotWritable {
        number,
        reason: match error {
            KeptEntryError::NotAnEntry { reason } | KeptEntryError::NotWritten { reason, .. } => {
                reason
            }
        },
    }
}

/// `number` as the database has it.
fn column(number: EntryNumber) -> Result<i64, JournalStoreError> {
    i64::try_from(number.get().get()).map_err(|error| JournalStoreError::Unavailable {
        reason: error.to_string(),
    })
}

fn number(row: &Row) -> Result<EntryNumber, JournalStoreError> {
    let Value::Integer(number) = row.get_value(0).map_err(failed)? else {
        return Err(unreadable("the number of an entry is none"));
    };
    let number = u64::try_from(number).ok().and_then(NonZeroU64::new);
    number
        .map(EntryNumber::new)
        .ok_or_else(|| unreadable("the number of an entry is less than 1"))
}

/// The text in the column `index`, when it is one: a file that was damaged can have anything there.
fn text(row: &Row, index: usize) -> Result<Option<String>, JournalStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    Ok(value.as_text().cloned())
}

/// The columns `at` and `entry` of a row that has them after its number, when each is a text.
fn entry_row(row: &Row) -> Result<Option<EntryRow>, JournalStoreError> {
    let (at, entry) = (text(row, 1)?, text(row, 2)?);
    Ok(at.zip(entry).map(|(at, entry)| EntryRow { at, entry }))
}

/// The moment in the column `at` of a row that has it after its number, when it is one.
fn moment(row: &Row) -> Result<Option<Timestamp>, JournalStoreError> {
    Ok(text(row, 1)?.and_then(|at| kept_entry::read_moment(&at).ok()))
}

async fn id_of(connection: &Connection) -> Result<Option<JournalId>, JournalStoreError> {
    let query = "SELECT journal FROM journal_book WHERE id = ?1";
    let Some(row) = first_row(connection, query, [ROW]).await.map_err(failed)? else {
        return Ok(None);
    };
    let id = text(&row, 0)?.ok_or_else(|| unreadable("its ID is no text"))?;
    let id = JournalId::new(&id).map_err(|_| unreadable("its ID is none"))?;
    Ok(Some(id))
}

/// The numbers of the oldest and the newest entry. Each is one step in the table: one query for both reads all of it.
async fn span_of(connection: &Connection) -> Result<Option<Span>, JournalStoreError> {
    let mut ends = Vec::new();
    for query in [
        "SELECT number FROM journal_entries ORDER BY number LIMIT 1",
        "SELECT number FROM journal_entries ORDER BY number DESC LIMIT 1",
    ] {
        let Some(row) = first_row(connection, query, ()).await.map_err(failed)? else {
            return Ok(None);
        };
        ends.push(number(&row)?);
    }
    let [oldest, newest] = ends[..] else {
        return Ok(None);
    };
    Ok(Some(Span { oldest, newest }))
}

/// The ID and the span of the journal, or `None` when nothing was ever kept.
async fn journal_of(
    connection: &Connection,
) -> Result<Option<(JournalId, Span)>, JournalStoreError> {
    match (id_of(connection).await?, span_of(connection).await?) {
        (Some(id), Some(span)) => Ok(Some((id, span))),
        (None, None) => Ok(None),
        (Some(_), None) => Err(unreadable("it has an ID and no entry")),
        (None, Some(_)) => Err(unreadable("it has entries and no ID")),
    }
}

/// Fails when `kept` is not `journal`.
fn is_the_one(kept: JournalId, journal: &JournalId) -> Result<(), JournalStoreError> {
    if kept == *journal {
        return Ok(());
    }
    Err(JournalStoreError::AnotherJournal {
        kept,
        journal: journal.clone(),
    })
}

/// The entries that `after` selects with `values`, in its order.
async fn entries(
    connection: &Connection,
    after: &str,
    values: Vec<i64>,
) -> Result<Vec<KeptEntry>, JournalStoreError> {
    let query = format!("SELECT number, at, entry FROM journal_entries {after}");
    let mut rows = connection.query(&query, values).await.map_err(failed)?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        let number = number(&row)?;
        let no_text = || KeptEntryError::NotAnEntry {
            reason: "a column of it is no text".to_owned(),
        };
        let read = entry_row(&row)?.ok_or_else(no_text);
        entries.push(match read.and_then(|row| kept_entry::read(number, &row)) {
            Ok(entry) => KeptEntry::Entry(Box::new(entry)),
            Err(error) => KeptEntry::Unreadable {
                number,
                at: moment(&row)?,
                reason: error.to_string(),
            },
        });
    }
    Ok(entries)
}

fn limit(most: usize) -> i64 {
    i64::try_from(most).unwrap_or(i64::MAX)
}

async fn keep(
    connection: &Connection,
    journal: &JournalId,
    entries: &[Entry],
) -> Result<(), JournalStoreError> {
    let kept = journal_of(connection).await?;
    let mut newest = kept.as_ref().map(|(_, span)| span.newest);
    match kept {
        Some((kept, _)) => is_the_one(kept, journal)?,
        None => {
            let made = connection.execute(
                "INSERT INTO journal_book (id, journal) VALUES (?1, ?2)",
                (ROW, journal.as_str()),
            );
            made.await.map_err(failed)?;
        }
    }
    for entry in entries {
        let row = kept_entry::write(entry).map_err(not_writable(entry.number))?;
        let number = column(entry.number)?;
        if newest.is_none_or(|newest| entry.number > newest) {
            let kept = connection.execute(
                "INSERT INTO journal_entries (number, at, entry) VALUES (?1, ?2, ?3)",
                (number, row.at, row.entry),
            );
            kept.await.map_err(failed)?;
            newest = Some(entry.number);
            continue;
        }
        let query = "SELECT number, at, entry FROM journal_entries WHERE number = ?1";
        let before = match first_row(connection, query, [number])
            .await
            .map_err(failed)?
        {
            Some(before) => entry_row(&before)?,
            None => None,
        };
        if before != Some(row) {
            return Err(JournalStoreError::NumberGiven {
                number: entry.number,
            });
        }
    }
    Ok(())
}

async fn cut(
    connection: &Connection,
    journal: &JournalId,
    keep: Keep,
    now: Timestamp,
) -> Result<Cut, JournalStoreError> {
    let Some((kept, span)) = journal_of(connection).await? else {
        return Ok(Cut::Done);
    };
    is_the_one(kept, journal)?;
    let query = "SELECT number, at FROM journal_entries ORDER BY number LIMIT ?1";
    let rows = connection.query(query, [limit(CUT_AT_ONCE)]).await;
    let mut rows = rows.map_err(failed)?;
    let mut piece = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        piece.push((number(&row)?, moment(&row)?));
    }
    drop(rows);
    let is_full = piece.len() == CUT_AT_ONCE;
    let last_of_piece = piece.last().map(|(number, _)| *number);
    let Some(last) = keep.cut_through(piece, span.newest, now) else {
        return Ok(Cut::Done);
    };
    let query = "DELETE FROM journal_entries WHERE number <= ?1";
    let gone = connection.execute(query, [column(last)?]).await;
    gone.map_err(failed)?;
    Ok(if is_full && Some(last) == last_of_piece {
        Cut::MoreMayGo
    } else {
        Cut::Done
    })
}

impl JournalStore for SqliteJournalStore {
    async fn load(&self, tail: usize) -> Result<Option<KeptJournal>, JournalStoreError> {
        let done = self.database.read(async move |connection| {
            // What is read belongs together, whatever is written meanwhile.
            let transaction = connection.transaction().await.map_err(failed)?;
            let Some((id, span)) = journal_of(&transaction).await? else {
                return Ok(None);
            };
            let last = "ORDER BY number DESC LIMIT ?1";
            let mut tail = entries(&transaction, last, vec![limit(tail)]).await?;
            tail.reverse();
            transaction.commit().await.map_err(failed)?;
            Ok(Some(KeptJournal { id, span, tail }))
        });
        done.await.map_err(failed)?
    }

    async fn append(
        &self,
        journal: &JournalId,
        entries: &[Entry],
    ) -> Result<(), JournalStoreError> {
        if entries.is_empty() {
            return Ok(());
        }
        let (journal, entries) = (journal.clone(), entries.to_vec());
        let done = self.database.write(async move |connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(failed)?;
            let kept = keep(&transaction, &journal, &entries).await;
            let ended = match kept {
                Ok(()) => transaction.commit().await,
                Err(_) => transaction.rollback().await,
            };
            kept.and(ended.map_err(failed))
        });
        done.await.map_err(failed)?
    }

    async fn page(
        &self,
        journal: &JournalId,
        after: Option<EntryNumber>,
        most: usize,
    ) -> Result<Option<Page>, JournalStoreError> {
        let journal = journal.clone();
        let done = self.database.read(async move |connection| {
            // As in `load`.
            let transaction = connection.transaction().await.map_err(failed)?;
            let Some((kept, span)) = journal_of(&transaction).await? else {
                return Ok(None);
            };
            is_the_one(kept, &journal)?;
            // Nothing comes after a number that the database cannot hold.
            let after = after.map_or(0, |after| column(after).unwrap_or(i64::MAX));
            let next = "WHERE number > ?1 ORDER BY number LIMIT ?2";
            let entries = entries(&transaction, next, vec![after, limit(most)]).await?;
            transaction.commit().await.map_err(failed)?;
            Ok(Some(Page { entries, span }))
        });
        done.await.map_err(failed)?
    }

    async fn cut(
        &self,
        journal: &JournalId,
        keep: Keep,
        now: Timestamp,
    ) -> Result<Cut, JournalStoreError> {
        let journal = journal.clone();
        let done = self.database.write(async move |connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(failed)?;
            let cut = cut(&transaction, &journal, keep, now).await;
            let ended = match cut {
                Ok(_) => transaction.commit().await,
                Err(_) => transaction.rollback().await,
            };
            cut.and_then(|cut| ended.map(|()| cut).map_err(failed))
        });
        done.await.map_err(failed)?
    }
}

#[cfg(test)]
mod tests {
    use komrade_journal::{Happened, JournalStores, Kind};
    use komrade_journal_conformance::StoreUnderTest;
    use tempfile::TempDir;

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    /// An archive in a temporary directory of its own.
    struct InArchive {
        archive: SqliteArchive,
        directory: TempDir,
    }

    impl InArchive {
        async fn write(&self, statement: &str) {
            let connection = self.store().database.connect().expect("a connection");
            connection.execute(statement, ()).await.expect("written");
        }
    }

    impl StoreUnderTest for InArchive {
        type Store = SqliteJournalStore;

        async fn new() -> Self {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let database = directory.path().join("archive.db");
            let archive = SqliteArchive::open(database).await.expect("it opens");
            Self { archive, directory }
        }

        fn store(&self) -> &SqliteJournalStore {
            self.archive.journal()
        }

        async fn damage(&self, number: EntryNumber) {
            let damage =
                format!("UPDATE journal_entries SET entry = x'00' WHERE number = {number}");
            self.write(&damage).await;
        }
    }

    fn journal() -> JournalId {
        JournalId::new("7f3a9c").unwrap()
    }

    fn entry(number: u64) -> Entry {
        Entry {
            number: EntryNumber::new(number.try_into().unwrap()),
            at: Timestamp::UNIX_EPOCH,
            happened: Happened {
                actor: None,
                subject: None,
                kind: Kind::ChangeLeft,
            },
        }
    }

    #[tokio::test]
    async fn the_journal_in_the_archive_passes_what_every_store_of_it_does() {
        komrade_journal_conformance::check::<InArchive>().await;
    }

    #[tokio::test]
    async fn no_read_and_no_save_of_the_journal_holds_up_the_thread_that_waits_for_it() {
        let kept = InArchive::new().await;
        let store = kept.store();
        let database = &store.database;
        let (journal, entries) = (journal(), [entry(1), entry(2)]);

        let saved = store.append(&journal, &entries);
        let saved = while_the_disk_stands_still(database, saved).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load(2)).await;
        assert!(loaded.is_ok_and(|it| it.is_some_and(|it| it.tail.len() == 2)));
        let page = while_the_disk_stands_still(database, store.page(&journal, None, 2)).await;
        assert!(page.is_ok_and(|it| it.is_some_and(|it| it.entries.len() == 2)));
        let cut = store.cut(&journal, Keep::default(), Timestamp::UNIX_EPOCH);
        let cut = while_the_disk_stands_still(database, cut).await;
        assert_eq!(cut, Ok(Cut::Done));
    }

    #[tokio::test]
    async fn the_journal_is_there_once_the_archive_is_opened_again() {
        let InArchive { archive, directory } = InArchive::new().await;
        let entries = [entry(1), entry(2)];
        archive
            .journal()
            .append(&journal(), &entries)
            .await
            .unwrap();
        let before = archive.journal().load(10).await;
        drop(archive);

        let again = SqliteArchive::open(directory.path().join("archive.db")).await;

        let kept = again.expect("it opens").journal().load(10).await;
        assert!(matches!(&kept, Ok(Some(kept)) if kept.tail.len() == 2));
        assert_eq!(kept, before);
    }

    #[tokio::test]
    async fn a_journal_without_its_id_or_its_last_number_is_damaged_and_never_a_new_one() {
        for damage in [
            "DELETE FROM journal_book",
            "UPDATE journal_book SET journal = 'not an ID'",
            "UPDATE journal_book SET journal = x'00'",
            "DELETE FROM journal_entries",
        ] {
            let kept = InArchive::new().await;
            let store = kept.store();
            store.append(&journal(), &[entry(1)]).await.unwrap();

            kept.write(damage).await;

            let is_damaged =
                |error: &JournalStoreError| matches!(error, JournalStoreError::Unreadable { .. });
            assert!(
                store.load(1).await.is_err_and(|it| is_damaged(&it)),
                "{damage}"
            );
            let page = store.page(&journal(), None, 1).await;
            assert!(page.is_err_and(|it| is_damaged(&it)), "{damage}");
            let appended = store.append(&journal(), &[entry(2)]).await;
            assert!(appended.is_err_and(|it| is_damaged(&it)), "{damage}");
            let cut = store
                .cut(&journal(), Keep::default(), Timestamp::UNIX_EPOCH)
                .await;
            assert!(cut.is_err_and(|it| is_damaged(&it)), "{damage}");
        }
    }

    /// The way out of a damaged journal, as the daemon and the spec tell it.
    #[tokio::test]
    async fn a_damaged_journal_whose_tables_are_emptied_begins_anew() {
        let kept = InArchive::new().await;
        let store = kept.store();
        store.append(&journal(), &[entry(7)]).await.unwrap();
        kept.write("UPDATE journal_book SET journal = 'not an ID'")
            .await;

        kept.write("DELETE FROM journal_book").await;
        kept.write("DELETE FROM journal_entries").await;

        assert_eq!(store.load(1).await, Ok(None));
        let fresh = JournalId::new("c81e02").unwrap();
        store.append(&fresh, &[entry(1)]).await.unwrap();
        let loaded = store.load(1).await.unwrap().expect("a journal");
        assert_eq!(loaded.id, fresh);
    }

    #[tokio::test]
    async fn what_is_read_belongs_together_while_somebody_writes() {
        let kept = InArchive::new().await;
        let store = kept.store();
        store.append(&journal(), &[entry(1)]).await.unwrap();

        let written = async {
            for number in 2..=50 {
                store.append(&journal(), &[entry(number)]).await.unwrap();
            }
        };
        let read = async {
            for _ in 0..50 {
                let loaded = store.load(10).await.unwrap().expect("a journal");
                let last = loaded.tail.last().map(KeptEntry::number);
                assert_eq!(last, Some(loaded.span.newest));
                tokio::task::yield_now().await;
            }
        };
        tokio::join!(written, read);
    }
}
