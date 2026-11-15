use std::future::Future;

use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};

use crate::ServerError;

/// The machines the daemon trusts, and pairing with new ones.
pub trait MachinesOps: Send + Sync {
    /// The trusted machines, and whether each answers right now.
    fn list(&self) -> impl Future<Output = Result<Vec<MachineSummary>, ServerError>> + Send;

    /// Hand out a ticket another machine can pair with.
    fn pair(&self) -> impl Future<Output = Result<PairResponse, ServerError>> + Send;

    /// Pair with the machine that handed out the request's ticket.
    fn add(
        &self,
        request: AddMachineRequest,
    ) -> impl Future<Output = Result<MachineSummary, ServerError>> + Send;

    /// Stop trusting the machine called `name`.
    fn remove(&self, name: String) -> impl Future<Output = Result<(), ServerError>> + Send;
}
