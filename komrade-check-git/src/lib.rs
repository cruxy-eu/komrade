use std::collections::HashMap;

use komrade_core::git::GitBackend;
use komrade_core::session::Session;
use komrade_core::status::{
    CheckResult, CheckStatus, GitDiffStats, StatusCheck, StatusCheckError, StatusValue,
};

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

impl<G: GitBackend + Send + Sync> StatusCheck for DiffCheck<G> {
    fn id(&self) -> &str {
        "diff"
    }

    fn name(&self) -> &str {
        "Diff"
    }

    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError> {
        let status = self
            .git
            .status(&session.path)
            .map_err(|e| StatusCheckError::Failed(e.to_string()))?;

        let mut data = HashMap::new();
        data.insert(
            "diff".to_string(),
            StatusValue::DiffStats(GitDiffStats {
                lines_added: status.lines_added,
                lines_removed: status.lines_removed,
            }),
        );

        Ok(CheckResult {
            check_id: "diff".to_string(),
            status: CheckStatus::Ok,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_core::git::{GitBackend, GitError, GitStatus};
    use komrade_core::status::{GitDiffStats, StatusValue};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    #[derive(Debug)]
    struct TestGitBackend {
        status_map: HashMap<PathBuf, GitStatus>,
    }

    impl TestGitBackend {
        fn new() -> Self {
            Self {
                status_map: HashMap::new(),
            }
        }

        fn with_status(mut self, path: impl Into<PathBuf>, status: GitStatus) -> Self {
            self.status_map.insert(path.into(), status);
            self
        }
    }

    impl GitBackend for TestGitBackend {
        fn repo_root(&self) -> Result<PathBuf, GitError> {
            Ok(PathBuf::from("/tmp"))
        }
        fn create_branch(&self, _: &str, _: Option<&str>) -> Result<(), GitError> {
            Ok(())
        }
        fn branch_exists(&self, _: &str) -> Result<bool, GitError> {
            Ok(false)
        }
        fn add_worktree(&self, _: &Path, _: &str) -> Result<(), GitError> {
            Ok(())
        }
        fn current_branch(&self) -> Result<String, GitError> {
            Ok("main".to_string())
        }
        fn default_branch(&self) -> Result<String, GitError> {
            Ok("main".to_string())
        }
        fn has_uncommitted_changes(&self, _: &Path) -> Result<bool, GitError> {
            Ok(false)
        }
        fn has_unpushed_commits(&self, _: &Path) -> Result<bool, GitError> {
            Ok(false)
        }
        fn remove_worktree(&self, _: &Path, _: bool) -> Result<(), GitError> {
            Ok(())
        }
        fn status(&self, path: &Path) -> Result<GitStatus, GitError> {
            Ok(self
                .status_map
                .get(path)
                .cloned()
                .unwrap_or(GitStatus {
                    uncommitted: 0,
                    unpushed: 0,
                    lines_added: 0,
                    lines_removed: 0,
                }))
        }
    }

    #[test]
    fn diff_check_returns_diff_stats() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = TestGitBackend::new().with_status(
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
            .path(&path)
            .branch("feat/thing")
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(result.check_id, "diff");
        assert_eq!(
            result.data.get("diff"),
            Some(&StatusValue::DiffStats(GitDiffStats {
                lines_added: 45,
                lines_removed: 12,
            }))
        );
    }

    #[test]
    fn diff_check_with_no_changes() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = TestGitBackend::new();
        let check = DiffCheck::new(git);
        let session = Session::builder()
            .path(&path)
            .branch("feat/thing")
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(
            result.data.get("diff"),
            Some(&StatusValue::DiffStats(GitDiffStats {
                lines_added: 0,
                lines_removed: 0,
            }))
        );
    }
}
