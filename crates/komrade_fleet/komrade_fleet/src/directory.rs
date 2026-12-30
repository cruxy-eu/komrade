//! The fleet directory: the aggregate root, and the entries it holds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use komrade_kernel::{
    FactoryName, KomradeName, MachineName, ProjectName, Repository, RepositoryCode,
    WorkspaceAddress,
};

use crate::contracts::{DirectoryStoreError, ProjectWorkspacesError};
use crate::factory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, RemoveFactoryError, listed,
};
use crate::named_repositories::NamedRepositories;
use crate::project_dir::ProjectDir;

/// A machine of the fleet: a computer that runs a komrade daemon, with the directory of each project on it.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// Its key, its labels and its capacity come with the fleet of several machines, milestone F of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    name: MachineName,
    directories: BTreeMap<ProjectName, ProjectDir>,
}

impl Machine {
    /// The machine `name`, with no project on it.
    pub fn new(name: MachineName) -> Self {
        Self::with_directories(name, BTreeMap::new())
    }

    /// The machine `name`, with the directory of each project on it, by the project's name.
    pub fn with_directories(
        name: MachineName,
        directories: BTreeMap<ProjectName, ProjectDir>,
    ) -> Self {
        Self { name, directories }
    }

    pub fn name(&self) -> &MachineName {
        &self.name
    }

    /// The directory of each project that has one on this machine, by the project's name.
    pub fn directories(&self) -> &BTreeMap<ProjectName, ProjectDir> {
        &self.directories
    }

    /// The project that `path` belongs to on this machine: of those whose directory holds it, the deepest.
    pub fn project_at(&self, path: &Path) -> Option<&ProjectName> {
        self.directories
            .iter()
            .filter(|(_, directory)| directory.holds(path))
            .max_by_key(|(_, directory)| directory.as_path().components().count())
            .map(|(project, _)| project)
    }

    /// The project other than `except` that has `directory` on this machine.
    fn owner_of(&self, directory: &ProjectDir, except: &ProjectName) -> Option<&ProjectName> {
        self.directories
            .iter()
            .find(|(project, held)| *project != except && *held == directory)
            .map(|(project, _)| project)
    }
}

/// A project, as the fleet directory declares it: a name, its aliases, the repositories I named, the codes of
/// its repositories, and the factory it belongs to.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// Its directory is in the entry of each [`Machine`], because it is another one on each.
/// The repositories of the clones in that directory are its repositories too: see
/// [`Fleet::repositories_of`](crate::Fleet::repositories_of).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    name: ProjectName,
    aliases: BTreeSet<ProjectName>,
    repositories: NamedRepositories,
    default_repositories: NamedRepositories,
    codes: BTreeMap<Repository, RepositoryCode>,
    factory: FactoryName,
}

/// What is wrong with the parts of a [`Project`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    /// An alias is another name than the project's own.
    #[error("the project `{name}` has its own name as an alias")]
    AliasIsName { name: ProjectName },
}

impl Project {
    /// The project `name`, known by `aliases` too, on `repositories`, which belongs to `factory`. A new workspace takes
    /// all of its repositories.
    ///
    /// # Errors
    ///
    /// [`ProjectError`] when its own name is among its aliases.
    pub fn new(
        name: ProjectName,
        aliases: BTreeSet<ProjectName>,
        repositories: NamedRepositories,
        factory: FactoryName,
    ) -> Result<Self, ProjectError> {
        if aliases.contains(&name) {
            return Err(ProjectError::AliasIsName { name });
        }
        Ok(Self {
            name,
            aliases,
            repositories,
            default_repositories: NamedRepositories::default(),
            codes: BTreeMap::new(),
            factory,
        })
    }

    /// The project, with `repositories` as its default set, or with none when there are none.
    pub fn with_default_repositories(self, repositories: NamedRepositories) -> Self {
        Self {
            default_repositories: repositories,
            ..self
        }
    }

    /// The project, with `codes` as the code of each repository that has one.
    pub fn with_codes(self, codes: BTreeMap<Repository, RepositoryCode>) -> Self {
        Self { codes, ..self }
    }

    pub fn name(&self) -> &ProjectName {
        &self.name
    }

    /// The other names that find it, in a search and in an address.
    pub fn aliases(&self) -> &BTreeSet<ProjectName> {
        &self.aliases
    }

    /// The repositories that were named for it, which may be none.
    pub fn repositories(&self) -> &NamedRepositories {
        &self.repositories
    }

    /// Its default set: the repositories that a new workspace takes when none is named. None means all of them.
    /// Each is a repository of the project, also when it is not among [`repositories`](Self::repositories).
    pub fn default_repositories(&self) -> &NamedRepositories {
        &self.default_repositories
    }

    /// The code of each repository that it gives one, which a pull request is shown with: `kp#13`.
    ///
    /// It makes no repository the project's: a clone may come later, or be gone for a while, and its code stays.
    pub fn codes(&self) -> &BTreeMap<Repository, RepositoryCode> {
        &self.codes
    }

    /// The own name of the factory it belongs to.
    pub fn factory(&self) -> &FactoryName {
        &self.factory
    }

    /// Its name and its aliases: every name that finds it.
    pub fn names(&self) -> impl Iterator<Item = &ProjectName> {
        std::iter::once(&self.name).chain(&self.aliases)
    }

    /// Whether `name` is its name or one of its aliases.
    pub fn is_called(&self, name: &ProjectName) -> bool {
        self.names().any(|own| own == name)
    }
}

/// What changes of a project: each part that is there replaces what the project had.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectChange {
    /// The factory it goes to, by its name or an alias.
    pub factory: Option<FactoryName>,
    pub aliases: Option<BTreeSet<ProjectName>>,
    pub repositories: Option<NamedRepositories>,
    /// Its default set, which none in it takes away.
    pub default_repositories: Option<NamedRepositories>,
    /// The code that each of these repositories has from now on, or none. The others keep theirs.
    pub codes: BTreeMap<Repository, Option<RepositoryCode>>,
    /// Its directory on this machine.
    pub directory: Option<ProjectDir>,
}

