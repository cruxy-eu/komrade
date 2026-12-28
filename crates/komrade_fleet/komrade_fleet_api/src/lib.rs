//! What the fleet says over the control plane, as types of its own.
//!
//! The feature `fleet` serves the fleet directory of the daemon as its live state, and declares, changes and
//! removes factories and projects in it. While the fleet is one machine, the directory holds that machine alone, and it
//! is the hub of every factory. Next to the directory it says how the daemon stands on the mesh, and pairs its machine with
//! others. The health of the daemon is a subject of its own.
//!
//! | Type | Is |
//! |---|---|
//! | [`Fleet`] | The feature, as the types that travel for it. |
//! | [`FleetOperation`] | Every operation of the fleet, as one value. |
//! | [`DeclareFactory`], [`ChangeFactory`], [`RemoveFactory`] | The operations, each answered with the [`Factory`] it is about. |
//! | [`DeclareProject`], [`ChangeProject`], [`RemoveProject`] | The operations, each answered with the [`Project`] it is about. |
//! | [`PairMachine`], [`AddMachine`], [`ListMachines`], [`RemoveMachine`] | The operations on the machines that the daemon's one is paired with. |
//! | [`Daemon`], [`Health`], [`ChangePolling`] | How the daemon is doing, as a subject, and the operation that changes what it polls. |
//! | [`Directory`], [`DirectoryChange`] | The live state, and what one part of it is now. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_fleet_api::RemoveProject;
//! use komrade_kernel::ProjectName;
//!
//! let remove = RemoveProject { project: ProjectName::new("gmq").expect("a project name") };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&remove)).expect("written"),
//!     serde_json::json!({ "operation": "remove-project", "project": "gmq" }),
//! );
//! ```

mod factory;
mod health;
mod machines;

use std::collections::BTreeMap;
use std::path::PathBuf;

pub use factory::{
    ChangeFactory, ChangeFactoryError, DeclareFactory, DeclareFactoryError, Factory, RemoveFactory,
    RemoveFactoryError,
};
pub use health::{
    Activity, ChangePolling, ChangePollingError, Daemon, Health, PollingChange, ThisDaemon,
};
use komrade_control_api::{AnyOperation, Feature, Operation};
/// The names that the fleet speaks of, which its types carry.
pub use komrade_kernel::{
    FactoryName, KomradeName, MachineName, NamedRepository, ProjectName, Repository,
    RepositoryCode, WorkspaceAddress,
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

/// The fleet directory: the machines of the fleet, and the factories and the projects declared in it, each by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Directory {
    /// The machine of the daemon that serves it.
    pub this_machine: MachineName,
    /// What I am called in the fleet: my address. It stays the same while a daemon runs, and an older daemon leaves it
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub me: Option<KomradeName>,
    /// Every machine, by name. One that this machine is only [paired](PairedMachine) with is not among them.
    pub machines: Vec<Machine>,
    /// Every factory, by name.
    pub factories: Vec<Factory>,
    /// Every project, by name.
    pub projects: Vec<Project>,
    /// How this machine stands on the mesh.
    pub mesh: Mesh,
}

/// A machine of the fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub name: MachineName,
}

/// A project: its name, its factory, the other names that find it, the repositories it works on, and its directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub name: ProjectName,
    /// The factory it belongs to, by its own name. Its state lives on the hub of that one.
    pub factory: FactoryName,
    /// Its aliases, sorted.
    pub aliases: Vec<ProjectName>,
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
    /// Its directory on the machine of the daemon that serves it, when it has one there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

impl Project {
    /// Whether `name` is its name or one of its aliases.
    pub fn is_called(&self, name: &ProjectName) -> bool {
        &self.name == name || self.aliases.contains(name)
    }
}

/// What one part of the directory is now.
///
/// `{ "change": "project-changed", "project": { … } }`, `{ "change": "project-removed", "name": "gmq" }`, the same two of
/// a factory, or
/// `{ "change": "mesh-changed", "mesh": { "state": "joining" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum DirectoryChange {
    /// The factory was declared, or changed, and is now `factory`.
    FactoryChanged { factory: Factory },
    /// The factory `name` was removed.
    FactoryRemoved { name: FactoryName },
    /// The project was declared, or changed, and is now `project`.
    ProjectChanged { project: Project },
    /// The project `name` was removed.
    ProjectRemoved { name: ProjectName },
    /// This machine stands otherwise on the mesh, or a machine was paired, renamed or removed.
    MeshChanged { mesh: Mesh },
}

