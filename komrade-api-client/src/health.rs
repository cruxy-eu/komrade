use crate::{ApiClient, ApiError};
use komrade_api_spec::HealthResponse;

/// Errors specific to the health endpoint.
#[derive(Debug, thiserror::Error)]
pub enum HealthError {
    #[error("health check failed (HTTP {status}): {message}")]
    Api { status: u16, message: String },

    #[error(transparent)]
    Request(reqwest::Error),
}

impl ApiError for HealthError {
    fn from_request(error: reqwest::Error) -> Self {
        Self::Request(error)
    }

    fn from_response(status: u16, message: String) -> Self {
        Self::Api { status, message }
    }
}

pub struct HealthApi<'a>(pub(crate) &'a ApiClient);

impl HealthApi<'_> {
    pub async fn check(&self) -> Result<HealthResponse, HealthError> {
        self.0.get("/health").await
    }
}
