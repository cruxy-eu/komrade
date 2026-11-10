use serde::{Deserialize, Serialize};

/// Response body for the `GET /health` endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub activity: DaemonActivity,
}

/// Whether the daemon keeps what it knows about the machine fresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DaemonActivity {
    /// Someone read the overview lately, so the daemon refreshes it.
    Active,
    /// Nobody reads the overview, so the daemon refreshes nothing.
    Idle,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_response_roundtrip() {
        let resp = HealthResponse {
            status: "ok".to_string(),
            activity: DaemonActivity::Idle,
        };
        let json = serde_json::to_string(&resp).unwrap();
        assert_eq!(json, r#"{"status":"ok","activity":"idle"}"#);
        let back: HealthResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }
}
