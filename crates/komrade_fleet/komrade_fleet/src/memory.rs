//! The stores of the fleet and the directories of its factories in memory: for tests, and for `komrade-dev`.

use std::collections::BTreeSet;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};
use std::time::Duration;

use komrade_kernel::{FactoryName, MachineName, WorkspaceAddress};

use crate::contracts::{
    DirectoryStore, DirectoryStoreError, FactoryDirs, FactoryDirsError, FactoryWorkspaces,
    FactoryWorkspacesError, FleetStores, FoundClone,
};
use crate::directory::FleetDirectory;
use crate::factory_dir::FactoryDir;
use crate::health::{Activity, DaemonHealth, Health, PollingChange};
use crate::pairing::{
    AddMachineError, Invitation, ListMachinesError, MeshState, OffMesh, PairMachineError,
    PairedMachine, Pairing, PairingTicket, Reach, RemoveMachineError,
};

/// A [`DirectoryStore`] that keeps the directory in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemoryDirectoryStore {
    kept: Mutex<Kept>,
}

#[derive(Debug, Default)]
struct Kept {
    directory: Option<FleetDirectory>,
    unavailable: bool,
}

impl MemoryDirectoryStore {
    /// A store that has kept no directory.
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that has kept `directory`.
    pub fn with(directory: FleetDirectory) -> Self {
        Self {
            kept: Mutex::new(Kept {
                directory: Some(directory),
                unavailable: false,
            }),
        }
    }

    /// A store that fails whatever it is asked.
    pub fn unavailable() -> Self {
        Self {
            kept: Mutex::new(Kept {
                directory: None,
                unavailable: true,
            }),
        }
    }

    /// From now on the store fails whatever it is asked, and keeps what it kept.
    pub fn fail(&self) {
        self.locked().unavailable = true;
    }

    /// The directory it keeps now.
    pub fn kept(&self) -> Option<FleetDirectory> {
        self.locked().directory.clone()
    }

    fn locked(&self) -> MutexGuard<'_, Kept> {
        self.kept
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

const UNAVAILABLE: &str = "the store in memory was made to fail";

impl DirectoryStore for MemoryDirectoryStore {
    async fn load(&self) -> Result<Option<FleetDirectory>, DirectoryStoreError> {
        let kept = self.locked();
        if kept.unavailable {
            return Err(DirectoryStoreError {
                reason: UNAVAILABLE.into(),
            });
        }
        Ok(kept.directory.clone())
    }

    async fn save(&self, directory: &FleetDirectory) -> Result<(), DirectoryStoreError> {
        let mut kept = self.locked();
        if kept.unavailable {
            return Err(DirectoryStoreError {
                reason: UNAVAILABLE.into(),
            });
        }
        kept.directory = Some(directory.clone());
        Ok(())
    }
}

/// Every store of the fleet in memory.
#[derive(Debug, Default)]
pub struct MemoryFleetStores {
    directory: MemoryDirectoryStore,
}

impl MemoryFleetStores {
    /// Stores that have kept nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores over `directory`.
    pub fn over(directory: MemoryDirectoryStore) -> Self {
        Self { directory }
    }
}

impl FleetStores for MemoryFleetStores {
    type DirectoryStore = MemoryDirectoryStore;

    fn directory(&self) -> &MemoryDirectoryStore {
        &self.directory
    }
}

/// Directories in memory: every one is there as soon as it is made, and holds the clones it is told of.
#[derive(Debug, Default)]
pub struct MemoryFactoryDirs {
    clones: BTreeSet<FoundClone>,
    refused: Option<FactoryDir>,
}

impl MemoryFactoryDirs {
    /// Directories that hold `clones`, each below the directories its path is below.
    pub fn holding(clones: impl IntoIterator<Item = FoundClone>) -> Self {
        Self {
            clones: clones.into_iter().collect(),
            refused: None,
        }
    }

    /// The same directories, of which `directory` cannot be made.
    #[must_use]
    pub fn refusing(self, directory: FactoryDir) -> Self {
        Self {
            refused: Some(directory),
            ..self
        }
    }
}

impl FactoryDirs for MemoryFactoryDirs {
    async fn make(&self, directory: &FactoryDir) -> Result<FactoryDir, FactoryDirsError> {
        if self.refused.as_ref() == Some(directory) {
            return Err(FactoryDirsError {
                reason: "the directory in memory was made to fail".into(),
            });
        }
        Ok(directory.clone())
    }

    async fn clones_in(&self, directory: &FactoryDir) -> BTreeSet<FoundClone> {
        self.clones
            .iter()
            .filter(|clone| directory.holds(&clone.path))
            .cloned()
            .collect()
    }
}

/// The workspaces of the factories in memory: none, until it is told of some.
#[derive(Debug)]
pub struct MemoryFactoryWorkspaces {
    left: Mutex<Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>>,
}

impl Default for MemoryFactoryWorkspaces {
    fn default() -> Self {
        Self {
            left: Mutex::new(Ok(BTreeSet::new())),
        }
    }
}

impl MemoryFactoryWorkspaces {
    /// From now on `left` are the workspaces of every factory, or they are not known.
    pub fn state(&self, left: Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>) {
        *self.locked() = left;
    }

