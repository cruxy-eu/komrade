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
//! | [`DirectoryStore`], [`FleetStores`] | Where the directory is kept: the contract, and every store of the fleet as one trait. |
//! | [`ProjectFound`], [`factories_of`] | The projects of a machine's configuration, and the factories they become on a daemon's first start. |
//!
//! ```
//! use std::collections::BTreeSet;
//!
//! use komrade_fleet::{Answer, Fleet, Input, Output, Request, RequestId};
//! use komrade_kernel::{FactoryName, MachineName};
//!
//! let laptop = MachineName::new("laptop").expect("a machine name");
//! let (mut fleet, _) = Fleet::founded(laptop, &[]);
//! let outputs = fleet.handle(Input::Asked {
//!     id: RequestId::new(1),
//!     request: Request::DeclareFactory {
//!         name: FactoryName::new("komrade").expect("a factory name"),
//!         aliases: BTreeSet::new(),
//!         repositories: BTreeSet::from(["github.com/cruxy-eu/komrade".parse().expect("a repository")]),
//!         hub: None,
//!     },
//! });
//!
//! assert!(matches!(
//!     outputs.last(),
//!     Some(Output::Answer { answer: Answer::FactoryDeclared(Ok(_)), .. })
//! ));
//! ```
//!
//! Behind the feature `memory`: the stores in memory, for tests and for `komrade-dev`.

mod contracts;
mod directory;
mod fleet;
#[cfg(feature = "memory")]
mod memory;
mod projects;

pub use contracts::{DirectoryStore, DirectoryStoreError, FleetStores};
pub use directory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, FactoryError, FleetDirectory,
    FleetDirectoryError, Machine, RemoveFactoryError,
};
pub use fleet::{Answer, Fleet, FleetEvent, Input, Output, Request, RequestId};
#[cfg(feature = "memory")]
pub use memory::{MemoryDirectoryStore, MemoryFleetStores};
pub use projects::{
    FactoryOfProject, FoundClone, FromProjects, LeftOut, ProjectFound, factories_of,
};
