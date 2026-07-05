use komrade_kernel::{IssueNumber, IssueTitle, PhaseId, SessionId};
use serde::{Deserialize, Serialize};

/// A real-time event describing a change to komrade state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A session was removed.
    SessionRemoved { id: SessionId },
    /// An issue was created.
    IssueCreated {
        number: IssueNumber,
        phase: PhaseId,
        title: IssueTitle,
        description: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_removed_roundtrip() {
        let event = Event::SessionRemoved {
            id: SessionId::from("a1b2c3d4"),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, r#"{"type":"session_removed","id":"a1b2c3d4"}"#);
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }

    #[test]
    fn issue_created_roundtrip() {
        let event = Event::IssueCreated {
            number: komrade_kernel::IssueNumber::from(7),
            phase: komrade_kernel::PhaseId::new("backlog"),
            title: komrade_kernel::IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"issue_created","number":7,"phase":"backlog","title":"Add dark mode","description":"Respect the system preference."}"#
        );
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }
}
