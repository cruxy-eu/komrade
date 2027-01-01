use komrade_journal_api::Kind;

/// What tells the readers of the journal its two sorts of entries apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Something that someone did.
    Fact,
    /// Komrade's own chatter.
    Traffic,
}

impl Class {
    pub fn of(kind: &Kind) -> Self {
        match kind {
            Kind::ForgeAsked { .. } | Kind::MessageHandedOver { .. } => Self::Traffic,
            Kind::ChangeAppeared
            | Kind::ChangeMoved { .. }
            | Kind::ChangeLeft
            | Kind::VerdictGiven { .. }
            | Kind::PullRequestChanged { .. }
            | Kind::WorkspacePlaced
            | Kind::WorkspaceAdopted
            | Kind::WorkspaceArchived
            | Kind::WorkspaceRemoved
            | Kind::WorkspaceWithdrawn
            | Kind::SessionStarted
            | Kind::SessionEnded
            | Kind::MainSessionNamed
            | Kind::SessionStatusChanged { .. }
            | Kind::MessageSent { .. }
            | Kind::DaemonStarted { .. }
            | Kind::EventsMissed { .. }
            // Nothing says that it is traffic, and what is hidden is missed.
            | Kind::Unknown => Self::Fact,
        }
    }
}
