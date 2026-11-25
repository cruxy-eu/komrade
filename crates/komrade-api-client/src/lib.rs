pub mod error;
pub mod health;
pub mod issues;
pub mod machines;
pub mod overview;
pub mod sessions;
pub mod workflow;

use serde::de::DeserializeOwned;

pub use error::{ApiError, RequestError};
pub use health::{HealthApi, HealthError};
pub use issues::{IssuesApi, IssuesError};
pub use machines::{MachinesApi, MachinesError};
pub use overview::{OverviewApi, OverviewError};
pub use sessions::{SessionsApi, SessionsError};
pub use workflow::{WorkflowApi, WorkflowError};

// Re-export the spec types that appear in this client's API surface, so
// consumers depend on the client alone, not on komrade-api-spec directly.
pub use komrade_api_spec::{
    AddMachineRequest, CreateIssueRequest, DaemonActivity, DeleteIssueOptions, Event,
    HealthResponse, IssueNumber, IssueSummary, IssueTitle, IssueTitleError, ListIssuesResponse,
    MachineSummary, MoveIssueRequest, Overview, OverviewBuildDir, OverviewProject,
    OverviewPullRequest, OverviewPullRequestState, OverviewSession, OverviewTmuxSession,
    OverviewTmuxWindow, OverviewWorktree, PairResponse, Phase, PhaseAction, PhaseId,
    PollingRequest, RefreshOverviewRequest, SessionId, SessionSummary, StartIssueRequest, Workflow,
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

    /// A client for a local daemon listening on the Unix socket at `socket`.
    #[cfg(unix)]
    pub fn unix(socket: impl Into<std::path::PathBuf>) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .unix_socket(socket.into())
            .build()?;
        Ok(Self {
            client,
            // The host is not resolved: every request goes over the socket.
            api_url: "http://komrade/api".to_string(),
        })
    }

    pub fn health(&self) -> HealthApi<'_> {
        HealthApi(self)
    }

    pub fn sessions(&self) -> SessionsApi<'_> {
        SessionsApi(self)
    }

    pub fn overview(&self) -> OverviewApi<'_> {
        OverviewApi(self)
    }

    pub fn issues(&self) -> IssuesApi<'_> {
        IssuesApi(self)
    }

    pub fn machines(&self) -> MachinesApi<'_> {
        MachinesApi(self)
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

    /// POST a JSON body and decode a JSON response; succeeds on any 2xx.
    pub(crate) async fn post_json<B, T, E>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, RequestError<E>>
    where
        B: serde::Serialize,
        T: DeserializeOwned,
        E: ApiError,
    {
        let resp = self.client.post(self.url(path)).json(body).send().await?;
        if resp.status().is_success() {
            Ok(resp.json::<T>().await?)
        } else {
            Err(Self::error(resp).await)
        }
    }

    /// POST a JSON body with no response body; succeeds on any 2xx.
    pub(crate) async fn post_body<B, E>(&self, path: &str, body: &B) -> Result<(), RequestError<E>>
    where
        B: serde::Serialize,
        E: ApiError,
    {
        Self::drain(self.client.post(self.url(path)).json(body)).await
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::get};

    #[tokio::test]
    async fn talks_to_a_daemon_over_a_unix_socket() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let app = Router::new().route(
            "/api/health",
            get(|| async {
                Json(HealthResponse {
                    status: "ok".into(),
                    activity: DaemonActivity::Active,
                    github_polling: true,
                })
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await });

        let client = ApiClient::unix(&socket).unwrap();
        let health = client.health().check().await.unwrap();
        assert_eq!(health.status, "ok");
    }
}
