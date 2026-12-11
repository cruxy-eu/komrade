//! The record of a session: what is kept of it, and what it is called.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::SessionId;

use crate::owner::Owner;
use crate::terminal::TerminalName;

/// A session: a terminal in a directory, which runs on this machine.
///
/// It is the aggregate root of the sessions, and what [`SessionStore`](crate::SessionStore) keeps.
/// Today every session is a free one, in the worktree it was started for:
/// its branch, its prompt and where it was started from go to its workspace with step A4 of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    /// The directory it runs in: the worktree it was started for.
    pub path: PathBuf,
    /// The branch its worktree has.
    pub branch: String,
    /// What it was started for, in words.
    pub prompt: String,
    pub created_at: DateTime<Utc>,
    /// The worktree it was started from.
    pub source_path: Option<PathBuf>,
    /// The branch its worktree was made from.
    pub source_branch: Option<String>,
    /// The name of its terminal, which it was handed when it started.
    /// `None` for a session that was kept before it had one: its terminal is then named after its directory.
    pub terminal: Option<TerminalName>,
    /// Who started it. Starting again with the same owner gives this session.
    pub owner: Option<Owner>,
}

impl Session {
    pub fn builder() -> SessionBuilder {
        SessionBuilder::default()
    }

    /// The last part of its directory.
    pub fn dir_name(&self) -> Option<&str> {
        self.path.file_name().and_then(|name| name.to_str())
    }

    /// The first 8 characters of its ID.
    pub fn short_id(&self) -> &str {
        let id = self.id.as_str();
        &id[..8.min(id.len())]
    }

    pub fn branch(&self) -> &str {
        self.branch.as_str()
    }

    /// The name of its terminal: the one it was handed, or one after its directory.
    pub fn terminal(&self) -> TerminalName {
        self.terminal
            .clone()
            .unwrap_or_else(|| TerminalName::for_directory(&self.path))
    }

    /// Whether it runs in `directory`.
    pub fn is_in(&self, directory: &Path) -> bool {
        self.path == directory
    }
}

/// Builds a [`Session`]. Its ID, its directory, its branch and when it started are required.
#[derive(Debug, Default)]
pub struct SessionBuilder {
    id: Option<SessionId>,
    path: Option<PathBuf>,
    branch: Option<String>,
    prompt: Option<String>,
    created_at: Option<DateTime<Utc>>,
    source_path: Option<PathBuf>,
    source_branch: Option<String>,
    terminal: Option<TerminalName>,
    owner: Option<Owner>,
}

impl SessionBuilder {
    pub fn id(mut self, id: impl Into<SessionId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    pub fn created_at(mut self, created_at: DateTime<Utc>) -> Self {
        self.created_at = Some(created_at);
        self
    }

    pub fn source_path(mut self, source_path: impl Into<PathBuf>) -> Self {
        self.source_path = Some(source_path.into());
        self
    }

    pub fn source_branch(mut self, source_branch: impl Into<String>) -> Self {
        self.source_branch = Some(source_branch.into());
        self
    }

    pub fn terminal(mut self, name: impl Into<TerminalName>) -> Self {
        self.terminal = Some(name.into());
        self
    }

    pub fn owner(mut self, owner: impl Into<Owner>) -> Self {
        self.owner = Some(owner.into());
        self
    }

    /// The session.
    ///
    /// # Panics
    ///
    /// When its ID, its directory, its branch or when it started is not set.
    pub fn build(self) -> Session {
        Session {
            id: self.id.expect("a session has an ID"),
            path: self.path.expect("a session has a directory"),
            branch: self.branch.expect("a session has a branch"),
            prompt: self.prompt.unwrap_or_default(),
            created_at: self.created_at.expect("a session has a moment it started"),
            source_path: self.source_path,
            source_branch: self.source_branch,
            terminal: self.terminal,
            owner: self.owner,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(path: &str) -> SessionBuilder {
        Session::builder()
            .id("01aryz6s41tsp7tt7k0k5ks1ks")
            .path(path)
            .branch("fix/api-bug")
            .created_at(DateTime::UNIX_EPOCH)
    }

    #[test]
    fn its_short_id_is_the_first_eight_characters() {
        assert_eq!(session("/project/fix-bug").build().short_id(), "01aryz6s");
    }

    #[test]
    fn its_directory_name_is_the_last_part_of_its_path() {
        assert_eq!(
            session("/project/0.13/fix-bug").build().dir_name(),
            Some("fix-bug")
        );
    }

    #[test]
    fn its_terminal_is_the_name_it_was_handed() {
        let session = session("/project/fix-bug").terminal("fix-bug-2").build();

        assert_eq!(session.terminal(), TerminalName::new("fix-bug-2"));
    }

    #[test]
    fn a_session_kept_without_a_terminal_name_is_named_after_its_directory() {
        let session = session("/project/v0.13:fix").build();

        assert_eq!(session.terminal(), TerminalName::new("v0_13_fix"));
    }
}
