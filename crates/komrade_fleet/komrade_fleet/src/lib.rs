//! The fleet directory, sans-IO: which machines exist, and which factories are declared, each with its
//! hub and its projects.
//!
//! `docs/specs/domains/fleet.md` describes the directory, and `docs/specs/domains/workspaces.md` a factory and a
//! project.
//! While the fleet is one machine, the directory holds this machine alone, which is the hub of every factory.
//!
//! | Type | Is |
//! |---|---|
//! | [`FleetDirectory`] | The aggregate root: this daemon's copy of the directory, with its [`Machine`]s, its [`Factory`] entries and its [`Project`]s. |
//! | [`Fleet`] | The state machine over it: [`Fleet::handle`] takes an [`Input`] and returns [`Output`]s. |
//! | [`Request`], [`Answer`] | What a client asks, and what it is answered. |
//! | [`FleetEvent`] | What happened to the directory, for the composition root to route. |
//! | [`NamedRepositories`] | The repositories that were named for a project, each with the URL it was named by. |
//! | [`ProjectDir`] | The directory of a project on a machine. |
//! | [`ProjectDirs`] | Those of this machine, on its disk: the contract that makes one and finds the clones in it. |
//! | [`Pairing`], [`MeshState`] | The machines that this one is paired with, over the mesh: the contract that pairs, and how this one stands. |
//! | [`DaemonHealth`], [`Health`] | How the daemon of this machine is doing: the contract that says so, and changes what it polls. |
//! | [`DirectoryStore`], [`FleetStores`] | Where the directory is kept: the contract, and every store of the fleet as one trait. |
//! | [`PollingStore`], [`PollingChoice`] | Where the daemon keeps what it was last told to poll. |
//!
//! ```
//! use std::collections::{BTreeMap, BTreeSet};
//!
//! use komrade_fleet::{
//!     Answer, ProjectDir, Fleet, Input, NamedRepositories, Output, Request, RequestId,
//! };
//! use komrade_kernel::{FactoryName, KomradeName, MachineName, ProjectName};
//!
//! let laptop = MachineName::new("laptop").expect("a machine name");
//! let tom = KomradeName::new("tom").expect("a name");
//! let root = ProjectDir::new("/srv/projects").expect("a directory");
//! let kp = ProjectDir::new("/git/kp").expect("a directory");
//! let (mut fleet, _) = Fleet::founded(laptop, tom, root);
//!
//! let acme = RequestId::new(1);
//! fleet.handle(Input::Asked {
//!     id: acme,
//!     request: Request::DeclareFactory {
//!         name: FactoryName::new("acme").expect("a factory name"),
//!         aliases: BTreeSet::new(),
//!         hub: None,
//!     },
//! });
//! fleet.handle(Input::Saved { id: acme, saved: Ok(()) });
//!
//! let id = RequestId::new(2);
//! let asked = fleet.handle(Input::Asked {
//!     id,
//!     request: Request::DeclareProject {
//!         name: ProjectName::new("kp").expect("a project name"),
//!         factory: Some(FactoryName::new("acme").expect("a factory name")),
//!         aliases: BTreeSet::new(),
//!         repositories: NamedRepositories::default(),
//!         default_repositories: NamedRepositories::default(),
//!         codes: BTreeMap::new(),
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
//!     Output::Answer { answer: Answer::ProjectDeclared(Ok(_)), .. }
//! )));
//! assert!(kept.contains(&Output::Search { directory: kp }));
//! ```
//!
//! Behind the feature `memory`: the stores and the directories in memory, for tests and for `komrade-dev`.

mod contracts;
mod directory;
mod factory;
mod fleet;
mod health;
#[cfg(feature = "memory")]
mod memory;
mod named_repositories;
mod pairing;
mod project_dir;

pub use contracts::{
    DirectoryStore, DirectoryStoreError, FleetStores, FoundClone, LoadedDirectory, PollingStore,
    PollingStoreError, ProjectDirs, ProjectDirsError, ProjectWorkspaces, ProjectWorkspacesError,
    ReadBack,
};
pub use directory::{
    ChangeProjectError, DeclareProjectError, FleetDirectory, FleetDirectoryError, Machine, Project,
    ProjectChange, ProjectError, RemoveProjectError,
};
pub use factory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, FactoryError,
    RemoveFactoryError,
};
pub use fleet::{Answer, Fleet, FleetEvent, Input, Output, Request, RequestId};
pub use health::{Activity, DaemonHealth, Health, PollingChange, PollingChoice};
#[cfg(feature = "memory")]
pub use memory::{
    MemoryDaemonHealth, MemoryDirectoryStore, MemoryFleetStores, MemoryPairing, MemoryPollingStore,
    MemoryProjectDirs, MemoryProjectWorkspaces,
};
pub use named_repositories::NamedRepositories;
pub use pairing::{
    AddMachineError, Invitation, ListMachinesError, MeshState, OffMesh, PairMachineError,
    PairedMachine, Pairing, PairingTicket, Reach, RemoveMachineError,
};
pub use project_dir::{ProjectDir, ProjectDirError};
