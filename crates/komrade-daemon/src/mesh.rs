//! The API's machines, bound to the daemon's place in the mesh.

use std::future::Future;

use axum::http::StatusCode;
use komrade_api_server::{MachinesOps, ServerError};
use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};
use komrade_net::{MachineEntry, Mesh, PairTicket};

use crate::error::IntoServerError;

pub struct CoreMachines {
    mesh: Mesh,
}

impl CoreMachines {
    pub(crate) fn new(mesh: Mesh) -> Self {
        Self { mesh }
    }

    fn summary(machine: MachineEntry, reachable: bool) -> MachineSummary {
        MachineSummary {
            name: machine.name,
            id: machine.id.to_string(),
            reachable,
        }
    }
}

impl MachinesOps for CoreMachines {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<MachineSummary>, ServerError>> + Send {
        async move {
            let machines = self
                .mesh
                .machines()
                .list()
                .map_err(IntoServerError::into_server_error)?;
            let reachable =
                futures::future::join_all(machines.iter().map(|m| self.mesh.reaches(m))).await;
            Ok(machines
                .into_iter()
                .zip(reachable)
                .map(|(machine, reachable)| Self::summary(machine, reachable))
                .collect())
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn pair(&self) -> impl Future<Output = Result<PairResponse, ServerError>> + Send {
        async move {
            let ticket = self
                .mesh
                .invite()
                .await
                .map_err(IntoServerError::into_server_error)?;
            Ok(PairResponse {
                ticket: ticket.to_string(),
            })
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn add(
        &self,
        request: AddMachineRequest,
    ) -> impl Future<Output = Result<MachineSummary, ServerError>> + Send {
        async move {
            let ticket: PairTicket =
                request.ticket.parse().map_err(|e: komrade_net::NetError| {
                    ServerError::new(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
                })?;
            let machine = self
                .mesh
                .pair(&request.name, &ticket)
                .await
                .map_err(IntoServerError::into_server_error)?;
            Ok(Self::summary(machine, true))
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(&self, name: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        async move {
            self.mesh
                .machines()
                .remove(&name)
                .map(|_| ())
                .map_err(IntoServerError::into_server_error)
        }
    }
}
