use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

/// A session as shown in listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: SessionId,
    pub branch: String,
    pub prompt: String,
    /// Creation time, RFC 3339.
    pub created_at: String,
    pub is_stale: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_summary_roundtrip() {
        let summary = SessionSummary {
            id: SessionId::from("a1b2c3d4"),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        };
        let json = serde_json::to_string(&summary).unwrap();
        assert_eq!(
            json,
            r#"{"id":"a1b2c3d4","branch":"feat/login","prompt":"add login form","created_at":"2026-06-25T14:32:00Z","is_stale":false}"#
        );
        let back: SessionSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }
}
