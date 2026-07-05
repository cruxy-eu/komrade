use komrade_kernel::{PhaseId, TicketId};
use serde::{Deserialize, Serialize};

/// A ticket's run-state on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TicketStateDto {
    Idle,
    Running,
    Paused,
}

impl TicketStateDto {
    pub fn is_running(&self) -> bool {
        matches!(self, TicketStateDto::Running)
    }
}

/// A ticket as shown in listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketSummary {
    pub id: TicketId,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
    pub state: TicketStateDto,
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
            state: TicketStateDto::Idle,
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: TicketSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }
}
