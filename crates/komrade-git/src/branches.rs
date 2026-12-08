//! The local branches of a repository, each with the commit it is at.

/// A local branch of a repository: the commit it is at, and when that commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchHead {
    /// The name of the branch, as `feature/one`.
    pub branch: String,
    /// The hash of the commit it is at, in full.
    pub commit: String,
    /// When the commit was made, as its committer says, in seconds since the Unix epoch.
    pub committed_at: i64,
}

/// Why the branches of a repository could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BranchHeadsError {
    /// The backend is in no repository, or its refs or a commit they name could not be read.
    #[error("the branches of the repository could not be read")]
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GitBackend, MockGitBackend};

    const COMMITTED_AT: i64 = 1_795_857_242;

    #[test]
    fn the_mock_lists_the_branches_it_was_given() {
        let commit = "1".repeat(40);
        let backend = MockGitBackend::new("/work/widgets".into()).with_branch_head(
            "feature/one",
            &commit,
            COMMITTED_AT,
        );

        assert_eq!(
            backend.branch_heads().unwrap(),
            [BranchHead {
                branch: "feature/one".to_owned(),
                commit,
                committed_at: COMMITTED_AT,
            }]
        );
    }
}
