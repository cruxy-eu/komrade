//! The board's ticket: a card wrapping an issue plus derived board state.
//!
//! An *issue* (fetched from the api as [`IssueSummary`]) is the persistent
//! record, including whether it is enabled (the desired state). A *ticket* is
//! what the board renders: the issue plus, later, its run status from the
//! orchestrator, the attached session, progress, and so on. Components render
//! a [`Ticket`], never the raw wire type.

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

/// A card on the board: an issue plus its run status.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    pub id: TicketId,
    pub issue: IssueSummary,
    /// Whether the issue's phase action is actually running (the status, as
    /// opposed to `issue.enabled`, the desired state). Always false until the
    /// orchestrator reports it.
    pub running: bool,
}

impl Ticket {
    /// A ticket wrapping `issue`.
    ///
    /// Its id is derived from the issue's number for now.
    pub fn new(issue: IssueSummary) -> Self {
        Self {
            id: TicketId(issue.number),
            issue,
            running: false,
        }
    }
}
