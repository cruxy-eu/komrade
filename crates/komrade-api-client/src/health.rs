use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{HealthResponse, PollingRequest};

/// The health endpoint has no endpoint-specific errors.
///
/// This is uninhabited: a health call can only ever fail generically
/// (see [`RequestError`]), never with a health-specific error.
#[derive(Debug, thiserror::Error)]
pub enum HealthError {}

impl ApiError for HealthError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct HealthApi<'a>(pub(crate) &'a ApiClient);

impl HealthApi<'_> {
    pub async fn check(&self) -> Result<HealthResponse, RequestError<HealthError>> {
        self.0.get("/health").await
    }

    /// Start or stop the daemon's polling, or change whether it polls
    /// GitHub. Returns its health after that.
    pub async fn set_polling(
        &self,
        request: &PollingRequest,
    ) -> Result<HealthResponse, RequestError<HealthError>> {
        self.0.post_json("/polling", request).await
    }
}
