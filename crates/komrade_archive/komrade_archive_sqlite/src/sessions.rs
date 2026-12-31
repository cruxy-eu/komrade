//! The records of the sessions of this machine, in the table `sessions`: one row for each session.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use komrade_kernel::SessionName;
use komrade_session::{Place, Session, SessionId, SessionStore, SessionStoreError};
use turso::transaction::TransactionBehavior;
use turso::{Connection, Row};

use crate::connection::SharedDatabase;
use crate::kept_session;

/// [`SessionStore`] in the database of the archive: one row for each session.
///
/// A save replaces its row whole, in one statement. A row that this build cannot read is left out, and logged once.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteSessionStore {
    database: SharedDatabase,
    /// The IDs of the rows that were logged: the sessions are loaded again and again.
    logged: Arc<Mutex<BTreeSet<String>>>,
}

impl SqliteSessionStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self {
            database,
            logged: Arc::default(),
        }
    }

    /// Whether the row of `id` was not logged before. It counts as logged from now on.
    fn is_first_log_of(&self, id: &str) -> bool {
        let mut logged = self.logged.lock().unwrap_or_else(PoisonError::into_inner);
        logged.insert(id.to_owned())
    }
}

fn failed(reason: impl ToString) -> SessionStoreError {
    SessionStoreError {
        reason: reason.to_string(),
    }
}

/// Keeps `session`, over the connection or in the transaction that `connection` is.
async fn save(connection: &Connection, session: &Session) -> Result<(), SessionStoreError> {
    let root = kept_session::write(session).map_err(failed)?;
    connection
        .execute(
            "INSERT INTO sessions (id, root) VALUES (?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET root = excluded.root",
            [session.id.to_string(), root],
        )
        .await
        .map_err(failed)?;
    Ok(())
}

/// Keeps `sessions`, the newest first as a store loads them, in the transaction that `connection` is. Of two with one
/// ID the newest stays.
pub(crate) async fn take_over(
    connection: &Connection,
    sessions: &[Session],
) -> Result<(), SessionStoreError> {
    for session in sessions.iter().rev() {
        save(connection, session).await?;
    }
    Ok(())
}

impl SessionStore for SqliteSessionStore {
    async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
        let store = self.clone();
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query("SELECT id, root FROM sessions", ())
                .await
                .map_err(failed)?;
            let mut sessions = Vec::new();
            while let Some(row) = rows.next().await.map_err(failed)? {
                let id = text(&row, 0)?;
                let read =
                    text(&row, 1).and_then(|root| kept_session::read(&id, &root).map_err(failed));
                match read {
                    Ok(session) => sessions.push(session),
                    Err(SessionStoreError { reason }) => {
                        if store.is_first_log_of(&id) {
                            tracing::warn!(id, reason, "a session that cannot be read is left out");
                        }
                    }
                }
            }
            sessions.sort_by_key(|session| Reverse(session.created_at));
            Ok(sessions)
        });
        done.await.map_err(failed)?
    }

    async fn ids(&self) -> Result<BTreeSet<SessionId>, SessionStoreError> {
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query("SELECT id FROM sessions", ())
                .await
                .map_err(failed)?;
            let mut ids = BTreeSet::new();
            while let Some(row) = rows.next().await.map_err(failed)? {
                ids.insert(SessionId::from(text(&row, 0)?));
            }
            Ok(ids)
        });
        done.await.map_err(failed)?
    }

    async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let session = session.clone();
        let done = self
            .database
            .write(async move |connection| save(connection, &session).await);
        done.await.map_err(failed)?
    }

    async fn save_place(
        &self,
        id: &SessionId,
        place: &Place,
        renamed: Option<&SessionName>,
    ) -> Result<(), SessionStoreError> {
        let (id, place, renamed) = (id.clone(), place.clone(), renamed.cloned());
        let done = self.database.write(async move |connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .map_err(failed)?;
            let kept = keep_place(&transaction, &id, &place, renamed.as_ref()).await;
            let ended = match kept {
                Ok(()) => transaction.commit().await,
                Err(_) => transaction.rollback().await,
            };
            kept.and(ended.map_err(failed))
        });
        done.await.map_err(failed)?
    }

    async fn remove(&self, id: &SessionId) -> Result<(), SessionStoreError> {
        let id = id.to_string();
        let done = self.database.write(async move |connection| {
            connection
                .execute("DELETE FROM sessions WHERE id = ?1", [id])
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }
}

async fn keep_place(
    connection: &Connection,
    id: &SessionId,
    place: &Place,
    renamed: Option<&SessionName>,
) -> Result<(), SessionStoreError> {
    let root = {
        let mut rows = connection
            .query("SELECT root FROM sessions WHERE id = ?1", [id.to_string()])
            .await
            .map_err(failed)?;
        let mut root = None;
        while let Some(row) = rows.next().await.map_err(failed)? {
            root = Some(text(&row, 0)?);
        }
        root
    };
    let Some(root) = root else {
        return Ok(());
    };
    let session = kept_session::read(id.as_str(), &root).map_err(failed)?;
    let session = Session {
        place: place.clone(),
        name: renamed.cloned().or(session.name),
        ..session
    };
    save(connection, &session).await
}

/// The text in the column `index` of `row`.
fn text(row: &Row, index: usize) -> Result<String, SessionStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    value
        .as_text()
        .cloned()
        .ok_or_else(|| failed("a session is kept as no text"))
}

