//! List sessions.
use komrade_session::{Session, TerminalState};

use crate::client::Context;
use crate::client::run::Run;
use crate::status::{CheckResult, CheckStatus, GitDiffStats, StatusValue};

/// Options for listing sessions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListSessionsOpts {
    pub include_stale: bool,
    pub skip_checks: bool,
}

impl Default for ListSessionsOpts {
    fn default() -> Self {
        Self {
            include_stale: true,
            skip_checks: false,
        }
    }
}

/// A session with its status check results.
#[derive(Debug, Clone)]
pub struct SessionEntry {
    pub session: Session,
    pub checks: Vec<CheckResult>,
}

#[derive(Debug)]
pub struct ListSessionsOutput {
    pub sessions: Vec<Session>,
}

#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq, Hash)]
#[error("the sessions could not be read: {reason}")]
pub struct ListSessionsError {
    pub reason: String,
}

/// List sessions with status checks.
///
/// When checks are enabled, status calls run concurrently via spawned async tasks.
pub(in crate::client) async fn list_sessions<C: Context>(
    context: &C,
    opts: ListSessionsOpts,
) -> Result<Vec<SessionEntry>, ListSessionsError> {
    let run = Run::load(context)
        .await
        .map_err(|error| ListSessionsError {
            reason: error.reason,
        })?;
    let state = |session: &Session| run.sessions.state_of(session);
    let sessions: Vec<Session> = run
        .sessions
        .records()
        .iter()
        .filter(|session| opts.include_stale || state(session) != TerminalState::Gone)
        .cloned()
        .collect();

    if opts.skip_checks || context.git().is_err() {
        return Ok(sessions
            .into_iter()
            .map(|session| SessionEntry {
                session,
                checks: Vec::new(),
            })
            .collect());
    }

    // Spawn concurrent status checks for non-stale sessions
    let handles: Vec<_> = sessions
        .iter()
        .map(|session| {
            let path = session.path.clone();
            let source_branch = session.source_branch.clone();
            let is_there = run.sessions.reaches_directory_of(session);
            tokio::spawn(async move {
                if !is_there {
                    return Vec::new();
                }
                run_checks(path, source_branch).await
            })
        })
        .collect();

    let mut entries = Vec::with_capacity(sessions.len());
    for (session, handle) in sessions.into_iter().zip(handles) {
        let checks = handle.await.unwrap_or_default();
        entries.push(SessionEntry { session, checks });
    }

    for entry in &mut entries {
        let (status, value) = match state(&entry.session) {
            TerminalState::Gone => continue,
            TerminalState::Live => (CheckStatus::Ok, "up"),
            TerminalState::Down => (CheckStatus::Error, "down"),
            TerminalState::Unreachable => (CheckStatus::Error, "unreachable"),
            TerminalState::Unknown => (CheckStatus::Error, "unknown"),
        };
        entry.checks.push(CheckResult {
            check_id: "pty".to_string(),
            status,
            value: StatusValue::Text(value.to_string()),
        });
    }

    Ok(entries)
}

/// Run all built-in status checks for a session.
///
/// Each check produces a [`CheckResult`].
/// New checks are added here as the system grows.
async fn run_checks(path: std::path::PathBuf, source_branch: Option<String>) -> Vec<CheckResult> {
    let mut results = Vec::new();

    // Git status check
    match komrade_git::command::status_async(path, source_branch).await {
        Ok(status) => {
            results.push(CheckResult {
                check_id: "diff".to_string(),
                status: CheckStatus::Ok,
                value: StatusValue::DiffStats(GitDiffStats {
                    lines_added: status.lines_added,
                    lines_removed: status.lines_removed,
                }),
            });
        }
        Err(e) => {
            results.push(CheckResult {
                check_id: "diff".to_string(),
                status: CheckStatus::Error,
                value: StatusValue::Text(e.to_string()),
            });
        }
    }

    results
}
