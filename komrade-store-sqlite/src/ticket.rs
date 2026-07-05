//! A [`TicketRepository`] over a shared database connection.
//!
//! Run-state is deliberately not persisted: it is derived from a ticket's
//! attached agent session, so a loaded ticket starts [`TicketState::Idle`]
//! until a session says otherwise.

use std::sync::Arc;

use komrade_kernel::{PhaseId, TicketId};
use komrade_ticket::{Ticket, TicketRepository, TicketRepositoryError, TicketState};
use turso::Connection;

/// A ticket repository sharing a [`SqliteStore`](crate::SqliteStore)'s connection.
#[derive(Clone)]
pub struct SqliteTicketRepository {
    conn: Arc<Connection>,
}

impl SqliteTicketRepository {
    /// Construct a repository over `conn`. Called by the store.
    pub(crate) fn new(conn: Arc<Connection>) -> Self {
        Self { conn }
    }
}

impl TicketRepository for SqliteTicketRepository {
    async fn list(&self) -> Result<Vec<Ticket>, TicketRepositoryError> {
        let mut rows = self
            .conn
            .query("SELECT id, phase, title, description FROM tickets", ())
            .await
            .map_err(backend)?;
        let mut tickets = Vec::new();
        while let Some(row) = rows.next().await.map_err(backend)? {
            tickets.push(row_to_ticket(&row)?);
        }
        Ok(tickets)
    }

    async fn get(&self, id: &TicketId) -> Result<Option<Ticket>, TicketRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, phase, title, description FROM tickets WHERE id = ?1",
                [id.as_str()],
            )
            .await
            .map_err(backend)?;
        match rows.next().await.map_err(backend)? {
            Some(row) => Ok(Some(row_to_ticket(&row)?)),
            None => Ok(None),
        }
    }

    async fn create(&self, ticket: Ticket) -> Result<(), TicketRepositoryError> {
        self.conn
            .execute(
                "INSERT INTO tickets (id, phase, title, description) VALUES (?1, ?2, ?3, ?4)",
                (
                    ticket.id.as_str().to_string(),
                    ticket.phase.as_str().to_string(),
                    ticket.title,
                    ticket.description,
                ),
            )
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn move_to(&self, id: &TicketId, phase: PhaseId) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute(
                "UPDATE tickets SET phase = ?1 WHERE id = ?2",
                (phase.as_str().to_string(), id.as_str().to_string()),
            )
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }

    async fn remove(&self, id: &TicketId) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute("DELETE FROM tickets WHERE id = ?1", [id.as_str()])
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }
}

/// Map any database error into a backend error.
fn backend(err: turso::Error) -> TicketRepositoryError {
    TicketRepositoryError::Backend(err.to_string())
}

/// `NotFound` when a write touched no rows, otherwise `Ok`.
fn ensure_found(affected: u64) -> Result<(), TicketRepositoryError> {
    if affected == 0 {
        Err(TicketRepositoryError::NotFound)
    } else {
        Ok(())
    }
}

/// Read a text column, erroring if it is missing or not text.
fn text(row: &turso::Row, idx: usize) -> Result<String, TicketRepositoryError> {
    row.get_value(idx)
        .map_err(backend)?
        .as_text()
        .cloned()
        .ok_or_else(|| TicketRepositoryError::Backend(format!("column {idx} is not text")))
}

/// Rebuild a [`Ticket`] from a result row.
///
/// Run-state is not stored, so it comes back [`TicketState::Idle`]; a live
/// session is what promotes it to running/paused, not the database.
fn row_to_ticket(row: &turso::Row) -> Result<Ticket, TicketRepositoryError> {
    Ok(Ticket {
        id: TicketId::from(text(row, 0)?),
        phase: PhaseId::from(text(row, 1)?),
        title: text(row, 2)?,
        description: text(row, 3)?,
        state: TicketState::Idle,
    })
}

#[cfg(test)]
mod tests {
    use komrade_ticket::TicketRepository;

    use crate::SqliteStore;

    use super::*;

    async fn seeded() -> SqliteTicketRepository {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let repo = store.tickets();
        repo.create(Ticket {
            id: TicketId::from("t1"),
            phase: PhaseId::new("backlog"),
            title: "First".into(),
            description: "desc".into(),
            state: TicketState::Idle,
        })
        .await
        .unwrap();
        repo
    }

    #[tokio::test]
    async fn create_then_list_and_get() {
        let repo = seeded().await;
        let all = repo.list().await.unwrap();
        assert_eq!(all.len(), 1);
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.title, "First");
        assert_eq!(got.phase, PhaseId::new("backlog"));
    }

    #[tokio::test]
    async fn get_missing_is_none() {
        let repo = seeded().await;
        assert!(repo.get(&TicketId::from("nope")).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn move_to_changes_phase() {
        let repo = seeded().await;
        repo.move_to(&TicketId::from("t1"), PhaseId::new("coding"))
            .await
            .unwrap();
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.phase, PhaseId::new("coding"));
    }

    #[tokio::test]
    async fn two_repositories_share_one_connection() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let writer = store.tickets();
        let reader = store.tickets();
        writer
            .create(Ticket {
                id: TicketId::from("shared"),
                phase: PhaseId::new("backlog"),
                title: "Shared".into(),
                description: String::new(),
                state: TicketState::Idle,
            })
            .await
            .unwrap();
        // The second repository sees the first's write: same connection, same db.
        assert!(
            reader
                .get(&TicketId::from("shared"))
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn remove_deletes() {
        let repo = seeded().await;
        repo.remove(&TicketId::from("t1")).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }
}
