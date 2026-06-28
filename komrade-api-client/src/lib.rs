pub mod error;
pub mod health;
pub mod sessions;

use serde::de::DeserializeOwned;

pub use error::{ApiError, RequestError};
pub use health::{HealthApi, HealthError};
pub use sessions::{SessionsApi, SessionsError};

// Re-export the spec types that appear in this client's API surface, so
// consumers depend on the client alone, not on komrade-api-spec directly.
pub use komrade_api_spec::{HealthResponse, SessionSummary};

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

    pub fn sessions(&self) -> SessionsApi<'_> {
        SessionsApi(self)
    }

    pub(crate) async fn get<T, E>(&self, path: &str) -> Result<T, RequestError<E>>
    where
        T: DeserializeOwned,
        E: ApiError,
    {
        let path = path.strip_prefix('/').unwrap_or(path);
        let resp = self
            .client
            .get(format!("{}/{path}", self.api_url))
            .send()
            .await
            .map_err(RequestError::Transport)?;
        if resp.status().is_success() {
            resp.json::<T>().await.map_err(RequestError::Transport)
        } else {
            let status = resp.status().as_u16();
            let message = resp
                .json::<komrade_api_spec::ErrorResponse>()
                .await
                .map(|e| e.message)
                .unwrap_or_else(|_| "unknown error".to_string());
            Err(match E::from_response(status, &message) {
                Some(e) => RequestError::Endpoint(e),
                None => RequestError::Http { status, message },
            })
        }
    }

    /// POST with no request or response body; succeeds on any 2xx.
    pub(crate) async fn post_empty<E>(&self, path: &str) -> Result<(), RequestError<E>>
    where
        E: ApiError,
    {
        let path = path.strip_prefix('/').unwrap_or(path);
        let resp = self
            .client
            .post(format!("{}/{path}", self.api_url))
            .send()
            .await
            .map_err(RequestError::Transport)?;
        if resp.status().is_success() {
            Ok(())
        } else {
            let status = resp.status().as_u16();
            let message = resp
                .json::<komrade_api_spec::ErrorResponse>()
                .await
                .map(|e| e.message)
                .unwrap_or_else(|_| "unknown error".to_string());
            Err(match E::from_response(status, &message) {
                Some(e) => RequestError::Endpoint(e),
                None => RequestError::Http { status, message },
            })
        }
    }
}
