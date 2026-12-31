//! The record of a session: what is kept of it, and what it is called.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_agent_status::Conversation;
use komrade_kernel::{SessionId, SessionName};

use crate::owner::Owner;
use crate::place::Place;
use crate::terminal::TerminalName;

/// A session: a terminal in a directory, which runs on this machine.
///
/// It is the aggregate root of the sessions, and what [`SessionStore`](crate::SessionStore) keeps.
/// A session is started in a directory it is handed, or in a worktree that was made for it.
/// The second kind has the branch of that worktree, and goes with the old factory: see [`Session::made_worktree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    /// The directory it runs in.
    pub path: PathBuf,
    /// The branch of the worktree that was made for it. Empty when none was: it was handed its directory.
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
    /// Where it lives, as far as its record says. [`Place::Free`] also stands for a place that an older komrade
    /// dropped from the record: [`Sessions::place_of`](crate::Sessions::place_of) works it out from the directory.
    pub place: Place,
    /// Its name in its place, when it was given one.
    /// `None` for a session named after its directory: it is called what its terminal is.
    pub name: Option<SessionName>,
    /// Who started it. Starting again with the same owner gives this session.
    pub owner: Option<Owner>,
    /// The last conversation of an agent that ran in it. The agent goes on with it when the terminal starts again.
    pub conversation: Option<Conversation>,
    /// When the first agent ran in it, which no later one changes. A record from before this was kept has none.
    pub first_agent_at: Option<DateTime<Utc>>,
    /// When I named it the main session of its workspace, the last time.
    pub main_since: Option<DateTime<Utc>>,
}

impl Session {
    pub fn builder() -> SessionBuilder {
        SessionBuilder::default()
    }

    /// When the first agent ran in it, if one did. For a record that does not say it, the start of the session stands in.
    pub fn had_an_agent_since(&self) -> Option<DateTime<Utc>> {
        let started = self.conversation.as_ref().map(|_| self.created_at);
        self.first_agent_at.or(started)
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

    /// Its terminal is there under the name `terminal`. Returns the name that it had until then.
    pub(crate) fn found_in(&mut self, terminal: TerminalName) -> TerminalName {
        let before = self.terminal();
        self.terminal = Some(terminal);
        before
    }

    /// Whether its directory is a worktree that was made for it, and not one that it was handed.
    ///
    /// Its branch says so, and not a key of its own, because an older komrade keeps the branch when it writes the
    /// record again, and would drop the key. A session with no branch is one that an older komrade does not read.
    pub fn made_worktree(&self) -> bool {
        !self.branch.is_empty()
    }

    /// Whether removing it removes its directory too: a worktree that was made for it, and that no workspace has.
    /// One that was adopted is its workspace's, and goes with that.
    ///
    /// It is what the record alone says. Whoever has the sessions asks [`Sessions::takes_worktree_along`], which also
    /// knows the places that were stated.
    ///
    /// [`Sessions::takes_worktree_along`]: crate::Sessions::takes_worktree_along
    pub fn takes_worktree_along(&self) -> bool {
        self.made_worktree() && self.place == Place::Free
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
    place: Place,
    name: Option<SessionName>,
    owner: Option<Owner>,
    conversation: Option<Conversation>,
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

    pub fn place(mut self, place: Place) -> Self {
        self.place = place;
        self
    }

    pub fn name(mut self, name: SessionName) -> Self {
        self.name = Some(name);
        self
    }

    pub fn owner(mut self, owner: impl Into<Owner>) -> Self {
        self.owner = Some(owner.into());
        self
    }

    pub fn conversation(mut self, conversation: Conversation) -> Self {
        self.conversation = Some(conversation);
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
            place: self.place,
            name: self.name,
            owner: self.owner,
            conversation: self.conversation,
            first_agent_at: None,
            main_since: None,
        }
    }
}

/// A session with everything that one needs to be [built](SessionBuilder::build), for a test that is about something
/// else.
#[cfg(test)]
pub(crate) fn any_session() -> SessionBuilder {
    Session::builder()
        .id("01aryz6s41tsp7tt7k0k5ks1ks")
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .created_at(DateTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(path: &str) -> SessionBuilder {
        any_session().path(path)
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
