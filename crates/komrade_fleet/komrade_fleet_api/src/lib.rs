//! What the fleet says over the control plane, as types of its own.
//!
//! The feature `fleet` serves the fleet directory of the daemon as its live state, and declares, changes and
//! removes factories in it. While the fleet is one machine, the directory holds that machine alone, and it is the
//! hub of every factory. Next to the directory it says how the daemon stands on the mesh, and pairs its machine with
//! others. The health of the daemon is a subject of its own.
//!
//! | Type | Is |
//! |---|---|
//! | [`Fleet`] | The feature, as the types that travel for it. |
//! | [`FleetOperation`] | Every operation of the fleet, as one value. |
//! | [`DeclareFactory`], [`ChangeFactory`], [`RemoveFactory`] | The operations, each answered with the [`Factory`] it is about. |
//! | [`PairMachine`], [`AddMachine`], [`ListMachines`], [`RemoveMachine`] | The operations on the machines that the daemon's one is paired with. |
//! | [`Daemon`], [`Health`], [`ChangePolling`] | How the daemon is doing, as a subject, and the operation that changes what it polls. |
//! | [`Directory`], [`DirectoryChange`] | The live state, and what one part of it is now. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_fleet_api::RemoveFactory;
//! use komrade_kernel::FactoryName;
//!
//! let remove = RemoveFactory { factory: FactoryName::new("gmq").expect("a factory name") };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&remove)).expect("written"),
//!     serde_json::json!({ "operation": "remove-factory", "factory": "gmq" }),
//! );
//! ```

mod health;
mod machines;

use std::collections::BTreeMap;
use std::path::PathBuf;

pub use health::{
    Activity, ChangePolling, ChangePollingError, Daemon, Health, PollingChange, ThisDaemon,
};
use komrade_control_api::{AnyOperation, Feature, Operation};
/// The names that the fleet speaks of, which its types carry.
pub use komrade_kernel::{
    FactoryName, MachineName, NamedRepository, Repository, RepositoryCode, WorkspaceAddress,
};
pub use machines::{
    AddMachine, AddMachineError, Invitation, ListMachines, ListMachinesError, ListedMachine, Mesh,
    OffMesh, PairMachine, PairMachineError, PairedMachine, PairingTicket, Reach, RemoveMachine,
    RemoveMachineError,
};
use serde::{Deserialize, Serialize};

/// The fleet, as a feature of the control plane: `/api/fleet/operations` and `/api/fleet/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fleet;

impl Feature for Fleet {
    const NAME: &'static str = "fleet";
    type Operation = FleetOperation;
    type State = Directory;
    type Change = DirectoryChange;
}

/// The fleet directory: the machines of the fleet, and the factories declared in it, each by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Directory {
    /// The machine of the daemon that serves it.
    pub this_machine: MachineName,
    /// Every machine, by name. One that this machine is only [paired](PairedMachine) with is not among them.
    pub machines: Vec<Machine>,
    /// Every factory, by name.
    pub factories: Vec<Factory>,
    /// How this machine stands on the mesh. An older daemon does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<Mesh>,
}

/// A machine of the fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub name: MachineName,
}

/// A factory: its name, the other names that find it, the repositories it works on, its hub, and its directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Factory {
    pub name: FactoryName,
    /// Its aliases, sorted.
    pub aliases: Vec<FactoryName>,
    /// Its repositories, sorted: those that were named for it, and those of the clones found in its directory.
    /// There may be none yet.
    pub repositories: Vec<Repository>,
    /// Those of them that a new workspace takes when none is named, sorted. All of them when there are none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_repositories: Vec<Repository>,
    /// The code of each repository that it gives one, which a pull request is shown with, `kp#13`:
    /// `{ "github.com/acme/platform": "kp" }`. No key when it gives none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codes: BTreeMap<Repository, RepositoryCode>,
    /// The machine its state lives on.
    pub hub: MachineName,
    /// Its directory on the machine of the daemon that serves it, when it has one there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

impl Factory {
    /// Whether `name` is its name or one of its aliases.
    pub fn is_called(&self, name: &FactoryName) -> bool {
        &self.name == name || self.aliases.contains(name)
    }
}

/// What one part of the directory is now.
///
/// `{ "change": "factory-changed", "factory": { … } }`, `{ "change": "factory-removed", "name": "gmq" }` or
/// `{ "change": "mesh-changed", "mesh": { "state": "joining" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum DirectoryChange {
    /// The factory was declared, or changed, and is now `factory`.
    FactoryChanged { factory: Factory },
    /// The factory `name` was removed.
    FactoryRemoved { name: FactoryName },
    /// This machine stands otherwise on the mesh, or a machine was paired, renamed or removed.
    MeshChanged { mesh: Mesh },
}

