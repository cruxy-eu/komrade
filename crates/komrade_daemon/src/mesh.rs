//! The daemon's place on the mesh.

use std::sync::Arc;

use komrade_fleet::OffMesh;
use komrade_net::Mesh;
use tokio::sync::watch;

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
