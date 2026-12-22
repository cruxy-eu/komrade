//! The live state of the sessions: every session of the machine, and the terminals found in its workspaces.

use std::path::PathBuf;

use komrade_kernel::{KomradeName, SessionId, WorkspaceAddress};
use serde::{Deserialize, Serialize};

/// The sessions of the machine of the daemon that serves it.
///
/// A daemon from before this state sends `{}`, which reads as none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionList {
    /// The sessions that komrade started, by ID.
    #[serde(default)]
    pub sessions: Vec<Session>,
    /// The terminals that I started by hand in the directory of a workspace, by name. Each is a session there, of
    /// which komrade keeps nothing.
    #[serde(default)]
    pub terminals: Vec<Terminal>,
}

/// A session that komrade started.
///
/// `{ "id": "a1b2c3d4", "place": { "kind": "workspace", "workspace": "komrade/fix-inbox" }, "name": "claude",
/// "terminal": "komrade/fix-inbox/claude", "state": "live", "directory": "/home/tom/git/komrade/fix-inbox" }`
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
}

/// A tmux session that I started by hand in the directory of a workspace. It is live, and called what tmux calls it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub name: String,
    pub place: Place,
    pub directory: PathBuf,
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
    /// The directory is there, and tmux could not say whether it runs.
    Unknown,
}

/// What one part of the list is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum SessionListChange {
    /// The session was started, or is another one than it was, and is now `session`.
    SessionChanged { session: Session },
    /// The session `id` ended.
    SessionRemoved { id: SessionId },
    /// The terminals that I started by hand are now `terminals`, whole.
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
                session: session.clone(),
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
                    Ok(at) => self.sessions[at] = session,
                    Err(at) => self.sessions.insert(at, session),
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