/// The fleet directory: which machines exist, and which factories and projects are declared, each factory with its hub
/// and each project with its factory.
///
/// It is the aggregate root of the fleet, and the copy that one daemon holds: the machine that holds it is
/// [`this_machine`](Self::this_machine), and while the fleet is one machine it is the only machine there.
/// Its store reads and writes it whole.
///
/// Invariants:
///
/// - this machine is one of its machines;
/// - every factory names a hub that is one of its machines, which is the hub of its projects;
/// - every project names a factory that is declared;
/// - a name or an alias belongs to one factory at most, and to one project at most, so a name finds one of each;
/// - a code names one repository, and a repository has its code from one project, so `kp#13` is one pull request;
/// - a machine has directories of declared projects alone, and no two of them are one directory.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetDirectory {
    this_machine: MachineName,
    /// What I am called.
    me: KomradeName,
    machines: BTreeMap<MachineName, Machine>,
    factories: BTreeMap<FactoryName, Factory>,
    projects: BTreeMap<ProjectName, Project>,
}

/// Why a fleet directory was not made again from what was kept.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FleetDirectoryError {
    /// The machine that holds the directory is not among its machines.
    #[error("the machine `{machine}` that holds the directory is not in it")]
    ThisMachineMissing { machine: MachineName },
    /// Two machines have one name.
    #[error("the machine `{machine}` is in the directory twice")]
    MachineTwice { machine: MachineName },
    /// A machine has a directory of a project that is not declared.
    #[error("the machine `{machine}` has a directory of `{project}`, which is no project")]
    DirectoryOfNone {
        machine: MachineName,
        project: ProjectName,
    },
    /// Two projects have one directory on a machine.
    #[error("two projects have the directory `{directory}` on the machine `{machine}`")]
    DirectoryTwice {
        machine: MachineName,
        directory: ProjectDir,
    },
    /// A factory could not be declared in it.
    #[error("the factory `{factory}`: {error}")]
    Factory {
        factory: FactoryName,
        error: DeclareFactoryError,
    },
    /// A project could not be declared in it.
    #[error("the project `{project}`: {error}")]
    Project {
        project: ProjectName,
        error: DeclareProjectError,
    },
}

/// Why a project was not declared.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeclareProjectError {
    /// A project of the directory has that name, or the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the project `{project}`'s")]
    NameTaken {
        name: ProjectName,
        project: ProjectName,
    },
    /// Another repository has the code, in this project or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the project `{project}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Box<Repository>,
        project: ProjectName,
    },
    /// Another project gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the project `{project}`")]
    CodedElsewhere {
        repository: Box<Repository>,
        code: RepositoryCode,
        project: ProjectName,
    },
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// No factory is named, and there is none.
    #[error(
        "a project belongs to a factory, and none is declared: `komrade factory add` declares one"
    )]
    NoFactory,
    /// No factory is named, and there are several.
    #[error(
        "a project belongs to a factory, and none is named: it is one of {}",
        listed(factories)
    )]
    FactoryNotNamed { factories: BTreeSet<FactoryName> },
    /// The directory is another project's on this machine.
    #[error("the directory `{directory}` is the project `{project}`'s")]
    DirectoryTaken {
        directory: ProjectDir,
        project: ProjectName,
    },
    /// The machine could not make the directory, or what is there is no directory.
    #[error("the directory `{directory}` cannot be a project's: {reason}")]
    DirectoryUnusable {
        directory: ProjectDir,
        reason: String,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
    /// The project has its own name among its aliases.
    #[error("the project cannot be declared so: {error}")]
    Invalid { error: ProjectError },
}

/// Why a project was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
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
        repository: Box<Repository>,
        project: ProjectName,
    },
    /// Another project gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the project `{project}`")]
    CodedElsewhere {
        repository: Box<Repository>,
        code: RepositoryCode,
        project: ProjectName,
    },
    /// The code of a repository is to be taken away, and no project gives it one.
    #[error("the repository `{repository}` has no code")]
    NoCode { repository: Box<Repository> },
    /// The directory is another project's on this machine.
    #[error("the directory `{directory}` is the project `{project}`'s")]
    DirectoryTaken {
        directory: ProjectDir,
        project: ProjectName,
    },
    /// The machine could not make the directory, or what is there is no directory.
    #[error("the directory `{directory}` cannot be a project's: {reason}")]
    DirectoryUnusable {
        directory: ProjectDir,
        reason: String,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
    /// The change leaves the project with its own name among its aliases.
    #[error("the project cannot be changed so: {error}")]
    Invalid { error: ProjectError },
}

/// Why a project was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveProjectError {
    /// No project has that name or alias.
    #[error("no project is called `{name}`")]
    UnknownProject { name: ProjectName },
    /// Workspaces are left in it that are neither archived nor a clone.
    #[error(
        "the project `{project}` still has workspaces, which `komrade workspace archive` or `komrade workspace rm` takes away first: {}",
        listed(workspaces)
    )]
    HasWorkspaces {
        project: ProjectName,
        workspaces: BTreeSet<WorkspaceAddress>,
    },
    /// It is not known which workspaces are left in it.
    #[error("the project `{project}` may still have workspaces: {error}")]
    WorkspacesNotKnown {
        project: ProjectName,
        error: ProjectWorkspacesError,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
}

/// Why a project cannot give a repository the code that it does.
enum CodeClash {
    /// `repository` has the code.
    Code {
        code: RepositoryCode,
        repository: Box<Repository>,
        project: ProjectName,
    },
    /// The repository has another code, from another project.
    Repository {
        repository: Box<Repository>,
        code: RepositoryCode,
        project: ProjectName,
    },
}

impl FleetDirectory {
    /// The directory of a daemon that starts for the first time: this machine, on which I am called `me`, with no
    /// factory and no project.
    pub fn new(this_machine: MachineName, me: KomradeName) -> Self {
        Self {
            machines: BTreeMap::from([(this_machine.clone(), Machine::new(this_machine.clone()))]),
            this_machine,
            me,
            factories: BTreeMap::new(),
            projects: BTreeMap::new(),
        }
    }

