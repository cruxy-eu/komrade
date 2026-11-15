use serde::{Deserialize, Serialize};

/// Response body for the `GET /health` endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub activity: DaemonActivity,
    /// Whether the daemon asks GitHub for pull requests on its own while it
    /// is active. When not, it asks once each time someone starts reading
    /// the overview. A daemon that does not say polls.
    #[serde(default = "HealthResponse::default_github_polling")]
    pub github_polling: bool,
}

impl HealthResponse {
    fn default_github_polling() -> bool {
        true
    }
}

/// What to change about the daemon's polling; what is left out stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PollingRequest {
    /// `true` starts polling now, as a read of the overview would; `false`
    /// stops it until the overview is read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    /// Whether to ask GitHub for pull requests on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<bool>,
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

    #[test]
    fn a_polling_request_names_only_what_changes() {
        let request = PollingRequest {
            github: Some(false),
            ..PollingRequest::default()
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"github":false}"#);
        assert_eq!(
            serde_json::from_str::<PollingRequest>(r#"{"running":true}"#).unwrap(),
            PollingRequest {
                running: Some(true),
                github: None,
            }
        );
    }
}