impl Directory {
    /// What makes this directory `later`, where only factories, projects and the mesh are other ones: one change for
    /// each. In their order, a project never belongs to a factory that is not there.
    pub fn changes_to(&self, later: &Directory) -> Vec<DirectoryChange> {
        let factories_changed = later
            .factories
            .iter()
            .filter(|factory| !self.factories.contains(factory))
            .map(|factory| DirectoryChange::FactoryChanged {
                factory: factory.clone(),
            });
        let factories_removed = self
            .factories
            .iter()
            .filter(|factory| !later.factories.iter().any(|held| held.name == factory.name))
            .map(|factory| DirectoryChange::FactoryRemoved {
                name: factory.name.clone(),
            });
        let changed = later
            .projects
            .iter()
            .filter(|project| !self.projects.contains(project))
            .map(|project| DirectoryChange::ProjectChanged {
                project: project.clone(),
            });
        let removed = self
            .projects
            .iter()
            .filter(|project| !later.projects.iter().any(|held| held.name == project.name))
            .map(|project| DirectoryChange::ProjectRemoved {
                name: project.name.clone(),
            });
        let mesh = (later.mesh != self.mesh).then(|| DirectoryChange::MeshChanged {
            mesh: later.mesh.clone(),
        });
        factories_changed
            .chain(changed)
            .chain(removed)
            .chain(factories_removed)
            .chain(mesh)
            .collect()
    }

    /// The directory with `change` applied, its factories and its projects kept by name.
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
            DirectoryChange::ProjectChanged { project } => {
                match self
                    .projects
                    .binary_search_by(|held| held.name.cmp(&project.name))
                {
                    Ok(at) => self.projects[at] = project,
                    Err(at) => self.projects.insert(at, project),
                }
            }
            DirectoryChange::ProjectRemoved { name } => {
                self.projects.retain(|project| project.name != name);
            }
            DirectoryChange::MeshChanged { mesh } => self.mesh = mesh,
        }
    }

    /// The factory that `name` finds: the one with that name, or with that alias.
    pub fn factory(&self, name: &FactoryName) -> Option<&Factory> {
        self.factories
            .iter()
            .find(|factory| factory.is_called(name))
    }

    /// The projects of the factory whose own name is `factory`, by name.
    pub fn projects_of(&self, factory: &FactoryName) -> impl Iterator<Item = &Project> {
        self.projects
            .iter()
            .filter(move |project| project.factory == *factory)
    }

    /// The project that `name` finds: the one with that name, or with that alias.
    pub fn project(&self, name: &ProjectName) -> Option<&Project> {
        self.projects.iter().find(|project| project.is_called(name))
    }
}

/// Every operation of the fleet, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum FleetOperation {
    DeclareFactory(DeclareFactory),
    ChangeFactory(ChangeFactory),
    RemoveFactory(RemoveFactory),
    DeclareProject(DeclareProject),
    ChangeProject(ChangeProject),
    RemoveProject(RemoveProject),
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
        DeclareProject::NAME,
        ChangeProject::NAME,
        RemoveProject::NAME,
        PairMachine::NAME,
        AddMachine::NAME,
        ListMachines::NAME,
        RemoveMachine::NAME,
        ChangePolling::NAME,
    ];
}

/// `declare-project`: declare a project of `factory` on `repositories`, known by `aliases` too. With no `factory` it
/// belongs to the only one there is, and is refused when there are several. Answered with the project.
///
/// `directory` is its directory on the daemon's machine, an absolute path, which is made when it is not there; with
/// none it gets one of its name below the daemon's `workspaces_root`. The repositories of the clones in it are the
/// project's too, once the daemon found them, which the live state says.
///
/// `{ "operation": "declare-project", "name": "kp", "factory": "acme", "directory": "/home/tom/git/kp" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclareProject {
    pub name: ProjectName,
    /// By its name or an alias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory: Option<FactoryName>,
    #[serde(default)]
    pub aliases: Vec<ProjectName>,
    /// Each by the URL of its remote, which the project keeps, or as `github.com/owner/name`.
    #[serde(default)]
    pub repositories: Vec<NamedRepository>,
    /// Those that a new workspace takes when none is named, written as `repositories` are, and the project's too. All
    /// of its repositories when there are none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_repositories: Vec<NamedRepository>,
    /// The code of each repository that gets one, unique in the fleet. It makes no repository the project's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub codes: BTreeMap<Repository, RepositoryCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
}

impl Operation for DeclareProject {
    type Feature = Fleet;
    const NAME: &'static str = "declare-project";
    type Answer = Project;
    type Error = DeclareProjectError;
}

/// `change-project`: change the project that `project` finds, by its name or an alias. A part that is there
/// replaces what the project had, and a part that is not leaves it. Only `codes` is taken one by one. Answered with the project as it is now.
///
/// `{ "operation": "change-project", "project": "kp", "aliases": [] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeProject {
    pub project: ProjectName,
    /// The factory that it goes to, by its name or an alias. It has the same hub as the one that it leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory: Option<FactoryName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<ProjectName>>,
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