    /// The directory again, from what a store kept of it, checked as if each entry was written anew.
    ///
    /// # Errors
    ///
    /// [`FleetDirectoryError`] when what was kept breaks an invariant of the directory.
    pub fn from_parts(
        this_machine: MachineName,
        me: KomradeName,
        machines: impl IntoIterator<Item = Machine>,
        factories: impl IntoIterator<Item = Factory>,
        projects: impl IntoIterator<Item = Project>,
    ) -> Result<Self, FleetDirectoryError> {
        let mut directory = Self {
            this_machine,
            me,
            machines: BTreeMap::new(),
            factories: BTreeMap::new(),
            projects: BTreeMap::new(),
        };
        for machine in machines {
            let name = machine.name.clone();
            if directory.machines.insert(name.clone(), machine).is_some() {
                return Err(FleetDirectoryError::MachineTwice { machine: name });
            }
        }
        if !directory.machines.contains_key(&directory.this_machine) {
            return Err(FleetDirectoryError::ThisMachineMissing {
                machine: directory.this_machine,
            });
        }
        for factory in factories {
            let name = factory.name().clone();
            directory
                .declare_factory(factory)
                .map_err(|error| FleetDirectoryError::Factory {
                    factory: name,
                    error,
                })?;
        }
        for project in projects {
            let name = project.name.clone();
            directory
                .declare(project, None)
                .map_err(|error| FleetDirectoryError::Project {
                    project: name,
                    error,
                })?;
        }
        for machine in directory.machines.values() {
            for (project, held) in &machine.directories {
                if !directory.projects.contains_key(project) {
                    return Err(FleetDirectoryError::DirectoryOfNone {
                        machine: machine.name.clone(),
                        project: project.clone(),
                    });
                }
                if machine.owner_of(held, project).is_some() {
                    return Err(FleetDirectoryError::DirectoryTwice {
                        machine: machine.name.clone(),
                        directory: held.clone(),
                    });
                }
            }
        }
        Ok(directory)
    }

    /// What I am called, in the namespace of the Komrades.
    pub fn me(&self) -> &KomradeName {
        &self.me
    }

    /// The machine that holds this copy of the directory.
    pub fn this_machine(&self) -> &MachineName {
        &self.this_machine
    }

    /// Every machine, by name.
    pub fn machines(&self) -> impl Iterator<Item = &Machine> {
        self.machines.values()
    }

    /// Every factory, by name.
    pub fn factories(&self) -> impl Iterator<Item = &Factory> {
        self.factories.values()
    }

    /// The factory that `name` finds: the one with that name, or with that alias.
    pub fn factory(&self, name: &FactoryName) -> Option<&Factory> {
        self.factories.get(name).or_else(|| {
            self.factories
                .values()
                .find(|factory| factory.is_called(name))
        })
    }

    /// The machine that the state of `project` lives on: the hub of its factory, when that is declared here.
    pub fn hub_of(&self, project: &Project) -> Option<&MachineName> {
        self.factories.get(&project.factory).map(Factory::hub)
    }

    /// Every project, by name.
    pub fn projects(&self) -> impl Iterator<Item = &Project> {
        self.projects.values()
    }

    /// The project that `name` finds: the one with that name, or with that alias.
    pub fn project(&self, name: &ProjectName) -> Option<&Project> {
        self.projects.get(name).or_else(|| {
            self.projects
                .values()
                .find(|project| project.is_called(name))
        })
    }

    /// The code of every repository that a project gives one.
    pub fn codes(&self) -> BTreeMap<Repository, RepositoryCode> {
        self.projects
            .values()
            .flat_map(|project| project.codes.clone())
            .collect()
    }

    /// The directory on this machine of the project whose own name is `project`, when it has one here.
    pub fn directory_of(&self, project: &ProjectName) -> Option<&ProjectDir> {
        self.here()?.directories.get(project)
    }

    /// This machine's entry, which is always there.
    pub(crate) fn here(&self) -> Option<&Machine> {
        self.machines.get(&self.this_machine)
    }

