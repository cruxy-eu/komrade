use crate::{IssueNumber, IssueTitle, PhaseId, SessionId};
use serde::{Deserialize, Serialize};

/// A real-time event describing a change to komrade state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A session was removed.
    SessionRemoved { id: SessionId },
    /// The overview changed; read it again.
    OverviewChanged,
    /// An issue was created.
    IssueCreated {
        number: IssueNumber,
        phase: PhaseId,
        title: IssueTitle,
        description: String,
        enabled: bool,
    },
    /// An issue moved into another phase.
    IssueMoved {
        number: IssueNumber,
        phase: PhaseId,
        enabled: bool,
    },
    /// An issue was enabled or disabled.
    IssueEnabledChanged { number: IssueNumber, enabled: bool },
    /// An issue was deleted: gone (`removed`), or waiting to be cleaned up.
    IssueDeleted {
        number: IssueNumber,
        #[serde(default)]
        removed: bool,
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
    fn overview_changed_roundtrip() {
        let json = serde_json::to_string(&Event::OverviewChanged).unwrap();
        assert_eq!(json, r#"{"type":"overview_changed"}"#);
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Event::OverviewChanged);
    }

    #[test]
    fn issue_created_roundtrip() {
        let event = Event::IssueCreated {
            number: IssueNumber::from(7),
            phase: PhaseId::new("backlog"),
            title: IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
            enabled: false,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"issue_created","number":7,"phase":"backlog","title":"Add dark mode","description":"Respect the system preference.","enabled":false}"#
        );
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }

    #[test]
    fn issue_lifecycle_events_roundtrip() {
        let events = [
            (
                Event::IssueMoved {
                    number: IssueNumber::from(7),
                    phase: PhaseId::new("coding"),
                    enabled: true,
                },
                r#"{"type":"issue_moved","number":7,"phase":"coding","enabled":true}"#,
            ),
            (
                Event::IssueEnabledChanged {
                    number: IssueNumber::from(7),
                    enabled: false,
                },
                r#"{"type":"issue_enabled_changed","number":7,"enabled":false}"#,
            ),
            (
                Event::IssueDeleted {
                    number: IssueNumber::from(7),
                    removed: true,
                },
                r#"{"type":"issue_deleted","number":7,"removed":true}"#,
            ),
        ];
        for (event, expected) in events {
            let json = serde_json::to_string(&event).unwrap();
            assert_eq!(json, expected);
            let back: Event = serde_json::from_str(&json).unwrap();
            assert_eq!(back, event);
        }
    }
}
