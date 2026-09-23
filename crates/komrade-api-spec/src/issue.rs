use crate::{IssueNumber, IssueTitle, PhaseId};
use serde::{Deserialize, Serialize};

/// An issue as shown in listings.
///
/// The wire form of a persistent issue; run-state is not here — that is a
/// board/ticket concern the console derives, not part of the record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IssueSummary {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: IssueTitle,
    pub description: String,
    /// Whether the issue should be worked on in its phase.
    #[serde(default)]
    pub enabled: bool,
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

/// Request body for `POST /api/issues/start`: start work on something new.
///
/// The server places the issue in the workflow's entry phase, enabled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartIssueRequest {
    pub title: String,
    #[serde(default)]
    pub description: String,
}

/// Request body for `POST /api/issues/{number}/move`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveIssueRequest {
    pub phase: PhaseId,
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
            title: IssueTitle::new("Add dark mode").unwrap(),
            description: "Respect the system preference.".into(),
            enabled: true,
        };
        let json = serde_json::to_string(&summary).unwrap();
        assert_eq!(
            json,
            r#"{"number":1,"phase":"backlog","title":"Add dark mode","description":"Respect the system preference.","enabled":true}"#
        );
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