    /// Declares `factory`.
    ///
    /// # Errors
    ///
    /// [`DeclareFactoryError`] when one of its names is taken, or its hub is no machine of the directory. Nothing changes
    /// then.
    pub fn declare_factory(&mut self, factory: Factory) -> Result<(), DeclareFactoryError> {
        if let Some((name, owner)) = self.factory_name_taken(&factory, None) {
            return Err(DeclareFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        if !self.machines.contains_key(factory.hub()) {
            return Err(DeclareFactoryError::UnknownHub {
                hub: factory.hub().clone(),
            });
        }
        self.factories.insert(factory.name().clone(), factory);
        Ok(())
    }

    /// Changes the factory that `name` finds, and returns it as it is now.
    ///
    /// # Errors
    ///
    /// [`ChangeFactoryError`] when no factory is called `name`, or an alias is taken or is its own name. Nothing changes
    /// then.
    pub fn change_factory(
        &mut self,
        name: &FactoryName,
        change: FactoryChange,
    ) -> Result<Factory, ChangeFactoryError> {
        let current = self
            .factory(name)
            .ok_or_else(|| ChangeFactoryError::UnknownFactory { name: name.clone() })?;
        let changed = Factory::new(
            current.name().clone(),
            change.aliases.unwrap_or_else(|| current.aliases().clone()),
            current.hub().clone(),
        )
        .map_err(|error| ChangeFactoryError::Invalid { error })?;
        if let Some((name, owner)) = self.factory_name_taken(&changed, Some(changed.name())) {
            return Err(ChangeFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        self.factories
            .insert(changed.name().clone(), changed.clone());
        Ok(changed)
    }

    /// Removes the factory that `name` finds, and returns it.
    ///
    /// # Errors
    ///
    /// [`RemoveFactoryError`] when no factory is called `name`, or a project belongs to it. Nothing changes then.
    pub fn remove_factory(&mut self, name: &FactoryName) -> Result<Factory, RemoveFactoryError> {
        let unknown = || RemoveFactoryError::UnknownFactory { name: name.clone() };
        let key = self.factory(name).ok_or_else(unknown)?.name().clone();
        let projects: BTreeSet<_> = self
            .projects
            .values()
            .filter(|project| project.factory == key)
            .map(|project| project.name.clone())
            .collect();
        if !projects.is_empty() {
            return Err(RemoveFactoryError::HasProjects {
                factory: key,
                projects,
            });
        }
        self.factories.remove(&key).ok_or_else(unknown)
    }

    /// The own name of the factory that a new project belongs to: the one that `named` finds, or the only one there is
    /// when none is named.
    pub(crate) fn factory_for_new(
        &self,
        named: Option<FactoryName>,
    ) -> Result<FactoryName, DeclareProjectError> {
        if let Some(name) = named {
            return match self.factory(&name) {
                Some(factory) => Ok(factory.name().clone()),
                None => Err(DeclareProjectError::UnknownFactory { name }),
            };
        }
        let mut names: BTreeSet<_> = self.factories.keys().cloned().collect();
        match (names.pop_first(), names.is_empty()) {
            (None, _) => Err(DeclareProjectError::NoFactory),
            (Some(only), true) => Ok(only),
            (Some(first), false) => {
                names.insert(first);
                Err(DeclareProjectError::FactoryNotNamed { factories: names })
            }
        }
    }

    /// Declares `project`, with `directory` as its directory on this machine when it has one here.
    ///
    /// # Errors
    ///
    /// [`DeclareProjectError`] when one of its names or codes is taken, its factory is not declared under that name,
    /// or `directory` is another project's. Nothing changes then.
    pub fn declare(
        &mut self,
        project: Project,
        directory: Option<ProjectDir>,
    ) -> Result<(), DeclareProjectError> {
        if let Some((name, owner)) = self.taken(&project, None) {
            return Err(DeclareProjectError::NameTaken {
                name,
                project: owner,
            });
        }
        match self.code_clash(&project) {
            None => {}
            Some(CodeClash::Code {
                code,
                repository,
                project,
            }) => {
                return Err(DeclareProjectError::CodeTaken {
                    code,
                    repository,
                    project,
                });
            }
            Some(CodeClash::Repository {
                repository,
                code,
                project,
            }) => {
                return Err(DeclareProjectError::CodedElsewhere {
                    repository,
                    code,
                    project,
                });
            }
        }
        if !self.factories.contains_key(&project.factory) {
            return Err(DeclareProjectError::UnknownFactory {
                name: project.factory.clone(),
            });
        }
        if let Some(directory) = directory {
            if let Some(owner) = self.directory_owner(&directory, &project.name) {
                return Err(DeclareProjectError::DirectoryTaken {
                    directory,
                    project: owner,
                });
            }
            self.put(project.name.clone(), directory);
        }
        self.projects.insert(project.name.clone(), project);
        Ok(())
    }

    /// Changes the project that `name` finds, and returns it as it is now.
    ///
    /// # Errors
    ///
    /// [`ChangeProjectError`] when no project is called `name`, an alias, a code or the directory is taken, its new
    /// factory is not there or has another hub, or the project would break its own rules. Nothing changes then.
    pub fn change(
        &mut self,
        name: &ProjectName,
        change: ProjectChange,
    ) -> Result<&Project, ChangeProjectError> {
        let unknown = || ChangeProjectError::UnknownProject { name: name.clone() };
        let current = self.project(name).ok_or_else(unknown)?;
        let factory = match change.factory {
            Some(named) => self.factory_to_go_to(current, named)?,
            None => current.factory.clone(),
        };
        let mut codes = current.codes.clone();
        for (repository, code) in change.codes {
            if let Some(code) = code {
                codes.insert(repository, code);
            } else if codes.remove(&repository).is_none() {
                return Err(self.without_a_code_of_its_own(repository));
            }
        }
        let changed = Project::new(
            current.name.clone(),
            change.aliases.unwrap_or_else(|| current.aliases.clone()),
            change
                .repositories
                .unwrap_or_else(|| current.repositories.clone()),
            factory,
        )
        .map_err(|error| ChangeProjectError::Invalid { error })?
        .with_default_repositories(
            change
                .default_repositories
                .unwrap_or_else(|| current.default_repositories.clone()),
        )
        .with_codes(codes);
        if let Some((name, owner)) = self.taken(&changed, Some(&changed.name)) {
            return Err(ChangeProjectError::NameTaken {
                name,
                project: owner,
            });
        }
        match self.code_clash(&changed) {
            None => {}
            Some(CodeClash::Code {
                code,
                repository,
                project,
            }) => {
                return Err(ChangeProjectError::CodeTaken {
                    code,
                    repository,
                    project,
                });
            }
            Some(CodeClash::Repository {
                repository,
                code,
                project,
            }) => {
                return Err(ChangeProjectError::CodedElsewhere {
                    repository,
                    code,
                    project,
                });
            }
        }
        if let Some(directory) = change.directory {
            if let Some(owner) = self.directory_owner(&directory, &changed.name) {
                return Err(ChangeProjectError::DirectoryTaken {
                    directory,
                    project: owner,
                });
            }
            self.put(changed.name.clone(), directory);
        }
        let key = changed.name.clone();
        self.projects.insert(key.clone(), changed);
        self.projects.get(&key).ok_or_else(unknown)
    }

    /// Removes the project that `name` finds, and its directory from every machine's entry, and returns it.
    /// What is on disk stays.
    ///
    /// # Errors
    ///
    /// [`RemoveProjectError::UnknownProject`] when no project is called `name`.
    pub fn remove(&mut self, name: &ProjectName) -> Result<Project, RemoveProjectError> {
        let key = self
            .project(name)
            .map(|project| project.name.clone())
            .ok_or_else(|| RemoveProjectError::UnknownProject { name: name.clone() })?;
        for machine in self.machines.values_mut() {
            machine.directories.remove(&key);
        }
        self.projects
            .remove(&key)
            .ok_or_else(|| RemoveProjectError::UnknownProject { name: name.clone() })
    }

    /// The own name of the factory that `named` finds, to which `project` can go.
    fn factory_to_go_to(
        &self,
        project: &Project,
        named: FactoryName,
    ) -> Result<FactoryName, ChangeProjectError> {
        let Some(factory) = self.factory(&named) else {
            return Err(ChangeProjectError::UnknownFactory { name: named });
        };
        match self.hub_of(project) {
            Some(hub) if hub != factory.hub() => Err(ChangeProjectError::AnotherHub {
                project: project.name.clone(),
                hub: hub.clone(),
                factory: factory.name().clone(),
                factory_hub: factory.hub().clone(),
            }),
            _ => Ok(factory.name().clone()),
        }
    }

    /// Why no code of `repository` is taken away from a project that gives it none.
    fn without_a_code_of_its_own(&self, repository: Repository) -> ChangeProjectError {
        let elsewhere = self.projects.values().find_map(|project| {
            let code = project.codes.get(&repository)?;
            Some((code.clone(), project.name.clone()))
        });
        let repository = Box::new(repository);
        match elsewhere {
            Some((code, project)) => ChangeProjectError::CodedElsewhere {
                repository,
                code,
                project,
            },
            None => ChangeProjectError::NoCode { repository },
        }
    }

    /// The project other than `except` that has `directory` on this machine.
    fn directory_owner(&self, directory: &ProjectDir, except: &ProjectName) -> Option<ProjectName> {
        self.here()?.owner_of(directory, except).cloned()
    }

    /// Makes `directory` the one of `project` on this machine.
    fn put(&mut self, project: ProjectName, directory: ProjectDir) {
        if let Some(here) = self.machines.get_mut(&self.this_machine) {
            here.directories.insert(project, directory);
        }
    }

    /// The first code of `project` that another repository has, in it or in another project, or that is for a
    /// repository with a code from another project. What the directory holds of `project` itself does not count.
    fn code_clash(&self, project: &Project) -> Option<CodeClash> {
        let others = || {
            self.projects
                .values()
                .filter(|other| other.name != project.name)
                .chain([project])
                .flat_map(|of| of.codes.iter().map(move |(held, code)| (of, held, code)))
        };
        project.codes.iter().find_map(|(repository, code)| {
            others().find_map(|(of, held, taken)| {
                if held != repository && taken == code {
                    return Some(CodeClash::Code {
                        code: code.clone(),
                        repository: Box::new(held.clone()),
                        project: of.name.clone(),
                    });
                }
                (held == repository && of.name != project.name).then(|| CodeClash::Repository {
                    repository: Box::new(repository.clone()),
                    code: taken.clone(),
                    project: of.name.clone(),
                })
            })
        })
    }

    /// The first name of `factory` that a factory other than `except` has, with that factory's name.
    fn factory_name_taken(
        &self,
        factory: &Factory,
        except: Option<&FactoryName>,
    ) -> Option<(FactoryName, FactoryName)> {
        factory.names().find_map(|name| {
            self.factories
                .values()
                .filter(|other| Some(other.name()) != except)
                .find(|other| other.is_called(name))
                .map(|other| (name.clone(), other.name().clone()))
        })
    }

    /// The first name of `project` that a project other than `except` has, with that project's name.
    fn taken(
        &self,
        project: &Project,
        except: Option<&ProjectName>,
    ) -> Option<(ProjectName, ProjectName)> {
        project.names().find_map(|name| {
            self.projects
                .values()
                .filter(|other| Some(&other.name) != except)
                .find(|other| other.is_called(name))
                .map(|other| (name.clone(), other.name.clone()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tom() -> KomradeName {
        KomradeName::new("tom").expect("a name")
    }

    fn name(text: &str) -> ProjectName {
        ProjectName::new(text).expect("a project name")
    }

    fn factory_name(text: &str) -> FactoryName {
        FactoryName::new(text).expect("a factory name")
    }

    fn factory(called: &str, aliases: &[&str], hub: &str) -> Factory {
        Factory::new(
            factory_name(called),
            aliases.iter().copied().map(factory_name).collect(),
            machine(hub),
        )
        .expect("a factory")
    }

    /// The directory of `laptop` with the factory `acme`, and no project.
    fn with_acme() -> FleetDirectory {
        let mut directory = FleetDirectory::new(machine("laptop"), tom());
        directory
            .declare_factory(factory("acme", &[], "laptop"))
            .expect("declared");
        directory
    }

    fn machine(text: &str) -> MachineName {
        MachineName::new(text).expect("a machine name")
    }

    fn repository(text: &str) -> Repository {
        text.parse().expect("a repository")
    }

    fn project(called: &str, aliases: &[&str], repositories: &[&str]) -> Project {
        Project::new(
            name(called),
            aliases.iter().copied().map(name).collect(),
            repositories.iter().copied().map(repository).collect(),
            factory_name("acme"),
        )
        .expect("a project")
    }

    #[test]
    fn a_new_directory_holds_this_machine_with_no_factory_and_no_project() {
        let directory = FleetDirectory::new(machine("laptop"), tom());

        assert_eq!(directory.this_machine(), "laptop");
        assert_eq!(
            directory.machines().map(Machine::name).collect::<Vec<_>>(),
            [&machine("laptop")]
        );
        assert_eq!(directory.factories().count(), 0);
        assert_eq!(directory.projects().count(), 0);
    }

    fn dir(text: &str) -> ProjectDir {
        ProjectDir::new(text).expect("a directory")
    }

    #[test]
    fn a_project_may_name_no_repository_and_never_itself_as_an_alias() {
        let none = Project::new(
            name("gmq"),
            BTreeSet::new(),
            NamedRepositories::default(),
            factory_name("acme"),
        );
        let itself = Project::new(
            name("gmq"),
            BTreeSet::from([name("gmq")]),
            [repository("github.com/cruxy-eu/gmq")]
                .into_iter()
                .collect(),
            factory_name("acme"),
        );

        assert!(none.is_ok(), "{none:?}");
        assert_eq!(itself, Err(ProjectError::AliasIsName { name: name("gmq") }));
    }

    #[test]
    fn a_name_or_an_alias_finds_one_project_and_is_never_taken_twice() {
        let mut directory = with_acme();
        directory
            .declare(
                project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");

        let alias_as_name =
            directory.declare(project("kp", &[], &["github.com/cruxy-eu/kp"]), None);
        let name_as_alias = directory.declare(
            project("gmq", &["komrade"], &["github.com/cruxy-eu/gmq"]),
            None,
        );

        assert_eq!(
            directory.project(&name("kp")).map(Project::name),
            Some(&name("komrade"))
        );
        assert_eq!(
            alias_as_name,
            Err(DeclareProjectError::NameTaken {
                name: name("kp"),
                project: name("komrade")
            })
        );
        assert_eq!(
            name_as_alias,
            Err(DeclareProjectError::NameTaken {
                name: name("komrade"),
                project: name("komrade")
            })
        );
    }

    #[test]
    fn a_hub_is_a_machine_of_the_directory_and_a_project_names_a_factory_of_it() {
        let mut directory = FleetDirectory::new(machine("laptop"), tom());

        assert_eq!(
            directory.declare_factory(factory("acme", &[], "minipc")),
            Err(DeclareFactoryError::UnknownHub {
                hub: machine("minipc")
            })
        );
        assert_eq!(
            directory.declare(project("gmq", &[], &[]), None),
            Err(DeclareProjectError::UnknownFactory {
                name: factory_name("acme")
            })
        );
    }

    #[test]
    fn a_name_or_an_alias_finds_one_factory_and_a_project_may_have_it_too() {
        let mut directory = with_acme();
        directory
            .change_factory(
                &factory_name("acme"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([factory_name("ac")])),
                },
            )
            .expect("changed");

        let taken = directory.declare_factory(factory("ac", &[], "laptop"));
        let itself = directory.change_factory(
            &factory_name("ac"),
            FactoryChange {
                aliases: Some(BTreeSet::from([factory_name("acme")])),
            },
        );
        directory
            .declare(project("acme", &["ac"], &[]), None)
            .expect("a project is no factory");

        assert_eq!(
            directory.factory(&factory_name("ac")),
            Some(&factory("acme", &["ac"], "laptop"))
        );
        assert_eq!(
            taken,
            Err(DeclareFactoryError::NameTaken {
                name: factory_name("ac"),
                factory: factory_name("acme"),
            })
        );
        assert_eq!(
            itself,
            Err(ChangeFactoryError::Invalid {
                error: crate::factory::FactoryError::AliasIsName {
                    name: factory_name("acme")
                }
            })
        );
    }

    #[test]
    fn a_new_project_belongs_to_the_factory_i_name_or_to_the_only_one() {
        let mut directory = FleetDirectory::new(machine("laptop"), tom());
        let none = directory.factory_for_new(None);
        directory
            .declare_factory(factory("acme", &["ac"], "laptop"))
            .expect("declared");
        let only = directory.factory_for_new(None);
        directory
            .declare_factory(factory("home", &[], "laptop"))
            .expect("declared");
        let named = |text| directory.factory_for_new(Some(factory_name(text)));

        assert_eq!(none, Err(DeclareProjectError::NoFactory));
        assert_eq!(only, Ok(factory_name("acme")));
        assert_eq!(named("ac"), Ok(factory_name("acme")));
        assert_eq!(
            named("work"),
            Err(DeclareProjectError::UnknownFactory {
                name: factory_name("work")
            })
        );
        let several = directory.factory_for_new(None).expect_err("none is named");
        assert_eq!(
            several,
            DeclareProjectError::FactoryNotNamed {
                factories: BTreeSet::from([factory_name("acme"), factory_name("home")])
            }
        );
        assert!(several.to_string().contains("`acme`, `home`"), "{several}");
    }

    #[test]
    fn a_project_goes_to_another_factory_with_the_same_hub_alone() {
        let machines = [machine("laptop"), machine("minipc")].map(Machine::new);
        let factories = [
            factory("acme", &[], "laptop"),
            factory("away", &[], "minipc"),
            factory("home", &["h"], "laptop"),
        ];
        let kp = project("kp", &[], &[]);
        let mut directory =
            FleetDirectory::from_parts(machine("laptop"), tom(), machines, factories, [kp])
                .expect("kept");
        let mut goes_to = |text: &str| {
            let change = ProjectChange {
                factory: Some(factory_name(text)),
                ..ProjectChange::default()
            };
            let changed = directory.change(&name("kp"), change);
            changed.map(|project| project.factory().clone())
        };

        assert_eq!(
            goes_to("away"),
            Err(ChangeProjectError::AnotherHub {
                project: name("kp"),
                hub: machine("laptop"),
                factory: factory_name("away"),
                factory_hub: machine("minipc"),
            })
        );
        assert_eq!(
            goes_to("work"),
            Err(ChangeProjectError::UnknownFactory {
                name: factory_name("work")
            })
        );
        assert_eq!(goes_to("h"), Ok(factory_name("home")));
    }

    #[test]
    fn a_factory_goes_once_no_project_belongs_to_it() {
        let mut directory = with_acme();
        directory
            .declare(project("kp", &[], &[]), None)
            .expect("declared");

        let refused = directory
            .remove_factory(&factory_name("acme"))
            .expect_err("it has a project");
        directory.remove(&name("kp")).expect("removed");
        let removed = directory.remove_factory(&factory_name("acme"));

        assert_eq!(
            refused,
            RemoveFactoryError::HasProjects {
                factory: factory_name("acme"),
                projects: BTreeSet::from([name("kp")]),
            }
        );
        assert!(refused.to_string().contains("`kp`"), "{refused}");
        assert_eq!(removed, Ok(factory("acme", &[], "laptop")));
        assert_eq!(directory, FleetDirectory::new(machine("laptop"), tom()));
    }

    #[test]
    fn a_change_replaces_the_parts_it_names_and_keeps_the_rest() {
        let mut directory = with_acme();
        directory
            .declare(
                project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");

        let changed = directory
            .change(
                &name("kp"),
                ProjectChange {
                    aliases: Some(BTreeSet::from([name("cx")])),
                    ..ProjectChange::default()
                },
            )
            .cloned();

        assert_eq!(
            changed,
            Ok(project(
                "komrade",
                &["cx"],
                &["github.com/cruxy-eu/komrade"]
            ))
        );
        assert_eq!(directory.project(&name("kp")), None);
    }

    #[test]
    fn a_change_that_breaks_a_rule_changes_nothing() {
        let mut directory = with_acme();
        directory
            .declare(
                project("komrade", &[], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");
        directory
            .declare(project("gmq", &[], &["github.com/cruxy-eu/gmq"]), None)
            .expect("declared");
        let before = directory.clone();

        let taken = directory
            .change(
                &name("gmq"),
                ProjectChange {
                    aliases: Some(BTreeSet::from([name("komrade")])),
                    ..ProjectChange::default()
                },
            )
            .cloned();
        let itself = directory
            .change(
                &name("gmq"),
                ProjectChange {
                    aliases: Some(BTreeSet::from([name("gmq")])),
                    ..ProjectChange::default()
                },
            )
            .cloned();

        assert_eq!(
            taken,
            Err(ChangeProjectError::NameTaken {
                name: name("komrade"),
                project: name("komrade")
            })
        );
        assert_eq!(
            itself,
            Err(ChangeProjectError::Invalid {
                error: ProjectError::AliasIsName { name: name("gmq") }
            })
        );
        assert_eq!(directory, before);
    }

    fn code(text: &str) -> RepositoryCode {
        RepositoryCode::new(text).expect("a code")
    }

    fn codes(of: &[(&str, &str)]) -> BTreeMap<Repository, RepositoryCode> {
        of.iter()
            .map(|(held, text)| (repository(held), code(text)))
            .collect()
    }

    const APP: &str = "github.com/acme/widgets";
    const PLATFORM: &str = "github.com/acme/widgets-platform";

    #[test]
    fn a_code_names_one_repository_in_the_fleet_and_a_repository_has_one_code() {
        let mut directory = with_acme();
        let widgets = project("widgets", &[], &[APP]).with_codes(codes(&[(PLATFORM, "wp")]));
        directory.declare(widgets, None).expect("declared");
        let before = directory.clone();
        let mut declared = |of: &[(&str, &str)]| {
            directory.declare(project("docs", &[], &[]).with_codes(codes(of)), None)
        };

        assert_eq!(
            declared(&[(APP, "wp")]),
            Err(DeclareProjectError::CodeTaken {
                code: code("wp"),
                repository: Box::new(repository(PLATFORM)),
                project: name("widgets"),
            })
        );
        assert_eq!(
            declared(&[(PLATFORM, "p")]),
            Err(DeclareProjectError::CodedElsewhere {
                repository: Box::new(repository(PLATFORM)),
                code: code("wp"),
                project: name("widgets"),
            })
        );
        assert_eq!(
            declared(&[(APP, "w"), ("github.com/acme/docs", "w")]),
            Err(DeclareProjectError::CodeTaken {
                code: code("w"),
                repository: Box::new(repository(APP)),
                project: name("docs"),
            })
        );
        assert_eq!(directory, before);
        assert_eq!(directory.codes(), codes(&[(PLATFORM, "wp")]));
    }

    #[test]
    fn a_change_gives_takes_and_swaps_the_codes_it_names_and_leaves_the_others() {
        let mut directory = with_acme();
        directory
            .declare(project("widgets", &[], &[APP]), None)
            .expect("declared");
        let mut changed = |of: &[(&str, Option<&str>)]| {
            let change = ProjectChange {
                codes: of
                    .iter()
                    .map(|(held, text)| (repository(held), text.map(code)))
                    .collect(),
                ..ProjectChange::default()
            };
            directory
                .change(&name("widgets"), change)
                .map(|project| project.codes().clone())
        };

        assert_eq!(changed(&[]), Ok(codes(&[])));
        assert_eq!(changed(&[(APP, Some("w"))]), Ok(codes(&[(APP, "w")])));
        assert_eq!(
            changed(&[(PLATFORM, Some("wp"))]),
            Ok(codes(&[(APP, "w"), (PLATFORM, "wp")]))
        );
        assert_eq!(
            changed(&[(APP, Some("wp"))]),
            Err(ChangeProjectError::CodeTaken {
                code: code("wp"),
                repository: Box::new(repository(PLATFORM)),
                project: name("widgets"),
            })
        );
        assert_eq!(
            changed(&[(APP, Some("wp")), (PLATFORM, Some("w"))]),
            Ok(codes(&[(APP, "wp"), (PLATFORM, "w")]))
        );
        assert_eq!(changed(&[(APP, None)]), Ok(codes(&[(PLATFORM, "w")])));
    }

    #[test]
    fn a_code_that_the_project_does_not_give_cannot_be_taken_away_from_it() {
        let mut directory = with_acme();
        let widgets = project("widgets", &[], &[]).with_codes(codes(&[(PLATFORM, "wp")]));
        directory.declare(widgets, None).expect("declared");
        directory
            .declare(project("docs", &[], &[]), None)
            .expect("declared");
        let before = directory.clone();
        let mut taken_away = |held: &str| {
            let change = ProjectChange {
                codes: BTreeMap::from([(repository(held), None)]),
                ..ProjectChange::default()
            };
            directory.change(&name("docs"), change).cloned()
        };

        assert_eq!(
            taken_away(APP),
            Err(ChangeProjectError::NoCode {
                repository: Box::new(repository(APP)),
            })
        );
        assert_eq!(
            taken_away(PLATFORM),
            Err(ChangeProjectError::CodedElsewhere {
                repository: Box::new(repository(PLATFORM)),
                code: code("wp"),
                project: name("widgets"),
            })
        );
        assert_eq!(directory, before);
    }

    #[test]
    fn a_project_is_removed_by_its_name_or_an_alias() {
        let mut directory = with_acme();
        let komrade = project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
        directory.declare(komrade.clone(), None).expect("declared");

        assert_eq!(directory.remove(&name("kp")), Ok(komrade));
        assert_eq!(
            directory.remove(&name("komrade")),
            Err(RemoveProjectError::UnknownProject {
                name: name("komrade")
            })
        );
    }

    #[test]
    fn what_was_kept_of_a_factory_with_an_unknown_hub_or_a_project_with_none_is_not_restored() {
        let restored = |factories: Vec<Factory>, projects: Vec<Project>| {
            let laptop = machine("laptop");
            FleetDirectory::from_parts(
                laptop.clone(),
                tom(),
                [Machine::new(laptop)],
                factories,
                projects,
            )
        };

        assert_eq!(
            restored(vec![factory("acme", &[], "minipc")], vec![]),
            Err(FleetDirectoryError::Factory {
                factory: factory_name("acme"),
                error: DeclareFactoryError::UnknownHub {
                    hub: machine("minipc")
                },
            })
        );
        assert_eq!(
            restored(vec![], vec![project("gmq", &[], &[])]),
            Err(FleetDirectoryError::Project {
                project: name("gmq"),
                error: DeclareProjectError::UnknownFactory {
                    name: factory_name("acme")
                },
            })
        );
    }

    #[test]
    fn what_was_kept_is_checked_as_it_is_restored() {
        let laptop = Machine::new(machine("laptop"));

        let missing =
            FleetDirectory::from_parts(machine("devbox"), tom(), [laptop.clone()], [], []);
        let twice = FleetDirectory::from_parts(
            machine("laptop"),
            tom(),
            [laptop.clone(), laptop.clone()],
            [],
            [],
        );
        let clash = FleetDirectory::from_parts(
            machine("laptop"),
            tom(),
            [laptop],
            [factory("acme", &[], "laptop")],
            [
                project("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                project("kp", &[], &["github.com/cruxy-eu/kp"]),
            ],
        );

        assert_eq!(
            missing,
            Err(FleetDirectoryError::ThisMachineMissing {
                machine: machine("devbox")
            })
        );
        assert_eq!(
            twice,
            Err(FleetDirectoryError::MachineTwice {
                machine: machine("laptop")
            })
        );
        assert_eq!(
            clash,
            Err(FleetDirectoryError::Project {
                project: name("kp"),
                error: DeclareProjectError::NameTaken {
                    name: name("kp"),
                    project: name("komrade")
                }
            })
        );
    }

    #[test]
    fn no_two_projects_have_one_directory_and_the_deepest_wins() {
        let mut directory = with_acme();
        directory
            .declare(project("cruxy", &[], &[]), Some(dir("/git/cruxy")))
            .expect("declared");
        directory
            .declare(
                project("komrade", &[], &[]),
                Some(dir("/git/cruxy/komrade")),
            )
            .expect("declared below another");
        let before = directory.clone();

        let declared = directory.declare(project("gmq", &[], &[]), Some(dir("/git/cruxy")));
        let changed = directory
            .change(
                &name("komrade"),
                ProjectChange {
                    directory: Some(dir("/git/cruxy")),
                    ..ProjectChange::default()
                },
            )
            .cloned();

        let at = |path: &str| {
            before
                .here()
                .and_then(|here| here.project_at(Path::new(path)))
        };
        assert_eq!(at("/git/cruxy/komrade/main"), Some(&name("komrade")));
        assert_eq!(at("/git/cruxy/website"), Some(&name("cruxy")));
        assert_eq!(at("/git/cymo"), None);
        assert_eq!(
            declared,
            Err(DeclareProjectError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                project: name("cruxy"),
            })
        );
        assert_eq!(
            changed,
            Err(ChangeProjectError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                project: name("cruxy"),
            })
        );
        assert_eq!(directory, before);
    }

    #[test]
    fn the_directory_of_a_project_changes_and_goes_with_it() {
        let mut directory = with_acme();
        directory
            .declare(project("kp", &["platform"], &[]), Some(dir("/git/kp")))
            .expect("declared");

        directory
            .change(
                &name("platform"),
                ProjectChange {
                    directory: Some(dir("/git/cymo/kp")),
                    ..ProjectChange::default()
                },
            )
            .expect("changed");
        let moved = directory.directory_of(&name("kp")).cloned();
        directory.remove(&name("kp")).expect("removed");

        assert_eq!(moved, Some(dir("/git/cymo/kp")));
        assert_eq!(directory, with_acme());
    }

    #[test]
    fn kept_directories_are_of_projects_and_each_of_one() {
        let laptop = |directories: &[(&str, &str)]| {
            Machine::with_directories(
                machine("laptop"),
                directories
                    .iter()
                    .map(|(project, directory)| (name(project), dir(directory)))
                    .collect(),
            )
        };

        let of_none = FleetDirectory::from_parts(
            machine("laptop"),
            tom(),
            [laptop(&[("kp", "/git/kp")])],
            [],
            [],
        );
        let twice = FleetDirectory::from_parts(
            machine("laptop"),
            tom(),
            [laptop(&[("kp", "/git/kp"), ("gmq", "/git/kp")])],
            [factory("acme", &[], "laptop")],
            [project("kp", &[], &[]), project("gmq", &[], &[])],
        );

        assert_eq!(
            of_none,
            Err(FleetDirectoryError::DirectoryOfNone {
                machine: machine("laptop"),
                project: name("kp"),
            })
        );
        assert_eq!(
            twice,
            Err(FleetDirectoryError::DirectoryTwice {
                machine: machine("laptop"),
                directory: dir("/git/kp"),
            })
        );
    }
}