#[cfg(test)]
mod tests {
    use komrade_session::SessionStores;

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    fn session(id: &str) -> Session {
        Session::builder()
            .id(id)
            .path(format!("/widgets/{id}"))
            .branch("")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build()
    }

    #[tokio::test]
    async fn a_row_that_is_no_session_is_left_out_and_the_others_are_not() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.sessions();
        store.save(&session("one")).await.expect("saved");
        store
            .database
            .connect()
            .expect("a connection")
            .execute("INSERT INTO sessions (id, root) VALUES ('two', '[]')", ())
            .await
            .expect("written");

        assert_eq!(store.load().await, Ok(vec![session("one")]));
        let ids = ["one", "two"].map(SessionId::from);
        assert_eq!(store.ids().await, Ok(ids.into()));
        assert!(!store.clone().is_first_log_of("two"));
        assert!(store.is_first_log_of("one"));
        let refused = store.save_place(&"two".into(), &Place::Free, None).await;
        assert!(refused.is_err());
        assert_eq!(store.save(&session("three")).await, Ok(()));
    }

    #[tokio::test]
    async fn no_read_and_no_save_of_a_session_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.sessions();
        let database = &store.database;
        let one = session("one");

        let saved = while_the_disk_stands_still(database, store.save(&one)).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded, Ok(vec![one.clone()]));
        let ids = while_the_disk_stands_still(database, store.ids()).await;
        assert_eq!(ids, Ok([one.id.clone()].into()));
        let placed = store.save_place(&one.id, &Place::Free, None);
        let placed = while_the_disk_stands_still(database, placed).await;
        assert_eq!(placed, Ok(()));
        let removed = while_the_disk_stands_still(database, store.remove(&one.id)).await;
        assert_eq!(removed, Ok(()));
        assert_eq!(store.load().await, Ok(vec![]));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn places_and_records_that_are_kept_at_once_are_all_kept() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let ids: Vec<String> = (0..20).map(|nth| format!("session-{nth}")).collect();
        for id in &ids {
            archive.sessions().save(&session(id)).await.expect("saved");
        }
        let place = Place::Workspace {
            workspace: "acme/login".parse().expect("an address"),
        };

        let kept: Vec<_> = ids
            .into_iter()
            .map(|id| {
                let (store, place) = (archive.sessions().clone(), place.clone());
                tokio::spawn(async move {
                    store.save(&session(&format!("{id}-more"))).await?;
                    store.save_place(&id.into(), &place, None).await
                })
            })
            .collect();
        for kept in kept {
            assert_eq!(kept.await.expect("it runs"), Ok(()));
        }

        let sessions = archive.sessions().load().await.expect("loaded");
        let placed = sessions.iter().filter(|session| session.place == place);
        assert_eq!((sessions.len(), placed.count()), (40, 20));
    }
}
