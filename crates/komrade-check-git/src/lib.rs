use komrade_git::GitBackend;
use komrade_machine::status::{
    CheckResult, CheckStatus, GitDiffStats, StatusCheck, StatusCheckError, StatusValue,
};
use komrade_session::Session;

/// Git diff status check.
///
/// Reports line-level diff statistics for a session's worktree.
pub struct DiffCheck<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> DiffCheck<G> {
    pub fn new(git: G) -> Self {
        Self { git }
    }
}

impl<G: GitBackend> StatusCheck for DiffCheck<G> {
    fn id(&self) -> &str {
        "diff"
    }

    fn name(&self) -> &str {
        "Diff"
    }

    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError> {
        let status = self
            .git
            .status(&session.path, session.source_branch.as_deref())
            .map_err(|e| StatusCheckError::Failed(e.to_string()))?;

        Ok(CheckResult {
            check_id: "diff".to_string(),
            status: CheckStatus::Ok,
            value: StatusValue::DiffStats(GitDiffStats {
                lines_added: status.lines_added,
                lines_removed: status.lines_removed,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_git::{GitStatus, MockGitBackend};
    use std::path::PathBuf;

    #[test]
    fn diff_check_returns_diff_stats() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = MockGitBackend::new(PathBuf::from("/tmp")).with_status(
            &path,
            GitStatus {
                uncommitted: 0,
                unpushed: 0,
                lines_added: 45,
                lines_removed: 12,
            },
        );
        let check = DiffCheck::new(git);
        let session = Session::builder()
            .id("abc123")
            .path(&path)
            .branch("feat/thing")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(result.check_id, "diff");
        assert_eq!(
            result.value,
            StatusValue::DiffStats(GitDiffStats {
                lines_added: 45,
                lines_removed: 12,
            })
        );
    }

    #[test]
    fn diff_check_with_no_changes() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = MockGitBackend::new(PathBuf::from("/tmp"));
        let check = DiffCheck::new(git);
        let session = Session::builder()
            .id("abc123")
            .path(&path)
            .branch("feat/thing")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(
            result.value,
            StatusValue::DiffStats(GitDiffStats {
                lines_added: 0,
                lines_removed: 0,
            })
        );
    }
}
