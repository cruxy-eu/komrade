//! The tickets domain: standalone units of work placed in a workflow phase.
//!
//! A ticket is intentionally minimal — no attached session, no workspace. Its
//! `state` is a mock run-state for now; it will later be *derived* from an
//! attached agent session rather than stored directly.

pub mod states;

pub use komrade_kernel::TicketId;

use crate::app::features::workflow::PhaseId;

/// Mock run-state of a ticket.
///
/// Placeholder until run-state is derived from attached agent sessions; a
/// ticket does not carry those yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketState {
    Idle,
    Running,
    Paused,
}

impl TicketState {
    pub fn is_running(self) -> bool {
        matches!(self, TicketState::Running)
    }
}

/// A single ticket.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    pub id: TicketId,
    /// Which workflow phase the ticket sits in.
    pub phase: PhaseId,
    pub title: String,
    /// Free text; a future agent session's prompt draws from this.
    pub description: String,
    pub state: TicketState,
}
