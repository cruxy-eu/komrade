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
