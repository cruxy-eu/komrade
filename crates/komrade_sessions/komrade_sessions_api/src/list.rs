//! The live state of the sessions: every session of the machine, and the terminals found in its workspaces.

use std::path::PathBuf;

use komrade_kernel::{KomradeName, SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

use crate::agent::{Agent, Conversation};

/// The sessions of the machine of the daemon that serves it.
///
/// A daemon from before this state sends `{}`. That is no list, and does not read as one without sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionList {
    /// The sessions that komrade started, by ID.
    pub sessions: Vec<Session>,
    /// The terminals that are no session's, wherever they run, by name: those that I started by hand, and the shells that
    /// komrade opened. komrade keeps nothing of them.
    #[serde(default)]
    pub terminals: Vec<Terminal>,
}

/// A session that komrade started.
///
/// `{ "id": "a1b2c3d4", "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" }, "name": "claude",
/// "terminal": "komrade/fix-inbox/claude", "state": "live", "directory": "/home/tom/git/komrade/fix-inbox",
/// "started_at": "2026-12-23T09:15:00Z" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub place: Place,
    /// What it is called in its place. A session that was given no name is called what its terminal is, which may be
    /// no [`SessionName`](komrade_kernel::SessionName).
    pub name: String,
    /// What tmux calls its terminal.
    pub terminal: String,
    pub state: TerminalState,
    /// The directory it runs in.
    pub directory: PathBuf,
    /// The branch of the worktree that was made for it. One that was handed its directory has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// What it was started for, in words, when somebody said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub started_at: Timestamp,
    /// What its agent does. It is missing when that is not known, as of an agent that I started by hand, and in the
    /// answer of an operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    /// The last conversation of an agent in it, also once that exited. Its agent goes on with it when the terminal of the
    /// session starts again. A session that had none has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<Conversation>,
    /// Whether it is the main session of its workspace. Of the answers of the operations, that of
    /// [`SetMainSession`](crate::SetMainSession) alone says it.
    #[serde(default, skip_serializing_if = "SessionRole::is_other")]
    pub role: SessionRole,
}

/// What a session is in its workspace: `"main"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionRole {
    /// It gets the mail that is addressed to the workspace.
    Main,
    #[default]
    #[serde(other)]
    Other,
}

impl SessionRole {
    fn is_other(&self) -> bool {
        *self == Self::Other
    }
}

/// A moment, in UTC: `2026-12-23T09:15:00Z`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// A tmux session that is no session of komrade's. It is live, and called what tmux calls it.
///
/// `{ "name": "notes", "place": { "kind": "free" }, "directory": "/home/tom/notes", "attached": true,
/// "windows": [{ "index": 0, "name": "vim", "active": true }] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub name: String,
    /// Whose its directory is. One in the directory of no workspace and in no home is `free`.
    pub place: Place,
    pub directory: PathBuf,
    /// Missing when it is not known, as of one that I started by hand.
    #[serde(default, skip_serializing_if = "StartedBy::is_not_known")]
    pub started_by: StartedBy,
    /// Whether [`StartShell`](crate::StartShell) in its directory finds this one: of several, one alone. Missing when it
    /// does not.
    #[serde(default, skip_serializing_if = "is_not")]
    pub is_shell: bool,
    /// Whether a terminal client shows it.
    pub attached: bool,
    /// Its windows, in order.
    pub windows: Vec<Window>,
}

fn is_not(held: &bool) -> bool {
    !held
}

/// Who started a tmux session. With `serde`: `"komrade"` or `"not-known"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartedBy {
    /// It is the shell that komrade opened in its directory, and ends when komrade removes that.
    Komrade,
    /// Nothing says that komrade did, so it counts as mine, and is left alone.
    #[default]
    NotKnown,
}

impl StartedBy {
    fn is_not_known(&self) -> bool {
        *self == Self::NotKnown
    }
}

/// A window of a tmux session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub index: u32,
    pub name: String,
    /// Whether it is the one that the tmux session shows.
    pub active: bool,
}

/// Where a session lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Place {
    /// In a workspace: `{ "kind": "workspace", "workspace": "komrade/fix-inbox" }`.
    Workspace {
        #[serde(with = "address")]
        workspace: WorkspaceAddress,
    },
    /// In the home of a Komrade: `{ "kind": "home", "komrade": "yuri" }`.
    Home { komrade: KomradeName },
    /// In a plain directory: `{ "kind": "free" }`.
    Free,
}

/// How the terminal of a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalState {
    /// It runs.
    Live,
    /// It is gone, and the directory is there: opening the session starts it again.
    Down,
    /// The directory of the session is gone.
    Gone,
    /// It does not run, and the directory cannot be reached, so whether that is gone is not known: its disk may be
    /// missing.
    Unreachable,
    /// The directory is there, or may be, and tmux could not say whether it runs.
    Unknown,
}

/// What one part of the list is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum SessionListChange {
    /// The session was started, or is another one than it was, and is now `session`.
    SessionChanged { session: Box<Session> },
    /// The session `id` ended.
    SessionRemoved { id: SessionId },
    /// The terminals that are no session's are now `terminals`, whole.
    TerminalsChanged { terminals: Vec<Terminal> },
}

impl SessionList {
    /// What makes this list `later`: one change for each session that is another one, and one for the terminals.
    pub fn changes_to(&self, later: &SessionList) -> Vec<SessionListChange> {
        let changed = later
            .sessions
            .iter()
            .filter(|session| !self.sessions.contains(session))
            .map(|session| SessionListChange::SessionChanged {
                session: Box::new(session.clone()),
            });
        let removed = self
            .sessions
            .iter()
            .filter(|session| !later.sessions.iter().any(|held| held.id == session.id))
            .map(|session| SessionListChange::SessionRemoved {
                id: session.id.clone(),
            });
        let terminals =
            (self.terminals != later.terminals).then(|| SessionListChange::TerminalsChanged {
                terminals: later.terminals.clone(),
            });
        changed.chain(removed).chain(terminals).collect()
    }

    /// The list with `change` applied, its sessions kept by ID.
    pub fn apply(&mut self, change: SessionListChange) {
        match change {
            SessionListChange::SessionChanged { session } => {
                match self
                    .sessions
                    .binary_search_by(|held| held.id.as_str().cmp(session.id.as_str()))
                {
                    Ok(at) => self.sessions[at] = *session,
                    Err(at) => self.sessions.insert(at, *session),
                }
            }
            SessionListChange::SessionRemoved { id } => {
                self.sessions.retain(|session| session.id != id);
            }
            SessionListChange::TerminalsChanged { terminals } => self.terminals = terminals,
        }
    }
}

/// The address of a workspace as its text, `komrade/fix-inbox`, which it has as an [`Address`] too.
mod address {
    use komrade_kernel::{Address, WorkspaceAddress};
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(
        workspace: &WorkspaceAddress,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Address::Workspace {
            workspace: workspace.clone(),
        }
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<WorkspaceAddress, D::Error> {
        match Address::deserialize(deserializer)? {
            Address::Workspace { workspace } => Ok(workspace),
            other => Err(D::Error::custom(format!("`{other}` is no workspace"))),
        }
    }
}
