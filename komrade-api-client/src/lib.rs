pub mod error;
pub mod health;
pub mod sessions;
pub mod tickets;
pub mod workflow;

use serde::de::DeserializeOwned;

pub use error::{ApiError, RequestError};
pub use health::{HealthApi, HealthError};
pub use sessions::{SessionsApi, SessionsError};
pub use tickets::{TicketsApi, TicketsError};
pub use workflow::{WorkflowApi, WorkflowError};

// Re-export the spec types that appear in this client's API surface, so
// consumers depend on the client alone, not on komrade-api-spec directly.
pub use komrade_api_spec::{
    Event, HealthResponse, ListTicketsResponse, Phase, PhaseAction, PhaseId, SessionId,
    SessionSummary, TicketState, TicketSummary, Workflow,
};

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

    pub fn tickets(&self) -> TicketsApi<'_> {
        TicketsApi(self)
    }

    pub fn workflow(&self) -> WorkflowApi<'_> {
        WorkflowApi(self)
    }

    /// Full URL for an API `path`.
    fn url(&self, path: &str) -> String {
        let path = path.strip_prefix('/').unwrap_or(path);
        format!("{}/{path}", self.api_url)
    }

    pub(crate) async fn get<T, E>(&self, path: &str) -> Result<T, RequestError<E>>
    where
        T: DeserializeOwned,
        E: ApiError,
    {
        let resp = self.client.get(self.url(path)).send().await?;
        if resp.status().is_success() {
            Ok(resp.json::<T>().await?)
        } else {
            Err(Self::error(resp).await)
        }
    }

    /// POST with no request or response body; succeeds on any 2xx.
    pub(crate) async fn post_empty<E: ApiError>(&self, path: &str) -> Result<(), RequestError<E>> {
        Self::drain(self.client.post(self.url(path))).await
    }

    /// DELETE with no response body; succeeds on any 2xx.
    pub(crate) async fn delete<E: ApiError>(&self, path: &str) -> Result<(), RequestError<E>> {
        Self::drain(self.client.delete(self.url(path))).await
    }

    /// Send a built request, discarding a successful (2xx) body.
    async fn drain<E: ApiError>(request: reqwest::RequestBuilder) -> Result<(), RequestError<E>> {
        let resp = request.send().await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(Self::error(resp).await)
        }
    }

    /// Read a non-success response into an endpoint error.
    async fn error<E: ApiError>(resp: reqwest::Response) -> RequestError<E> {
        let status = resp.status().as_u16();
        let message = resp
            .json::<komrade_api_spec::ErrorResponse>()
            .await
            .map(|e| e.message)
            .unwrap_or_else(|_| "unknown error".to_string());
        (status, message).into()
    }
}
