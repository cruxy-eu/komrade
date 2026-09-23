//! The board's ticket: a card wrapping an issue plus derived board state.
//!
//! An *issue* (fetched from the api as [`IssueSummary`]) is the persistent
//! record. A *ticket* is what the board renders: the issue plus run-state, and
//! later the attached session, progress, agent, and so on. Components render a
//! [`Ticket`], never the raw wire type.

pub mod states;

pub use komrade_api_client::IssueNumber;
pub use komrade_api_client::IssueSummary;

/// A ticket's identity on the board.
///
/// A zero-cost newtype over [`IssueNumber`] for now — every ticket wraps an issue —
/// but a distinct type so a ticket can later exist without a backing issue.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TicketId(pub IssueNumber);

impl std::fmt::Display for TicketId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Run-state of a ticket on the board.
///
/// Derived, not persisted — it will come from the issue's attached session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketState {
    Idle,
    Running,
    Paused,
}

impl TicketState {
    pub fn is_running(self) -> bool {
        matches!(self, TicketState::Running)
    }
}

/// A card on the board: an issue plus its derived run-state.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    pub id: TicketId,
    pub issue: IssueSummary,
    pub state: TicketState,
}

impl Ticket {
    /// A ticket wrapping `issue`, idle until a session says otherwise.
    ///
    /// Its id is derived from the issue's number for now.
    pub fn new(issue: IssueSummary) -> Self {
        Self {
            id: TicketId(issue.number),
            issue,
            state: TicketState::Idle,
        }
    }
}