impl Operation for ChangeProject {
    type Feature = Fleet;
    const NAME: &'static str = "change-project";
    type Answer = Project;
    type Error = ChangeProjectError;
}

/// `remove-project`: remove the project that `project` finds, by its name or an alias.
/// Answered with the project as it was.
///
/// `{ "operation": "remove-project", "project": "gmq" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveProject {
    pub project: ProjectName,
}

impl Operation for RemoveProject {
    type Feature = Fleet;
    const NAME: &'static str = "remove-project";
    type Answer = Project;
    type Error = RemoveProjectError;
}

/// Why a project was not declared.
///
/// With `serde`: `{ "error": "name-taken", "name": "kp", "project": "komrade" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DeclareProjectError {
    /// A project has that name, or the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the project `{project}`'s")]
    NameTaken {
        name: ProjectName,
        project: ProjectName,
    },
    /// Another repository has the code, in this project or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the project `{project}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Repository,
        project: ProjectName,
    },
    /// Another project gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the project `{project}`")]
    CodedElsewhere {
        repository: Repository,
        code: RepositoryCode,
        project: ProjectName,
    },
    /// The directory is another project's on the daemon's machine.
    #[error("the directory `{directory}` is the project `{project}`'s", directory = directory.display())]
    DirectoryTaken {
        directory: PathBuf,
        project: ProjectName,
    },
    /// The directory is no absolute path, could not be made, or is something else than a directory.
    #[error("the directory `{directory}` cannot be a project's: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
    /// The project has its own name among its aliases.
    #[error("a project does not have its own name as an alias")]
    AliasIsName,
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// No factory is named, and there is none.
    #[error(
        "a project belongs to a factory, and none is declared: `komrade factory add` declares one"
    )]
    NoFactory,
    /// No factory is named, and there are several, by their names.
    #[error(
        "a project belongs to a factory, and none is named: it is one of {}",
        listed(factories)
    )]
    FactoryNotNamed { factories: Vec<FactoryName> },
}

/// Why a project was not changed.
///
/// With `serde`: `{ "error": "unknown-project", "name": "gmq" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ChangeProjectError {
    /// No project has that name or alias.
    #[error("no project is called `{name}`")]
    UnknownProject { name: ProjectName },
    /// No factory has the name or the alias that the project is to go to.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// The factory that the project is to go to has another hub, where the state of the project is not.
    #[error(
        "the project `{project}` has its hub at `{hub}`, and the factory `{factory}` at `{factory_hub}`: a project goes to a factory with the same hub alone"
    )]
    AnotherHub {
        project: ProjectName,
        hub: MachineName,
        factory: FactoryName,
        factory_hub: MachineName,
    },
    /// Another project has the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the project `{project}`'s")]
    NameTaken {
        name: ProjectName,
        project: ProjectName,
    },
    /// Another repository has the code, in this project or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the project `{project}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Repository,
        project: ProjectName,
    },
    /// Another project gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the project `{project}`")]
    CodedElsewhere {
        repository: Repository,
        code: RepositoryCode,
        project: ProjectName,
    },
    /// The code of a repository is to be taken away, and no project gives it one.
    #[error("the repository `{repository}` has no code")]
    NoCode { repository: Repository },
    /// The directory is another project's on the daemon's machine.
    #[error("the directory `{directory}` is the project `{project}`'s", directory = directory.display())]
    DirectoryTaken {
        directory: PathBuf,
        project: ProjectName,
    },
    /// The directory is no absolute path, could not be made, or is something else than a directory.
    #[error("the directory `{directory}` cannot be a project's: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
    /// The change gives the project its own name as an alias.
    #[error("a project does not have its own name as an alias")]
    AliasIsName,
}

/// Why a project was not removed.
///
/// With `serde`: `{ "error": "unknown-project", "name": "gmq" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RemoveProjectError {
    /// No project has that name or alias.
    #[error("no project is called `{name}`")]
    UnknownProject { name: ProjectName },
    /// Workspaces are left in it that are neither archived nor a clone, by their addresses. It goes once each was archived or removed.
    #[error(
        "the project `{project}` still has workspaces, which `komrade workspace archive` or `komrade workspace rm` takes away first: {}",
        listed(workspaces)
    )]
    HasWorkspaces {
        project: ProjectName,
        workspaces: Vec<WorkspaceAddress>,
    },
    /// It is not known which workspaces are left in it, so it stays.
    #[error("the project `{project}` may still have workspaces: {reason}")]
    WorkspacesNotKnown {
        project: ProjectName,
        reason: String,
    },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

/// `names`, each as code, one after another.
fn listed<T: std::fmt::Display>(names: &[T]) -> String {
    let named: Vec<_> = names.iter().map(|it| format!("`{it}`")).collect();
    named.join(", ")
}
