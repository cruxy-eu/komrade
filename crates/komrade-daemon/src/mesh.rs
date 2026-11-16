//! The API's machines, bound to the daemon's place in the mesh.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use axum::http::StatusCode;
use komrade_api_server::{MachinesOps, ServerError};
use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};
use komrade_net::{MachineEntry, Mesh, PairTicket};

use crate::error::IntoServerError;

/// The daemon serves before it has joined the mesh, and goes on serving
/// when it cannot join: until `mesh` holds one, every question about
/// machines is refused.
pub struct CoreMachines {
    mesh: Arc<OnceLock<Mesh>>,
}

impl CoreMachines {
    pub(crate) fn new(mesh: Arc<OnceLock<Mesh>>) -> Self {
        Self { mesh }
    }

    fn mesh(&self) -> Result<&Mesh, ServerError> {
        self.mesh.get().ok_or_else(|| {
            ServerError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "this daemon is not on the mesh: it is still joining, or its log says why it could not",
            )
        })
    }

    fn summary(machine: MachineEntry, reachable: bool) -> MachineSummary {
        MachineSummary {
            name: machine.name.into(),
            id: machine.id.to_string(),
            reachable,
            outbound: machine.outbound,
            inbound: machine.inbound,
        }
    }
}

impl MachinesOps for CoreMachines {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<MachineSummary>, ServerError>> + Send {
        async move {
            let mesh = self.mesh()?;
            let machines = mesh
                .machines()
                .list()
                .map_err(IntoServerError::into_server_error)?;
            // Only a machine this one added lets it in to be asked.
            let reachable = futures::future::join_all(
                machines
                    .iter()
                    .map(|m| async move { m.outbound && mesh.reaches(m).await }),
            )
            .await;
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
                .mesh()?
                .invite()
                .await
                .map_err(IntoServerError::into_server_error)?;
            Ok(PairResponse {
                ticket: ticket.to_string(),
                expires_in_secs: Mesh::INVITE_LASTS.as_secs(),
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
                .mesh()?
                .pair(&request.name, &ticket)
                .await
                .map_err(IntoServerError::into_server_error)?;
            Ok(Self::summary(machine, true))
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(&self, name: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        async move {
            self.mesh()?
                .machines()
                .remove(&name)
                .map(|_| ())
                .map_err(IntoServerError::into_server_error)
        }
    }
}
