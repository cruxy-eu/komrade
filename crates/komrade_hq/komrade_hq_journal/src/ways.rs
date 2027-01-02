//! Where an entry leads.

use komrade_hq_shell::ChangeRef;
use komrade_journal_api::{Actor, Entry, Kind, Subject};

use crate::state::JournalEvent;
use crate::words::workspace_of;

/// What of an entry I can go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// That of a message, which has its words.
    Safehouse,
    /// The session that it is about, or the one that sent the message.
    Session,
    Changes,
    Workspace,
}

impl Way {
    const ALL: [Self; 4] = [
        Self::Safehouse,
        Self::Session,
        Self::Changes,
        Self::Workspace,
    ];

    /// Those that `entry` has.
    pub(crate) fn of(entry: &Entry) -> Vec<Self> {
        let all = Self::ALL.into_iter();
        all.filter(|it| it.from(entry).is_some()).collect()
    }

    /// What the app is asked when I go this way from `entry`.
    pub(crate) fn from(self, entry: &Entry) -> Option<JournalEvent> {
        match self {
            Self::Safehouse => match entry.subject.as_ref()? {
                Subject::Message { safehouse, .. } => {
                    safehouse.clone().map(JournalEvent::SafehouseAsked)
                }
                Subject::Forge { .. }
                | Subject::Change { .. }
                | Subject::Workspace { .. }
                | Subject::Session { .. }
                | Subject::Unknown => None,
            },
            Self::Session => session(entry),
            Self::Changes => match entry.subject.as_ref()? {
                Subject::Change { repository, branch } => {
                    Some(JournalEvent::ChangesAsked(ChangeRef {
                        repository: repository.clone(),
                        branch: branch.to_string(),
                    }))
                }
                Subject::Forge { .. }
                | Subject::Workspace { .. }
                | Subject::Session { .. }
                | Subject::Message { .. }
                | Subject::Unknown => None,
            },
            Self::Workspace => workspace_of(entry)
                .cloned()
                .map(JournalEvent::WorkspaceAsked),
        }
    }
}

fn session(entry: &Entry) -> Option<JournalEvent> {
    match (entry.subject.as_ref()?, &entry.kind) {
        // There is none to go to any more.
        (Subject::Session { .. }, Kind::SessionEnded) => None,
        (Subject::Session { id, address }, _) => Some(JournalEvent::SessionAsked {
            workspace: address.as_ref()?.workspace.clone(),
            session: id.clone(),
        }),
        (Subject::Message { .. }, _) => match entry.actor.as_ref()? {
            Actor::Session { address } => Some(JournalEvent::SenderAsked(address.clone())),
            Actor::Me | Actor::Daemon | Actor::Unknown => None,
        },
        (
            Subject::Forge { .. }
            | Subject::Change { .. }
            | Subject::Workspace { .. }
            | Subject::Unknown,
            _,
        ) => None,
    }
}
