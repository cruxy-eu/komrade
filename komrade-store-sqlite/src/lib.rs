//! A [`TicketRepository`] backed by an embedded Turso (libSQL/SQLite) database.
//!
//! Tickets live in a single `tickets` table with every column stored as TEXT;
//! `state` is a lowercase string (`idle` / `running` / `paused`).

use komrade_kernel::{PhaseId, TicketId};
use komrade_ticket::{Ticket, TicketRepository, TicketRepositoryError, TicketState};
use turso::{Builder, Connection};

/// A ticket store over an embedded Turso database.
pub struct SqliteTicketRepository {
    conn: Connection,
}

impl SqliteTicketRepository {
    /// Open (or create) the database at `path` and ensure the schema exists.
    ///
    /// Pass `":memory:"` for an ephemeral database (used in tests).
    pub async fn open(path: &str) -> Result<Self, TicketRepositoryError> {
        let db = Builder::new_local(path)
            .build()
            .await
            .map_err(backend)?;
        let conn = db.connect().map_err(backend)?;
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS tickets (
                id          TEXT PRIMARY KEY,
                phase       TEXT NOT NULL,
                title       TEXT NOT NULL,
                description TEXT NOT NULL,
                state       TEXT NOT NULL
            )"#,
            (),
        )
        .await
        .map_err(backend)?;
        Ok(Self { conn })
    }
}

impl TicketRepository for SqliteTicketRepository {
    async fn list(&self) -> Result<Vec<Ticket>, TicketRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, phase, title, description, state FROM tickets",
                (),
            )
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
                "SELECT id, phase, title, description, state FROM tickets WHERE id = ?1",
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
                "INSERT INTO tickets (id, phase, title, description, state) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    ticket.id.as_str().to_string(),
                    ticket.phase.as_str().to_string(),
                    ticket.title,
                    ticket.description,
                    state_to_str(ticket.state).to_string(),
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

    async fn set_state(
        &self,
        id: &TicketId,
        state: TicketState,
    ) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute(
                "UPDATE tickets SET state = ?1 WHERE id = ?2",
                (state_to_str(state).to_string(), id.as_str().to_string()),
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

/// Map any Turso error into a backend error.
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
fn row_to_ticket(row: &turso::Row) -> Result<Ticket, TicketRepositoryError> {
    Ok(Ticket {
        id: TicketId::from(text(row, 0)?),
        phase: PhaseId::from(text(row, 1)?),
        title: text(row, 2)?,
        description: text(row, 3)?,
        state: state_from_str(&text(row, 4)?)?,
    })
}

fn state_to_str(state: TicketState) -> &'static str {
    match state {
        TicketState::Idle => "idle",
        TicketState::Running => "running",
        TicketState::Paused => "paused",
    }
}

fn state_from_str(s: &str) -> Result<TicketState, TicketRepositoryError> {
    match s {
        "idle" => Ok(TicketState::Idle),
        "running" => Ok(TicketState::Running),
        "paused" => Ok(TicketState::Paused),
        other => Err(TicketRepositoryError::Backend(format!(
            "unknown ticket state {other:?}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seeded() -> SqliteTicketRepository {
        let repo = SqliteTicketRepository::open(":memory:").await.unwrap();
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
        assert_eq!(got.state, TicketState::Idle);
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
    async fn set_state_changes_state() {
        let repo = seeded().await;
        repo.set_state(&TicketId::from("t1"), TicketState::Running)
            .await
            .unwrap();
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.state, TicketState::Running);
    }

    #[tokio::test]
    async fn remove_deletes() {
        let repo = seeded().await;
        repo.remove(&TicketId::from("t1")).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }
}
