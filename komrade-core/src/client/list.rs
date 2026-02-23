//! List sessions.
use crate::client::Context;
use crate::prelude::*;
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
#[error("Failed to list sessions")]
pub struct ListSessionsError;

/// List sessions with status checks.
///
/// When checks are enabled, status calls run concurrently via spawned async tasks.
pub(in crate::client) async fn list_sessions<C: Context>(
    context: &C,
    opts: ListSessionsOpts,
) -> Result<Vec<SessionEntry>, ListSessionsError> {
    let list_opts = ListOpts::new().include_stale(opts.include_stale);
    let sessions = context
        .sessions()
        .list(list_opts)
        .or_raise(|| ListSessionsError)?;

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
            let is_stale = session.is_stale();
            tokio::spawn(async move {
                if is_stale {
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
