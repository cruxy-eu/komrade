//! The fleet directory, sans-IO: which machines exist, and which factories are declared, each with its hub.
//!
//! `docs/specs/domains/fleet.md` describes the directory, and `docs/specs/domains/workspaces.md` a factory.
//! While the fleet is one machine, the directory holds this machine alone, which is the hub of every factory.
//!
//! | Type | Is |
//! |---|---|
//! | [`FleetDirectory`] | The aggregate root: this daemon's copy of the directory, with its [`Machine`]s and [`Factory`]s. |
//! | [`Fleet`] | The state machine over it: [`Fleet::handle`] takes an [`Input`] and returns [`Output`]s. |
//! | [`Request`], [`Answer`] | What a client asks, and what it is answered. |
//! | [`FleetEvent`] | What happened to the directory, for the composition root to route. |
//! | [`NamedRepositories`] | The repositories that were named for a factory, each with the URL it was named by. |
//! | [`FactoryDir`] | The directory of a factory on a machine. |
//! | [`FactoryDirs`] | Those of this machine, on its disk: the contract that makes one and finds the clones in it. |
//! | [`Pairing`], [`MeshState`] | The machines that this one is paired with, over the mesh: the contract that pairs, and how this one stands. |
//! | [`DaemonHealth`], [`Health`] | How the daemon of this machine is doing: the contract that says so, and changes what it polls. |
//! | [`DirectoryStore`], [`FleetStores`] | Where the directory is kept: the contract, and every store of the fleet as one trait. |
//!
//! ```
//! use std::collections::{BTreeMap, BTreeSet};
//!
//! use komrade_fleet::{
//!     Answer, FactoryDir, Fleet, Input, NamedRepositories, Output, Request, RequestId,
//! };
//! use komrade_kernel::{FactoryName, MachineName};
//!
//! let laptop = MachineName::new("laptop").expect("a machine name");
//! let root = FactoryDir::new("/srv/factories").expect("a directory");
//! let kp = FactoryDir::new("/git/kp").expect("a directory");
//! let (mut fleet, _) = Fleet::founded(laptop, root);
//! let id = RequestId::new(1);
//!
//! let asked = fleet.handle(Input::Asked {
//!     id,
//!     request: Request::DeclareFactory {
//!         name: FactoryName::new("kp").expect("a factory name"),
//!         aliases: BTreeSet::new(),
//!         repositories: NamedRepositories::default(),
//!         default_repositories: NamedRepositories::default(),
//!         codes: BTreeMap::new(),
//!         hub: None,
//!         directory: Some(kp.clone()),
//!     },
//! });
//! assert_eq!(asked, [Output::MakeDirectory { id, directory: kp.clone() }]);
//!
//! let made = fleet.handle(Input::DirectoryMade { id, made: Ok(kp.clone()) });
//! assert!(matches!(made.as_slice(), [Output::Save { .. }]));
//!
//! let kept = fleet.handle(Input::Saved { id, saved: Ok(()) });
//! assert!(kept.iter().any(|output| matches!(
//!     output,
//!     Output::Answer { answer: Answer::FactoryDeclared(Ok(_)), .. }
//! )));
//! assert!(kept.contains(&Output::Search { directory: kp }));
//! ```
//!
//! Behind the feature `memory`: the stores and the directories in memory, for tests and for `komrade-dev`.

mod contracts;
mod directory;
mod factory_dir;
mod fleet;
mod health;
#[cfg(feature = "memory")]
mod memory;
mod named_repositories;
mod pairing;

pub use contracts::{
    DirectoryStore, DirectoryStoreError, FactoryDirs, FactoryDirsError, FactoryWorkspaces,
    FactoryWorkspacesError, FleetStores, FoundClone,
};
pub use directory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, FactoryError, FleetDirectory,
    FleetDirectoryError, Machine, RemoveFactoryError,
};
pub use factory_dir::{FactoryDir, FactoryDirError};
pub use fleet::{Answer, Fleet, FleetEvent, Input, Output, Request, RequestId};
pub use health::{Activity, DaemonHealth, Health, PollingChange};
#[cfg(feature = "memory")]
pub use memory::{
    MemoryDaemonHealth, MemoryDirectoryStore, MemoryFactoryDirs, MemoryFactoryWorkspaces,
    MemoryFleetStores, MemoryPairing,
};
pub use named_repositories::NamedRepositories;
pub use pairing::{
    AddMachineError, Invitation, ListMachinesError, MeshState, OffMesh, PairMachineError,
    PairedMachine, Pairing, PairingTicket, Reach, RemoveMachineError,
};
