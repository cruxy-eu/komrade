//! The ticket domain: standalone units of work placed in a workflow phase.
//!
//! A ticket is intentionally minimal — no attached session, no workspace.
//! Its `state` is a run-state that will later be derived from an attached agent
//! session rather than stored directly.

pub mod repository;

pub use komrade_kernel::{PhaseId, TicketId};
pub use repository::{TicketRepository, TicketRepositoryError};

use serde::{Deserialize, Serialize};

/// Run-state of a ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: TicketId,
    /// Which workflow phase the ticket sits in.
    pub phase: PhaseId,
    pub title: String,
    /// Free text; a future agent session's prompt draws from this.
    pub description: String,
    pub state: TicketState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_state_running_predicate() {
        assert!(TicketState::Running.is_running());
        assert!(!TicketState::Idle.is_running());
        assert!(!TicketState::Paused.is_running());
    }

    #[test]
    fn ticket_roundtrips_through_json() {
        let ticket = Ticket {
            id: TicketId::from("seed-1"),
            phase: PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
            state: TicketState::Idle,
        };
        let json = serde_json::to_string(&ticket).unwrap();
        let back: Ticket = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ticket);
    }
}
