use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::SessionSummary;

/// Listing sessions has no endpoint-specific errors.
///
/// Uninhabited: a sessions call can only ever fail generically (see
/// [`RequestError`]).
#[derive(Debug, thiserror::Error)]
pub enum SessionsError {}

impl ApiError for SessionsError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct SessionsApi<'a>(pub(crate) &'a ApiClient);

impl SessionsApi<'_> {
    pub async fn list(&self) -> Result<Vec<SessionSummary>, RequestError<SessionsError>> {
        self.0.get("/sessions").await
    }
}
