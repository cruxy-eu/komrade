use serde::{Deserialize, Serialize};

/// Real-time events streamed to the console over SSE (`GET /api/events`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConsoleEvent {
    /// A session was removed.
    SessionRemoved { id: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_removed_roundtrip() {
        let event = ConsoleEvent::SessionRemoved {
            id: "a1b2c3d4".to_string(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, r#"{"type":"session_removed","id":"a1b2c3d4"}"#);
        let back: ConsoleEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }
}
