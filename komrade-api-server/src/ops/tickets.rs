use std::future::Future;

use komrade_api_spec::TicketSummary;

use crate::ServerError;

/// Ticket-related operations exposed by the API.
pub trait TicketsOps: Send + Sync {
    /// List all tickets.
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send;
}
