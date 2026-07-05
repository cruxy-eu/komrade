use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{ListTicketsResponse, TicketSummary};

/// Listing tickets has no endpoint-specific errors.
///
/// Uninhabited: a tickets call can only ever fail generically (see
/// [`RequestError`]).
#[derive(Debug, thiserror::Error)]
pub enum TicketsError {}

impl ApiError for TicketsError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct TicketsApi<'a>(pub(crate) &'a ApiClient);

impl TicketsApi<'_> {
    pub async fn list(&self) -> Result<Vec<TicketSummary>, RequestError<TicketsError>> {
        let response: ListTicketsResponse = self.0.get("/tickets").await?;
        Ok(response.tickets)
    }
}