    fn locked(&self) -> MutexGuard<'_, Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError>> {
        self.left
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl FactoryWorkspaces for MemoryFactoryWorkspaces {
    async fn left_in(
        &self,
        factory: &FactoryName,
    ) -> Result<BTreeSet<WorkspaceAddress>, FactoryWorkspacesError> {
        let mut left = self.locked().clone()?;
        left.retain(|workspace| workspace.factory == *factory);
        Ok(left)
    }
}

/// A value that whoever waits for another one is woken by. A clone is the same value.
#[derive(Debug, Clone)]
struct Told<T>(Arc<Mutex<(T, Vec<Waker>)>>);

impl<T: Clone + PartialEq> Told<T> {
    fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new((value, Vec::new()))))
    }

    fn get(&self) -> T {
        self.locked().0.clone()
    }

    fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let (changed, woken) = {
            let mut held = self.locked();
            (change(&mut held.0), std::mem::take(&mut held.1))
        };
        woken.into_iter().for_each(Waker::wake);
        changed
    }

    async fn after(&self, seen: &T) -> T {
        poll_fn(|context| {
            let mut held = self.locked();
            if held.0 != *seen {
                return Poll::Ready(held.0.clone());
            }
            held.1.push(context.waker().clone());
            Poll::Pending
        })
        .await
    }

    fn locked(&self) -> MutexGuard<'_, (T, Vec<Waker>)> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Pairing in memory: there is no other machine, and the [ticket of](Self::ticket_of) any but this one pairs.
/// A clone is the same machine.
#[derive(Debug, Clone)]
pub struct MemoryPairing {
    state: Told<MeshState>,
}

impl MemoryPairing {
    /// What every ticket starts with, before the ID of the machine that handed it out.
    const TICKET: &str = "secret-of-";

    /// The ticket that the machine `id` hands out.
    pub fn ticket_of(id: &str) -> PairingTicket {
        PairingTicket::new(format!("{}{id}", Self::TICKET))
    }

    /// The pairing of a machine that stands so on the mesh.
    pub fn with(state: MeshState) -> Self {
        Self {
            state: Told::new(state),
        }
    }

    /// From now on this machine stands so on the mesh.
    pub fn tell(&self, state: MeshState) {
        self.state.change(|held| *held = state);
    }

    fn changed<T, E>(
        &self,
        off: impl FnOnce(OffMesh) -> E,
        change: impl FnOnce(&str, &mut Vec<PairedMachine>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.state.change(|state| match state {
            MeshState::Joined { id, machines } => change(id, machines),
            MeshState::Off(error) => Err(off(error.clone())),
        })
    }
}

/// The pairing of a daemon without a relay.
impl Default for MemoryPairing {
    fn default() -> Self {
        Self::with(MeshState::Off(OffMesh::Local))
    }
}

impl Pairing for MemoryPairing {
    async fn state(&self) -> MeshState {
        self.state.get()
    }

    async fn state_after(&self, seen: &MeshState) -> MeshState {
        self.state.after(seen).await
    }

    async fn invite(&self) -> Result<Invitation, PairMachineError> {
        match self.state.get() {
            MeshState::Joined { id, .. } => Ok(Invitation {
                ticket: Self::ticket_of(&id),
                lasts: Duration::from_secs(600),
            }),
            MeshState::Off(error) => Err(PairMachineError::OffMesh { error }),
        }
    }

    async fn add(
        &self,
        name: &MachineName,
        ticket: &PairingTicket,
    ) -> Result<PairedMachine, AddMachineError> {
        self.changed(
            |error| AddMachineError::OffMesh { error },
            |own, machines| {
                let Some(id) = ticket.as_str().strip_prefix(Self::TICKET) else {
                    return Err(AddMachineError::NotATicket);
                };
                if id == own {
                    return Err(AddMachineError::OwnTicket);
                }
                if machines
                    .iter()
                    .any(|held| held.name == *name && held.id != id)
                {
                    return Err(AddMachineError::NameTaken { name: name.clone() });
                }
                let inbound = machines.iter().any(|held| held.id == id && held.inbound);
                machines.retain(|held| held.id != id);
                let machine = PairedMachine {
                    name: name.clone(),
                    id: id.to_owned(),
                    outbound: true,
                    inbound,
                };
                machines.push(machine.clone());
                Ok(machine)
            },
        )
    }

    async fn list(&self) -> Result<Vec<(PairedMachine, Reach)>, ListMachinesError> {
        match self.state.get() {
            MeshState::Joined { machines, .. } => Ok(machines
                .into_iter()
                .map(|machine| {
                    let reach = match machine.outbound {
                        true => Reach::Answers,
                        false => Reach::NotAsked,
                    };
                    (machine, reach)
                })
                .collect()),
            MeshState::Off(error) => Err(ListMachinesError::OffMesh { error }),
        }
    }

    async fn remove(&self, name: &MachineName) -> Result<PairedMachine, RemoveMachineError> {
        self.changed(
            |error| RemoveMachineError::OffMesh { error },
            |_, machines| match machines.iter().position(|held| held.name == *name) {
                Some(at) => Ok(machines.remove(at)),
                None => Err(RemoveMachineError::UnknownMachine { name: name.clone() }),
            },
        )
    }
}

/// The health of a daemon in memory, which is active and polls GitHub until it is told otherwise.
/// A clone is the same daemon.
#[derive(Debug, Clone)]
pub struct MemoryDaemonHealth {
    health: Told<Health>,
}

impl Default for MemoryDaemonHealth {
    fn default() -> Self {
        Self {
            health: Told::new(Health {
                activity: Activity::Active,
                github_polling: true,
            }),
        }
    }
}

impl DaemonHealth for MemoryDaemonHealth {
    fn health(&self) -> Health {
        self.health.get()
    }

    async fn health_after(&self, seen: Health) -> Health {
        self.health.after(&seen).await
    }

    fn change_polling(&self, change: PollingChange) -> Health {
        self.health.change(|health| {
            match change {
                PollingChange::Start => health.activity = Activity::Active,
                PollingChange::Stop => health.activity = Activity::Idle,
                PollingChange::EnableGithub => health.github_polling = true,
                PollingChange::DisableGithub => health.github_polling = false,
            }
            *health
        })
    }
}
