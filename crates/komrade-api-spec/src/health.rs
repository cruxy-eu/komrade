use serde::{Deserialize, Serialize};

/// Response body for the `GET /health` endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub activity: DaemonActivity,
    /// Whether the daemon was last told to poll GitHub. One that does not
    /// say was.
    #[serde(default = "HealthResponse::default_github_polling")]
    pub github_polling: bool,
}

impl HealthResponse {
    fn default_github_polling() -> bool {
        true
    }
}

/// What the daemon was last told to be. It does the same in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DaemonActivity {
    /// It started, or was told to start, lately.
    Active,
    /// That was a while ago, or it was told to stop.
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
            github_polling: false,
        };
        let json = serde_json::to_string(&resp).unwrap();
        assert_eq!(
            json,
            r#"{"status":"ok","activity":"idle","github_polling":false}"#
        );
        let back: HealthResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }

    #[test]
    fn a_daemon_that_does_not_say_polls_github() {
        let health: HealthResponse =
            serde_json::from_str(r#"{"status":"ok","activity":"active"}"#).unwrap();
        assert!(health.github_polling);
    }
}