impl Directory {
    /// What makes this directory `later`, where only factories and the mesh are other ones: one change for each.
    pub fn changes_to(&self, later: &Directory) -> Vec<DirectoryChange> {
        let changed = later
            .factories
            .iter()
            .filter(|factory| !self.factories.contains(factory))
            .map(|factory| DirectoryChange::FactoryChanged {
                factory: factory.clone(),
            });
        let removed = self
            .factories
            .iter()
            .filter(|factory| !later.factories.iter().any(|held| held.name == factory.name))
            .map(|factory| DirectoryChange::FactoryRemoved {
                name: factory.name.clone(),
            });
        let mesh = later
            .mesh
            .iter()
            .filter(|mesh| self.mesh.as_ref() != Some(mesh))
            .map(|mesh| DirectoryChange::MeshChanged { mesh: mesh.clone() });
        changed.chain(removed).chain(mesh).collect()
    }

    /// The directory with `change` applied, its factories kept by name.
    pub fn apply(&mut self, change: DirectoryChange) {
        match change {
            DirectoryChange::FactoryChanged { factory } => {
                match self
                    .factories
                    .binary_search_by(|held| held.name.cmp(&factory.name))
                {
                    Ok(at) => self.factories[at] = factory,
                    Err(at) => self.factories.insert(at, factory),
                }
            }
            DirectoryChange::FactoryRemoved { name } => {
                self.factories.retain(|factory| factory.name != name);
            }
            DirectoryChange::MeshChanged { mesh } => self.mesh = Some(mesh),
        }
    }

    /// The factory that `name` finds: the one with that name, or with that alias.
    pub fn factory(&self, name: &FactoryName) -> Option<&Factory> {
        self.factories
            .iter()
            .find(|factory| factory.is_called(name))
    }
}

/// Every operation of the fleet, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum FleetOperation {
    DeclareFactory(DeclareFactory),
    ChangeFactory(ChangeFactory),
    RemoveFactory(RemoveFactory),
    PairMachine(PairMachine),
    AddMachine(AddMachine),
    ListMachines(ListMachines),
    RemoveMachine(RemoveMachine),
    ChangePolling(ChangePolling),
}

impl AnyOperation for FleetOperation {
    const NAMES: &'static [&'static str] = &[
        DeclareFactory::NAME,
        ChangeFactory::NAME,
        RemoveFactory::NAME,
        PairMachine::NAME,
        AddMachine::NAME,
        ListMachines::NAME,
        RemoveMachine::NAME,
        ChangePolling::NAME,
    ];
}

/// `declare-factory`: declare a factory on `repositories`, known by `aliases` too, with its state at `hub`, or at the
/// daemon's machine when none is named. Answered with the factory.
///
/// `directory` is its directory on the daemon's machine, an absolute path, which is made when it is not there; with
/// none it gets one of its name below the daemon's `workspaces_root`. The repositories of the clones in it are the
/// factory's too, once the daemon found them, which the live state says.
///
/// `{ "operation": "declare-factory", "name": "kp", "directory": "/home/tom/git/kp" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclareFactory {
    pub name: FactoryName,
    #[serde(default)]
    pub aliases: Vec<FactoryName>,
    /// Each by the URL of its remote, which the factory keeps, or as `github.com/owner/name`.
    #[serde(default)]
    pub repositories: Vec<NamedRepository>,
    /// Those that a new workspace takes when none is named, written as `repositories` are, and the factory's too. All
    /// of its repositories when there are none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_repositories: Vec<NamedRepository>,
    /// The code of each repository that gets one, unique in the fleet. It makes no repository the factory's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codes: BTreeMap<Repository, RepositoryCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<MachineName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

impl Operation for DeclareFactory {
    type Feature = Fleet;
    const NAME: &'static str = "declare-factory";
    type Answer = Factory;
    type Error = DeclareFactoryError;
}

