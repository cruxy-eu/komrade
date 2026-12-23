//! The daemon's place on the mesh, and the API's machines, bound to it.

use std::future::Future;
use std::sync::Arc;

use axum::http::StatusCode;
use komrade_api_server::{MachinesOps, ServerError};
use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};
use komrade_fleet::OffMesh;
use komrade_net::{MachineEntry, Mesh, PairTicket};
use tokio::sync::watch;

use crate::error::IntoServerError;

/// The daemon's place on the mesh, or why it has none. A clone is the same place.
///
/// A daemon without a relay is local: it connects to no machine and none
/// connects to it. One with a relay serves before it has joined the mesh, and
/// goes on serving when it cannot join.
#[derive(Clone)]
pub struct MeshPlace {
    place: Arc<watch::Sender<Result<Mesh, OffMesh>>>,
}

impl MeshPlace {
    /// The place of a daemon without a relay, which has none for good.
    pub fn local() -> Self {
        Self::off(OffMesh::Local)
    }

    /// The place of a daemon that is still to join.
    pub fn joining() -> Self {
        Self::off(OffMesh::Joining)
    }

    fn off(why: OffMesh) -> Self {
        Self {
            place: Arc::new(watch::Sender::new(Err(why))),
        }
    }

    /// The daemon joined, and `mesh` is its place from now on.
    pub fn joined(&self, mesh: Mesh) {
        let _before = self.place.send_replace(Ok(mesh));
    }

    /// The daemon could not join, and runs without the mesh.
    pub fn not_joined(&self, reason: String) {
        let _before = self.place.send_replace(Err(OffMesh::NotJoined { reason }));
    }

    /// The mesh, once the daemon joined it.
    pub fn mesh(&self) -> Result<Mesh, OffMesh> {
        self.place.borrow().clone()
    }

    pub(crate) fn changes(&self) -> watch::Receiver<Result<Mesh, OffMesh>> {
        self.place.subscribe()
    }
}

/// Until the daemon joined the mesh, every question about machines is refused.
pub struct CoreMachines {
    place: MeshPlace,
}

impl CoreMachines {
    pub(crate) fn new(place: MeshPlace) -> Self {
        Self { place }
    }

    fn mesh(&self) -> Result<Mesh, ServerError> {
        self.place
            .mesh()
            .map_err(|off| ServerError::new(StatusCode::SERVICE_UNAVAILABLE, off.to_string()))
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
                    .map(async |m| m.outbound && mesh.reaches(m).await),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_local_daemon_says_how_to_connect_machines() {
        let machines = CoreMachines::new(MeshPlace::local());

        let refused = machines.list().await.unwrap_err();

        assert!(refused.is_internal());
        assert!(refused.to_string().contains("relay_url"));
    }

    #[tokio::test]
    async fn a_daemon_that_has_not_joined_yet_refuses_its_machines() {
        let machines = CoreMachines::new(MeshPlace::joining());

        let refused = machines.pair().await.unwrap_err();

        assert!(refused.is_internal());
        assert!(refused.to_string().contains("joining"));
    }
}
