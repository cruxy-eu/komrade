//! Use case for removing a session.

use crate::git::GitError;
use crate::session::{Registry, RegistryError, Session};
use crate::worktree::Worktree;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RemoveSessionError {
    #[error("Session has uncommitted changes. Use --force to remove anyway.")]
    UncommittedChanges,
    #[error("Session has unpushed commits. Use --force to remove anyway.")]
    UnpushedCommits,
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

/// Input for removing a session.
pub struct RemoveSessionInput {
    /// The session to remove
    /// TODO GET RID OF DOMAIN OBJECTS AS INPUT OF THE COMMAND!!!!!!!
    pub session: Session,
    /// Force removal even with uncommitted or unpushed changes
    pub force: bool,
}

/// Result of removing a session.
pub struct RemoveSessionResult {
    /// The session that was removed
    pub session: Session,
}

/// Execute the "remove session" use case.
///
/// This function:
/// 1. Checks for uncommitted changes (unless force)
/// 2. Checks for unpushed commits (unless force)
/// 3. Removes the git worktree
/// 4. Removes the session from the registry
pub fn remove_session(
    input: RemoveSessionInput,
) -> Result<RemoveSessionResult, RemoveSessionError> {
    let session = input.session;

    if !session.is_stale() {
        let worktree = Worktree::new(&session.path)?;

        // Check for uncommitted changes
        if !input.force && worktree.has_uncommitted_changes()? {
            return Err(RemoveSessionError::UncommittedChanges);
        }

        // Check for unpushed commits
        if !input.force && worktree.has_unpushed_commits()? {
            return Err(RemoveSessionError::UnpushedCommits);
        }

        // Remove the git worktree
        worktree.remove(input.force)?;
    }

    // Remove from registry
    let registry = Registry::new()?;
    registry.remove(&session.id)?;

    Ok(RemoveSessionResult { session })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remove_session_input() {
        let session = Session::builder()
            .path("/tmp/test")
            .branch("test")
            .prompt("test")
            .build();
        let input = RemoveSessionInput {
            session,
            force: false,
        };
        assert_eq!(input.session.branch, "test");
        assert!(!input.force);
    }
}
