//! The persistence port for tickets.
//!
//! The domain owns the trait; storage backends (e.g. `komrade-store-sqlite`)
//! implement it. Methods return `impl Future + Send` to match the codebase's
//! established async-trait style and to keep the futures usable behind the
//! api-server's `+ Send` handler bounds.

use std::future::Future;

use komrade_kernel::{PhaseId, TicketId};

use crate::{Ticket, TicketState};

/// An error raised by a [`TicketRepository`].
#[derive(Debug, thiserror::Error)]
pub enum TicketRepositoryError {
    /// The storage backend failed (I/O, query, decode).
    #[error("ticket store backend error: {0}")]
    Backend(String),

    /// No ticket with the given id exists.
    #[error("ticket not found")]
    NotFound,
}

/// Storage of tickets.
pub trait TicketRepository: Send + Sync {
    /// Every ticket, unordered.
    fn list(&self) -> impl Future<Output = Result<Vec<Ticket>, TicketRepositoryError>> + Send;

    /// One ticket by id, if present.
    fn get(
        &self,
        id: &TicketId,
    ) -> impl Future<Output = Result<Option<Ticket>, TicketRepositoryError>> + Send;

    /// Insert a new ticket.
    fn create(
        &self,
        ticket: Ticket,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Move a ticket into a different phase.
    fn move_to(
        &self,
        id: &TicketId,
        phase: PhaseId,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Set a ticket's run-state.
    fn set_state(
        &self,
        id: &TicketId,
        state: TicketState,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Delete a ticket.
    fn remove(
        &self,
        id: &TicketId,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;
}
