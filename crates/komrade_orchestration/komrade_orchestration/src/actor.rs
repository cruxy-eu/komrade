use komrade_kernel::{SessionId, WorkspaceAddress};

/// Who asks for something, as it was proven.
///
/// A session is known by its ID and not by its address, which changes with its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Me,
    Session { id: SessionId },
}

/// Who hands out the tasks of a mission, and hears of them.
///
/// Whether the session still runs and is one of the factory is not known here: the server checks it before it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Coordinator {
    Me,
    Session {
        id: SessionId,
        /// The one it is in, when it is in any. The workers of the mission are shown there.
        workspace: Option<WorkspaceAddress>,
    },
}

impl Coordinator {
    /// Whether it is this one who asks.
    pub fn is(&self, by: &Actor) -> bool {
        match (self, by) {
            (Self::Me, Actor::Me) => true,
            (Self::Session { id, .. }, Actor::Session { id: asks }) => id == asks,
            (Self::Me, Actor::Session { .. }) | (Self::Session { .. }, Actor::Me) => false,
        }
    }
}
