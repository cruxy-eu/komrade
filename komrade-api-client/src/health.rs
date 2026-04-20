use crate::{ApiClient, ApiError};
use komrade_api_spec::HealthResponse;

pub struct HealthApi<'a>(pub(crate) &'a ApiClient);

impl HealthApi<'_> {
    pub async fn check(&self) -> Result<HealthResponse, ApiError> {
        self.0.get("/health").await
    }
}
