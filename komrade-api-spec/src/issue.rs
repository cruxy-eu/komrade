use komrade_kernel::{IssueNumber, PhaseId};
use serde::{Deserialize, Serialize};

/// An issue as shown in listings.
///
/// The wire form of a persistent issue; run-state is not here — that is a
/// board/ticket concern the console derives, not part of the record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueSummary {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
}

/// Request body for `POST /api/issues`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateIssueRequest {
    pub title: String,
    pub description: String,
    /// Target phase; the server defaults to `backlog` when absent.
    #[serde(default)]
    pub phase: Option<PhaseId>,
}

/// Response body for `GET /api/issues`.
///
/// Wraps the list in an object rather than returning a bare top-level JSON
/// array, leaving room to add fields (paging, totals) without a breaking change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListIssuesResponse {
    pub issues: Vec<IssueSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_summary_roundtrip() {
        let summary = IssueSummary {
            number: IssueNumber::from(1),
            phase: PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: IssueSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }

    #[test]
    fn create_issue_request_defaults_phase_to_none() {
        let req: CreateIssueRequest =
            serde_json::from_str(r#"{"title":"T","description":"D"}"#).unwrap();
        assert_eq!(req.phase, None);
    }
}
