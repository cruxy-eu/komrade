use komrade_kernel::{PhaseId, TicketId};
use serde::{Deserialize, Serialize};

/// A ticket's run-state on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TicketState {
    Idle,
    Running,
    Paused,
}

impl TicketState {
    pub fn is_running(&self) -> bool {
        matches!(self, TicketState::Running)
    }
}

/// A ticket as shown in listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketSummary {
    pub id: TicketId,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
    pub state: TicketState,
}

/// Response body for `GET /api/tickets`.
///
/// Wraps the list in an object rather than returning a bare top-level JSON
/// array, leaving room to add fields (paging, totals) without a breaking change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListTicketsResponse {
    pub tickets: Vec<TicketSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_summary_roundtrip() {
        let summary = TicketSummary {
            id: TicketId::from("seed-1"),
            phase: PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
            state: TicketState::Idle,
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: TicketSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }
}
