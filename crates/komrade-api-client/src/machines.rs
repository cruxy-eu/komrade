use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

/// Machine calls have no endpoint-specific errors.
#[derive(Debug, thiserror::Error)]
pub enum MachinesError {}

impl ApiError for MachinesError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct MachinesApi<'a>(pub(crate) &'a ApiClient);

impl MachinesApi<'_> {
    /// The machines the daemon trusts.
    pub async fn list(&self) -> Result<Vec<MachineSummary>, RequestError<MachinesError>> {
        self.0.get("/machines").await
    }

    /// Have the daemon hand out a ticket another machine can pair with.
    pub async fn pair(&self) -> Result<PairResponse, RequestError<MachinesError>> {
        self.0.post_json("/pair", &()).await
    }

    /// Pair with the machine that handed out the request's ticket.
    pub async fn add(
        &self,
        request: &AddMachineRequest,
    ) -> Result<MachineSummary, RequestError<MachinesError>> {
        self.0.post_json("/machines", request).await
    }

    /// Stop trusting the machine called `name`.
    pub async fn remove(&self, name: &str) -> Result<(), RequestError<MachinesError>> {
        let name = utf8_percent_encode(name, NON_ALPHANUMERIC);
        self.0.delete(&format!("/machines/{name}")).await
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::ApiClient;
    use axum::extract::Path;
    use axum::{Router, routing::delete};
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn a_name_is_sent_whole_whatever_is_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let removed = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&removed);
        let app = Router::new().route(
            "/api/machines/{name}",
            delete(move |Path(name): Path<String>| async move {
                seen.lock().unwrap().push(name);
            }),
        );
        tokio::spawn(async move { axum::serve(listener, app).await });
        let client = ApiClient::unix(&socket).unwrap();

        for name in ["dev#1", "dev?x", "dev/box", "dev box"] {
            client.machines().remove(name).await.unwrap();
        }

        assert_eq!(
            *removed.lock().unwrap(),
            ["dev#1", "dev?x", "dev/box", "dev box"]
        );
    }
}
