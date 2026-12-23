use crate::fmt::checks::{collect_check_columns, format_check_column};
use crate::fmt::output::Output;
use crate::fmt::table::Table;
use komrade_machine::client::SessionEntry;
use komrade_machine::status::{CheckResult, CheckStatus, StatusValue};
use komrade_machine::{Directory, Session, SessionOnMachine};
use serde::Serialize;
use std::path::PathBuf;

impl Output for [SessionEntry] {
    const KIND: &'static str = "sessions";
    type Record = SessionRecord;

    fn table(&self) -> Table {
        let check_columns = collect_check_columns(self);

        let mut headers = vec!["ID", "PATH", "BRANCH", "STATUS", "PROMPT"];
        let check_headers: Vec<String> = check_columns.iter().map(|id| id.to_uppercase()).collect();
        for h in &check_headers {
            headers.push(h);
        }

        let mut table = Table::new().headers(headers);
        for entry in self {
            let session = &entry.session;
            let status = match SessionStatus::of(session) {
                SessionStatus::Ok => "ok",
                SessionStatus::Stale => "stale",
                SessionStatus::Unreachable => "unreachable",
            };

            let mut row = vec![
                session.short_id().to_string(),
                session.short_path(),
                session.branch.clone(),
                status.to_string(),
                format!("\"{}\"", session.prompt),
            ];
            for col in &check_columns {
                row.push(format_check_column(&entry.checks, col));
            }

            table = table.row(row);
        }
        table
    }

    fn records(&self) -> Vec<SessionRecord> {
        self.iter().map(SessionRecord::from).collect()
    }

    fn names(&self) -> Vec<String> {
        self.iter()
            .map(|entry| entry.session.id.as_str().to_string())
            .collect()
    }
}

/// A session as `komrade session list -o json` prints it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionRecord {
    pub id: String,
    pub path: PathBuf,
    pub branch: String,
    pub status: SessionStatus,
    pub prompt: String,
    pub created_at: String,
    pub tmux_session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub checks: Vec<CheckRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Ok,
    Stale,
    /// Its directory cannot be looked at now, and may be there still.
    Unreachable,
}

impl SessionStatus {
    fn of(session: &Session) -> Self {
        match session.directory() {
            Directory::There => Self::Ok,
            Directory::Gone => Self::Stale,
            Directory::Unreachable { .. } => Self::Unreachable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckRecord {
    pub id: String,
    pub status: CheckStatusRecord,
    pub value: CheckValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatusRecord {
    Ok,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CheckValue {
    Int(i64),
    Text(String),
    Bool(bool),
    Diff {
        lines_added: u32,
        lines_removed: u32,
    },
}

impl From<&SessionEntry> for SessionRecord {
    fn from(entry: &SessionEntry) -> Self {
        let session = &entry.session;
        let status = SessionStatus::of(session);
        Self {
            id: session.id.as_str().to_string(),
            path: session.path.clone(),
            branch: session.branch.clone(),
            status,
            prompt: session.prompt.clone(),
            created_at: session.created_at.to_rfc3339(),
            tmux_session: session.terminal().to_string(),
            source_path: session.source_path.clone(),
            source_branch: session.source_branch.clone(),
            owner: session.owner.clone().map(String::from),
            checks: entry.checks.iter().map(CheckRecord::from).collect(),
        }
    }
}

impl From<&CheckResult> for CheckRecord {
    fn from(result: &CheckResult) -> Self {
        Self {
            id: result.check_id.clone(),
            status: CheckStatusRecord::from(&result.status),
            value: CheckValue::from(&result.value),
        }
    }
}

impl From<&CheckStatus> for CheckStatusRecord {
    fn from(status: &CheckStatus) -> Self {
        match status {
            CheckStatus::Ok => Self::Ok,
            CheckStatus::Warning => Self::Warning,
            CheckStatus::Error => Self::Error,
        }
    }
}

impl From<&StatusValue> for CheckValue {
    fn from(value: &StatusValue) -> Self {
        match value {
            StatusValue::Int(n) => Self::Int(*n),
            StatusValue::Text(s) => Self::Text(s.clone()),
            StatusValue::Bool(b) => Self::Bool(*b),
            StatusValue::DiffStats(diff) => Self::Diff {
                lines_added: diff.lines_added,
                lines_removed: diff.lines_removed,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use komrade_machine::status::GitDiffStats;

    #[test]
    fn session_record_json() {
        let session = Session::builder()
            .id("a1b2c3d4")
            .path("/tmp/komrade-record-test/feat-login")
            .branch("feat/login")
            .prompt("add login form")
            .created_at(Utc.with_ymd_and_hms(2026, 6, 25, 14, 32, 0).unwrap())
            .source_branch("main")
            .build();
        let entry = SessionEntry {
            session,
            checks: vec![
                CheckResult {
                    check_id: "diff".to_string(),
                    status: CheckStatus::Ok,
                    value: StatusValue::DiffStats(GitDiffStats {
                        lines_added: 3,
                        lines_removed: 1,
                    }),
                },
                CheckResult {
                    check_id: "pty".to_string(),
                    status: CheckStatus::Error,
                    value: StatusValue::Text("down".to_string()),
                },
            ],
        };

        let json = serde_json::to_value(SessionRecord::from(&entry)).unwrap();

        assert_eq!(
            json,
            serde_json::json!({
                "id": "a1b2c3d4",
                "path": "/tmp/komrade-record-test/feat-login",
                "branch": "feat/login",
                "status": "unreachable",
                "prompt": "add login form",
                "created_at": "2026-06-25T14:32:00+00:00",
                "tmux_session": "feat-login",
                "source_branch": "main",
                "checks": [
                    { "id": "diff", "status": "ok", "value": { "lines_added": 3, "lines_removed": 1 } },
                    { "id": "pty", "status": "error", "value": "down" }
                ]
            })
        );
    }
}
