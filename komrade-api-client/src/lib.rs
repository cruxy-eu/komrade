pub mod error;
pub mod health;

use serde::de::DeserializeOwned;

pub use error::ApiError;
pub use health::HealthApi;

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    api_url: String,
}

impl ApiClient {
    pub fn new(api_url: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_url: api_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn health(&self) -> HealthApi<'_> {
        HealthApi(self)
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let path = path.strip_prefix('/').unwrap_or(path);
        let resp = self
            .client
            .get(format!("{}/{path}", self.api_url))
            .send()
            .await?;
        if resp.status().is_success() {
            Ok(resp.json::<T>().await?)
        } else {
            let status = resp.status().as_u16();
            let message = resp
                .json::<komrade_api_spec::ErrorResponse>()
                .await
                .map(|e| e.message)
                .unwrap_or_else(|_| "unknown error".to_string());
            Err(ApiError::Api { status, message })
        }
    }
}