/// `change-factory`: change the factory that `factory` finds, by its name or an alias. A part that is there
/// replaces what the factory had, and a part that is not leaves it. Only `codes` is taken one by one. Answered with the factory as it is now.
///
/// `{ "operation": "change-factory", "factory": "kp", "aliases": [] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeFactory {
    pub factory: FactoryName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<FactoryName>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repositories: Option<Vec<NamedRepository>>,
    /// Those that a new workspace takes when none is named. With an empty list it takes all of them again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_repositories: Option<Vec<NamedRepository>>,
    /// The code that each of these repositories has from now on, or `null` to take away the one it has:
    /// `{ "github.com/acme/platform": "kp" }`. A repository that is not here keeps its code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codes: BTreeMap<Repository, Option<RepositoryCode>>,
    /// Its directory on the daemon's machine, an absolute path, which is made when it is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

impl Operation for ChangeFactory {
    type Feature = Fleet;
    const NAME: &'static str = "change-factory";
    type Answer = Factory;
    type Error = ChangeFactoryError;
}

/// `remove-factory`: remove the factory that `factory` finds, by its name or an alias.
/// Answered with the factory as it was.
///
/// `{ "operation": "remove-factory", "factory": "gmq" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveFactory {
    pub factory: FactoryName,
}

impl Operation for RemoveFactory {
    type Feature = Fleet;
    const NAME: &'static str = "remove-factory";
    type Answer = Factory;
    type Error = RemoveFactoryError;
}

/// Why a factory was not declared.
///
/// With `serde`: `{ "error": "name-taken", "name": "kp", "factory": "komrade" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DeclareFactoryError {
    /// A factory has that name, or the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the factory `{factory}`'s")]
    NameTaken {
        name: FactoryName,
        factory: FactoryName,
    },
    /// Another repository has the code, in this factory or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the factory `{factory}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Repository,
        factory: FactoryName,
    },
    /// Another factory gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the factory `{factory}`")]
    CodedElsewhere {
        repository: Repository,
        code: RepositoryCode,
        factory: FactoryName,
    },
    /// The directory is another factory's on the daemon's machine.
    #[error("the directory `{directory}` is the factory `{factory}`'s", directory = directory.display())]
    DirectoryTaken {
        directory: PathBuf,
        factory: FactoryName,
    },
    /// The directory is no absolute path, could not be made, or is something else than a directory.
    #[error("the directory `{directory}` cannot be a factory's: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
    /// The factory has its own name among its aliases.
    #[error("a factory does not have its own name as an alias")]
    AliasIsName,
    /// The hub is no machine of the fleet.
    #[error("no machine of the fleet is called `{hub}`")]
    UnknownHub { hub: MachineName },
}

/// Why a factory was not changed.
///
/// With `serde`: `{ "error": "unknown-factory", "name": "gmq" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ChangeFactoryError {
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// Another factory has the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the factory `{factory}`'s")]
    NameTaken {
        name: FactoryName,
        factory: FactoryName,
    },
    /// Another repository has the code, in this factory or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the factory `{factory}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Repository,
        factory: FactoryName,
    },
    /// Another factory gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the factory `{factory}`")]
    CodedElsewhere {
        repository: Repository,
        code: RepositoryCode,
        factory: FactoryName,
    },
    /// The code of a repository is to be taken away, and no factory gives it one.
    #[error("the repository `{repository}` has no code")]
    NoCode { repository: Repository },
    /// The directory is another factory's on the daemon's machine.
    #[error("the directory `{directory}` is the factory `{factory}`'s", directory = directory.display())]
    DirectoryTaken {
        directory: PathBuf,
        factory: FactoryName,
    },
    /// The directory is no absolute path, could not be made, or is something else than a directory.
    #[error("the directory `{directory}` cannot be a factory's: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
    /// The change gives the factory its own name as an alias.
    #[error("a factory does not have its own name as an alias")]
    AliasIsName,
}

/// Why a factory was not removed.
///
/// With `serde`: `{ "error": "unknown-factory", "name": "gmq" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RemoveFactoryError {
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// Workspaces are left in it that are neither archived nor a clone, by their addresses. It goes once each was archived or removed.
    #[error(
        "the factory `{factory}` still has workspaces, and no command archives or removes one yet: {}",
        listed(workspaces)
    )]
    HasWorkspaces {
        factory: FactoryName,
        workspaces: Vec<WorkspaceAddress>,
    },
    /// It is not known which workspaces are left in it, so it stays.
    #[error("the factory `{factory}` may still have workspaces: {reason}")]
    WorkspacesNotKnown {
        factory: FactoryName,
        reason: String,
    },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

fn listed(workspaces: &[WorkspaceAddress]) -> String {
    let named: Vec<_> = workspaces.iter().map(|it| format!("`{it}`")).collect();
    named.join(", ")
}
