//! The fleet directory: the aggregate root, and the entries it holds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use komrade_kernel::{FactoryName, MachineName, Repository, RepositoryCode, WorkspaceAddress};

use crate::contracts::{DirectoryStoreError, FactoryWorkspacesError};
use crate::factory_dir::FactoryDir;
use crate::named_repositories::NamedRepositories;

/// A machine of the fleet: a computer that runs a komrade daemon, with the directory of each factory on it.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// Its key, its labels and its capacity come with the fleet of several machines, milestone F of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    name: MachineName,
    directories: BTreeMap<FactoryName, FactoryDir>,
}

impl Machine {
    /// The machine `name`, with no factory on it.
    pub fn new(name: MachineName) -> Self {
        Self::with_directories(name, BTreeMap::new())
    }

    /// The machine `name`, with the directory of each factory on it, by the factory's name.
    pub fn with_directories(
        name: MachineName,
        directories: BTreeMap<FactoryName, FactoryDir>,
    ) -> Self {
        Self { name, directories }
    }

    pub fn name(&self) -> &MachineName {
        &self.name
    }

    /// The directory of each factory that has one on this machine, by the factory's name.
    pub fn directories(&self) -> &BTreeMap<FactoryName, FactoryDir> {
        &self.directories
    }

    /// The factory that `path` belongs to on this machine: of those whose directory holds it, the deepest.
    pub fn factory_at(&self, path: &Path) -> Option<&FactoryName> {
        self.directories
            .iter()
            .filter(|(_, directory)| directory.holds(path))
            .max_by_key(|(_, directory)| directory.as_path().components().count())
            .map(|(factory, _)| factory)
    }

    /// The factory other than `except` that has `directory` on this machine.
    fn owner_of(&self, directory: &FactoryDir, except: &FactoryName) -> Option<&FactoryName> {
        self.directories
            .iter()
            .find(|(factory, held)| *factory != except && *held == directory)
            .map(|(factory, _)| factory)
    }
}

/// A factory, as the fleet directory declares it: a name, its aliases, the repositories I named, the codes of
/// its repositories, and its hub.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// Its directory is in the entry of each [`Machine`], because it is another one on each.
/// The repositories of the clones in that directory are its repositories too: see
/// [`Fleet::repositories_of`](crate::Fleet::repositories_of).
/// Who works its board comes with Komrades, milestone E of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Factory {
    name: FactoryName,
    aliases: BTreeSet<FactoryName>,
    repositories: NamedRepositories,
    default_repositories: NamedRepositories,
    codes: BTreeMap<Repository, RepositoryCode>,
    hub: MachineName,
}

/// What is wrong with the parts of a [`Factory`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FactoryError {
    /// An alias is another name than the factory's own.
    #[error("the factory `{name}` has its own name as an alias")]
    AliasIsName { name: FactoryName },
}

impl Factory {
    /// The factory `name`, known by `aliases` too, on `repositories`, with its state at `hub`. A new workspace takes
    /// all of its repositories.
    ///
    /// # Errors
    ///
    /// [`FactoryError`] when its own name is among its aliases.
    pub fn new(
        name: FactoryName,
        aliases: BTreeSet<FactoryName>,
        repositories: NamedRepositories,
        hub: MachineName,
    ) -> Result<Self, FactoryError> {
        if aliases.contains(&name) {
            return Err(FactoryError::AliasIsName { name });
        }
        Ok(Self {
            name,
            aliases,
            repositories,
            default_repositories: NamedRepositories::default(),
            codes: BTreeMap::new(),
            hub,
        })
    }

    /// The factory, with `repositories` as its default set, or with none when there are none.
    pub fn with_default_repositories(self, repositories: NamedRepositories) -> Self {
        Self {
            default_repositories: repositories,
            ..self
        }
    }

    /// The factory, with `codes` as the code of each repository that has one.
    pub fn with_codes(self, codes: BTreeMap<Repository, RepositoryCode>) -> Self {
        Self { codes, ..self }
    }

    pub fn name(&self) -> &FactoryName {
        &self.name
    }

    /// The other names that find it, in a search and in an address.
    pub fn aliases(&self) -> &BTreeSet<FactoryName> {
        &self.aliases
    }

    /// The repositories that were named for it, which may be none.
    pub fn repositories(&self) -> &NamedRepositories {
        &self.repositories
    }

    /// Its default set: the repositories that a new workspace takes when none is named. None means all of them.
    /// Each is a repository of the factory, also when it is not among [`repositories`](Self::repositories).
    pub fn default_repositories(&self) -> &NamedRepositories {
        &self.default_repositories
    }

    /// The code of each repository that it gives one, which a pull request is shown with: `kp#13`.
    ///
    /// It makes no repository the factory's: a clone may come later, or be gone for a while, and its code stays.
    pub fn codes(&self) -> &BTreeMap<Repository, RepositoryCode> {
        &self.codes
    }

    /// The machine its state lives on, and the one writer of that state.
    pub fn hub(&self) -> &MachineName {
        &self.hub
    }

    /// Its name and its aliases: every name that finds it.
    pub fn names(&self) -> impl Iterator<Item = &FactoryName> {
        std::iter::once(&self.name).chain(&self.aliases)
    }

    /// Whether `name` is its name or one of its aliases.
    pub fn is_called(&self, name: &FactoryName) -> bool {
        self.names().any(|own| own == name)
    }
}

/// What changes of a factory: each part that is there replaces what the factory had.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactoryChange {
    pub aliases: Option<BTreeSet<FactoryName>>,
    pub repositories: Option<NamedRepositories>,
    /// Its default set, which none in it takes away.
    pub default_repositories: Option<NamedRepositories>,
    /// The code that each of these repositories has from now on, or none. The others keep theirs.
    pub codes: BTreeMap<Repository, Option<RepositoryCode>>,
    /// Its directory on this machine.
    pub directory: Option<FactoryDir>,
}

/// The fleet directory: which machines exist, and which factories are declared, each with its hub.
///
/// It is the aggregate root of the fleet, and the copy that one daemon holds: the machine that holds it is
/// [`this_machine`](Self::this_machine), and while the fleet is one machine it is the only machine there.
/// Its store reads and writes it whole.
///
/// Invariants:
///
/// - this machine is one of its machines;
/// - every factory names a hub that is one of its machines;
/// - a name or an alias belongs to one factory at most, so a name finds one factory;
/// - a code names one repository, and a repository has its code from one factory, so `kp#13` is one pull request;
/// - a machine has directories of declared factories alone, and no two of them are one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetDirectory {
    this_machine: MachineName,
    machines: BTreeMap<MachineName, Machine>,
    factories: BTreeMap<FactoryName, Factory>,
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
    /// A machine has a directory of a factory that is not declared.
    #[error("the machine `{machine}` has a directory of `{factory}`, which is no factory")]
    DirectoryOfNone {
        machine: MachineName,
        factory: FactoryName,
    },
    /// Two factories have one directory on a machine.
    #[error("two factories have the directory `{directory}` on the machine `{machine}`")]
    DirectoryTwice {
        machine: MachineName,
        directory: FactoryDir,
    },
    /// A factory could not be declared in it.
    #[error("the factory `{factory}`: {error}")]
    Factory {
        factory: FactoryName,
        error: DeclareFactoryError,
    },
}

/// Why a factory was not declared.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeclareFactoryError {
    /// A factory of the directory has that name, or the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the factory `{factory}`'s")]
    NameTaken {
        name: FactoryName,
        factory: FactoryName,
    },
    /// Another repository has the code, in this factory or in another.
    #[error("the code `{code}` is the repository `{repository}`'s, in the factory `{factory}`")]
    CodeTaken {
        code: RepositoryCode,
        repository: Box<Repository>,
        factory: FactoryName,
    },
    /// Another factory gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the factory `{factory}`")]
    CodedElsewhere {
        repository: Box<Repository>,
        code: RepositoryCode,
        factory: FactoryName,
    },
    /// The hub is no machine of the directory.
    #[error("no machine of the fleet is called `{hub}`")]
    UnknownHub { hub: MachineName },
    /// The directory is another factory's on this machine.
    #[error("the directory `{directory}` is the factory `{factory}`'s")]
    DirectoryTaken {
        directory: FactoryDir,
        factory: FactoryName,
    },
    /// The machine could not make the directory, or what is there is no directory.
    #[error("the directory `{directory}` cannot be a factory's: {reason}")]
    DirectoryUnusable {
        directory: FactoryDir,
        reason: String,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
    /// The factory has its own name among its aliases.
    #[error("the factory cannot be declared so: {error}")]
    Invalid { error: FactoryError },
}

/// Why a factory was not changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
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
        repository: Box<Repository>,
        factory: FactoryName,
    },
    /// Another factory gives the repository its code.
    #[error("the repository `{repository}` has the code `{code}` from the factory `{factory}`")]
    CodedElsewhere {
        repository: Box<Repository>,
        code: RepositoryCode,
        factory: FactoryName,
    },
    /// The code of a repository is to be taken away, and no factory gives it one.
    #[error("the repository `{repository}` has no code")]
    NoCode { repository: Box<Repository> },
    /// The directory is another factory's on this machine.
    #[error("the directory `{directory}` is the factory `{factory}`'s")]
    DirectoryTaken {
        directory: FactoryDir,
        factory: FactoryName,
    },
    /// The machine could not make the directory, or what is there is no directory.
    #[error("the directory `{directory}` cannot be a factory's: {reason}")]
    DirectoryUnusable {
        directory: FactoryDir,
        reason: String,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
    /// The change leaves the factory with its own name among its aliases.
    #[error("the factory cannot be changed so: {error}")]
    Invalid { error: FactoryError },
}

/// Why a factory was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveFactoryError {
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// Workspaces are left in it that are neither archived nor a clone.
    #[error(
        "the factory `{factory}` still has workspaces, which `komrade workspace archive` or `komrade workspace rm` takes away first: {}",
        listed(workspaces)
    )]
    HasWorkspaces {
        factory: FactoryName,
        workspaces: BTreeSet<WorkspaceAddress>,
    },
    /// It is not known which workspaces are left in it.
    #[error("the factory `{factory}` may still have workspaces: {error}")]
    WorkspacesNotKnown {
        factory: FactoryName,
        error: FactoryWorkspacesError,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
}

/// Why a factory cannot give a repository the code that it does.
enum CodeClash {
    /// `repository` has the code.
    Code {
        code: RepositoryCode,
        repository: Box<Repository>,
        factory: FactoryName,
    },
    /// The repository has another code, from another factory.
    Repository {
        repository: Box<Repository>,
        code: RepositoryCode,
        factory: FactoryName,
    },
}

fn listed(workspaces: &BTreeSet<WorkspaceAddress>) -> String {
    let named: Vec<_> = workspaces.iter().map(|it| format!("`{it}`")).collect();
    named.join(", ")
}

impl FleetDirectory {
    /// The directory of a daemon that starts for the first time: this machine, and no factory.
    pub fn new(this_machine: MachineName) -> Self {
        Self {
            machines: BTreeMap::from([(this_machine.clone(), Machine::new(this_machine.clone()))]),
            this_machine,
            factories: BTreeMap::new(),
        }
    }

    /// The directory again, from what a store kept of it, checked as if each entry was written anew.
    ///
    /// # Errors
    ///
    /// [`FleetDirectoryError`] when what was kept breaks an invariant of the directory.
    pub fn restore(
        this_machine: MachineName,
        machines: impl IntoIterator<Item = Machine>,
        factories: impl IntoIterator<Item = Factory>,
    ) -> Result<Self, FleetDirectoryError> {
        let mut directory = Self {
            this_machine,
            machines: BTreeMap::new(),
            factories: BTreeMap::new(),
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
            let name = factory.name.clone();
            directory
                .declare(factory, None)
                .map_err(|error| FleetDirectoryError::Factory {
                    factory: name,
                    error,
                })?;
        }
        for machine in directory.machines.values() {
            for (factory, held) in &machine.directories {
                if !directory.factories.contains_key(factory) {
                    return Err(FleetDirectoryError::DirectoryOfNone {
                        machine: machine.name.clone(),
                        factory: factory.clone(),
                    });
                }
                if machine.owner_of(held, factory).is_some() {
                    return Err(FleetDirectoryError::DirectoryTwice {
                        machine: machine.name.clone(),
                        directory: held.clone(),
                    });
                }
            }
        }
        Ok(directory)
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

    /// The code of every repository that a factory gives one.
    pub fn codes(&self) -> BTreeMap<Repository, RepositoryCode> {
        self.factories
            .values()
            .flat_map(|factory| factory.codes.clone())
            .collect()
    }

    /// The directory on this machine of the factory whose own name is `factory`, when it has one here.
    pub fn directory_of(&self, factory: &FactoryName) -> Option<&FactoryDir> {
        self.here()?.directories.get(factory)
    }

    /// This machine's entry, which is always there.
    pub(crate) fn here(&self) -> Option<&Machine> {
        self.machines.get(&self.this_machine)
    }

    /// Declares `factory`, with `directory` as its directory on this machine when it has one here.
    ///
    /// # Errors
    ///
    /// [`DeclareFactoryError`] when one of its names or codes is taken, its hub is no machine of the directory, or
    /// `directory` is another factory's. Nothing changes then.
    pub fn declare(
        &mut self,
        factory: Factory,
        directory: Option<FactoryDir>,
    ) -> Result<(), DeclareFactoryError> {
        if let Some((name, owner)) = self.taken(&factory, None) {
            return Err(DeclareFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        match self.code_clash(&factory) {
            None => {}
            Some(CodeClash::Code {
                code,
                repository,
                factory,
            }) => {
                return Err(DeclareFactoryError::CodeTaken {
                    code,
                    repository,
                    factory,
                });
            }
            Some(CodeClash::Repository {
                repository,
                code,
                factory,
            }) => {
                return Err(DeclareFactoryError::CodedElsewhere {
                    repository,
                    code,
                    factory,
                });
            }
        }
        if !self.machines.contains_key(&factory.hub) {
            return Err(DeclareFactoryError::UnknownHub {
                hub: factory.hub.clone(),
            });
        }
        if let Some(directory) = directory {
            if let Some(owner) = self.directory_owner(&directory, &factory.name) {
                return Err(DeclareFactoryError::DirectoryTaken {
                    directory,
                    factory: owner,
                });
            }
            self.put(factory.name.clone(), directory);
        }
        self.factories.insert(factory.name.clone(), factory);
        Ok(())
    }

    /// Changes the factory that `name` finds, and returns it as it is now.
    ///
    /// # Errors
    ///
    /// [`ChangeFactoryError`] when no factory is called `name`, an alias, a code or the directory is taken, or the
    /// factory would break its own rules. Nothing changes then.
    pub fn change(
        &mut self,
        name: &FactoryName,
        change: FactoryChange,
    ) -> Result<&Factory, ChangeFactoryError> {
        let unknown = || ChangeFactoryError::UnknownFactory { name: name.clone() };
        let current = self.factory(name).ok_or_else(unknown)?;
        let mut codes = current.codes.clone();
        for (repository, code) in change.codes {
            if let Some(code) = code {
                codes.insert(repository, code);
            } else if codes.remove(&repository).is_none() {
                return Err(self.without_a_code_of_its_own(repository));
            }
        }
        let changed = Factory::new(
            current.name.clone(),
            change.aliases.unwrap_or_else(|| current.aliases.clone()),
            change
                .repositories
                .unwrap_or_else(|| current.repositories.clone()),
            current.hub.clone(),
        )
        .map_err(|error| ChangeFactoryError::Invalid { error })?
        .with_default_repositories(
            change
                .default_repositories
                .unwrap_or_else(|| current.default_repositories.clone()),
        )
        .with_codes(codes);
        if let Some((name, owner)) = self.taken(&changed, Some(&changed.name)) {
            return Err(ChangeFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        match self.code_clash(&changed) {
            None => {}
            Some(CodeClash::Code {
                code,
                repository,
                factory,
            }) => {
                return Err(ChangeFactoryError::CodeTaken {
                    code,
                    repository,
                    factory,
                });
            }
            Some(CodeClash::Repository {
                repository,
                code,
                factory,
            }) => {
                return Err(ChangeFactoryError::CodedElsewhere {
                    repository,
                    code,
                    factory,
                });
            }
        }
        if let Some(directory) = change.directory {
            if let Some(owner) = self.directory_owner(&directory, &changed.name) {
                return Err(ChangeFactoryError::DirectoryTaken {
                    directory,
                    factory: owner,
                });
            }
            self.put(changed.name.clone(), directory);
        }
        let key = changed.name.clone();
        self.factories.insert(key.clone(), changed);
        self.factories.get(&key).ok_or_else(unknown)
    }

    /// Removes the factory that `name` finds, and its directory from every machine's entry, and returns it.
    /// What is on disk stays.
    ///
    /// # Errors
    ///
    /// [`RemoveFactoryError::UnknownFactory`] when no factory is called `name`.
    pub fn remove(&mut self, name: &FactoryName) -> Result<Factory, RemoveFactoryError> {
        let key = self
            .factory(name)
            .map(|factory| factory.name.clone())
            .ok_or_else(|| RemoveFactoryError::UnknownFactory { name: name.clone() })?;
        for machine in self.machines.values_mut() {
            machine.directories.remove(&key);
        }
        self.factories
            .remove(&key)
            .ok_or_else(|| RemoveFactoryError::UnknownFactory { name: name.clone() })
    }

    /// Why no code of `repository` is taken away from a factory that gives it none.
    fn without_a_code_of_its_own(&self, repository: Repository) -> ChangeFactoryError {
        let elsewhere = self.factories.values().find_map(|factory| {
            let code = factory.codes.get(&repository)?;
            Some((code.clone(), factory.name.clone()))
        });
        let repository = Box::new(repository);
        match elsewhere {
            Some((code, factory)) => ChangeFactoryError::CodedElsewhere {
                repository,
                code,
                factory,
            },
            None => ChangeFactoryError::NoCode { repository },
        }
    }

    /// The factory other than `except` that has `directory` on this machine.
    fn directory_owner(&self, directory: &FactoryDir, except: &FactoryName) -> Option<FactoryName> {
        self.here()?.owner_of(directory, except).cloned()
    }

    /// Makes `directory` the one of `factory` on this machine.
    fn put(&mut self, factory: FactoryName, directory: FactoryDir) {
        if let Some(here) = self.machines.get_mut(&self.this_machine) {
            here.directories.insert(factory, directory);
        }
    }

    /// The first code of `factory` that another repository has, in it or in another factory, or that is for a
    /// repository with a code from another factory. What the directory holds of `factory` itself does not count.
    fn code_clash(&self, factory: &Factory) -> Option<CodeClash> {
        let others = || {
            self.factories
                .values()
                .filter(|other| other.name != factory.name)
                .chain([factory])
                .flat_map(|of| of.codes.iter().map(move |(held, code)| (of, held, code)))
        };
        factory.codes.iter().find_map(|(repository, code)| {
            others().find_map(|(of, held, taken)| {
                if held != repository && taken == code {
                    return Some(CodeClash::Code {
                        code: code.clone(),
                        repository: Box::new(held.clone()),
                        factory: of.name.clone(),
                    });
                }
                (held == repository && of.name != factory.name).then(|| CodeClash::Repository {
                    repository: Box::new(repository.clone()),
                    code: taken.clone(),
                    factory: of.name.clone(),
                })
            })
        })
    }

    /// The first name of `factory` that a factory other than `except` has, with that factory's name.
    fn taken(
        &self,
        factory: &Factory,
        except: Option<&FactoryName>,
    ) -> Option<(FactoryName, FactoryName)> {
        factory.names().find_map(|name| {
            self.factories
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

    fn name(text: &str) -> FactoryName {
        FactoryName::new(text).expect("a factory name")
    }

    fn machine(text: &str) -> MachineName {
        MachineName::new(text).expect("a machine name")
    }

    fn repository(text: &str) -> Repository {
        text.parse().expect("a repository")
    }

    fn factory(called: &str, aliases: &[&str], repositories: &[&str]) -> Factory {
        Factory::new(
            name(called),
            aliases.iter().copied().map(name).collect(),
            repositories.iter().copied().map(repository).collect(),
            machine("laptop"),
        )
        .expect("a factory")
    }

    #[test]
    fn a_new_directory_holds_this_machine_and_no_factory() {
        let directory = FleetDirectory::new(machine("laptop"));

        assert_eq!(directory.this_machine(), "laptop");
        assert_eq!(
            directory.machines().map(Machine::name).collect::<Vec<_>>(),
            [&machine("laptop")]
        );
        assert_eq!(directory.factories().count(), 0);
    }

    fn dir(text: &str) -> FactoryDir {
        FactoryDir::new(text).expect("a directory")
    }

    #[test]
    fn a_factory_may_name_no_repository_and_never_itself_as_an_alias() {
        let none = Factory::new(
            name("gmq"),
            BTreeSet::new(),
            NamedRepositories::default(),
            machine("laptop"),
        );
        let itself = Factory::new(
            name("gmq"),
            BTreeSet::from([name("gmq")]),
            [repository("github.com/cruxy-eu/gmq")]
                .into_iter()
                .collect(),
            machine("laptop"),
        );

        assert!(none.is_ok(), "{none:?}");
        assert_eq!(itself, Err(FactoryError::AliasIsName { name: name("gmq") }));
    }

    #[test]
    fn a_name_or_an_alias_finds_one_factory_and_is_never_taken_twice() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(
                factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");

        let alias_as_name =
            directory.declare(factory("kp", &[], &["github.com/cruxy-eu/kp"]), None);
        let name_as_alias = directory.declare(
            factory("gmq", &["komrade"], &["github.com/cruxy-eu/gmq"]),
            None,
        );

        assert_eq!(
            directory.factory(&name("kp")).map(Factory::name),
            Some(&name("komrade"))
        );
        assert_eq!(
            alias_as_name,
            Err(DeclareFactoryError::NameTaken {
                name: name("kp"),
                factory: name("komrade")
            })
        );
        assert_eq!(
            name_as_alias,
            Err(DeclareFactoryError::NameTaken {
                name: name("komrade"),
                factory: name("komrade")
            })
        );
    }

    #[test]
    fn a_hub_is_a_machine_of_the_directory() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        let elsewhere = Factory::new(
            name("gmq"),
            BTreeSet::new(),
            [repository("github.com/cruxy-eu/gmq")]
                .into_iter()
                .collect(),
            machine("minipc"),
        )
        .expect("a factory");

        assert_eq!(
            directory.declare(elsewhere, None),
            Err(DeclareFactoryError::UnknownHub {
                hub: machine("minipc")
            })
        );
    }

    #[test]
    fn a_change_replaces_the_parts_it_names_and_keeps_the_rest() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(
                factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");

        let changed = directory
            .change(
                &name("kp"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([name("cx")])),
                    ..FactoryChange::default()
                },
            )
            .cloned();

        assert_eq!(
            changed,
            Ok(factory(
                "komrade",
                &["cx"],
                &["github.com/cruxy-eu/komrade"]
            ))
        );
        assert_eq!(directory.factory(&name("kp")), None);
    }

    #[test]
    fn a_change_that_breaks_a_rule_changes_nothing() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(
                factory("komrade", &[], &["github.com/cruxy-eu/komrade"]),
                None,
            )
            .expect("declared");
        directory
            .declare(factory("gmq", &[], &["github.com/cruxy-eu/gmq"]), None)
            .expect("declared");
        let before = directory.clone();

        let taken = directory
            .change(
                &name("gmq"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([name("komrade")])),
                    ..FactoryChange::default()
                },
            )
            .cloned();
        let itself = directory
            .change(
                &name("gmq"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([name("gmq")])),
                    ..FactoryChange::default()
                },
            )
            .cloned();

        assert_eq!(
            taken,
            Err(ChangeFactoryError::NameTaken {
                name: name("komrade"),
                factory: name("komrade")
            })
        );
        assert_eq!(
            itself,
            Err(ChangeFactoryError::Invalid {
                error: FactoryError::AliasIsName { name: name("gmq") }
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
        let mut directory = FleetDirectory::new(machine("laptop"));
        let widgets = factory("widgets", &[], &[APP]).with_codes(codes(&[(PLATFORM, "wp")]));
        directory.declare(widgets, None).expect("declared");
        let before = directory.clone();
        let mut declared = |of: &[(&str, &str)]| {
            directory.declare(factory("docs", &[], &[]).with_codes(codes(of)), None)
        };

        assert_eq!(
            declared(&[(APP, "wp")]),
            Err(DeclareFactoryError::CodeTaken {
                code: code("wp"),
                repository: Box::new(repository(PLATFORM)),
                factory: name("widgets"),
            })
        );
        assert_eq!(
            declared(&[(PLATFORM, "p")]),
            Err(DeclareFactoryError::CodedElsewhere {
                repository: Box::new(repository(PLATFORM)),
                code: code("wp"),
                factory: name("widgets"),
            })
        );
        assert_eq!(
            declared(&[(APP, "w"), ("github.com/acme/docs", "w")]),
            Err(DeclareFactoryError::CodeTaken {
                code: code("w"),
                repository: Box::new(repository(APP)),
                factory: name("docs"),
            })
        );
        assert_eq!(directory, before);
        assert_eq!(directory.codes(), codes(&[(PLATFORM, "wp")]));
    }

    #[test]
    fn a_change_gives_takes_and_swaps_the_codes_it_names_and_leaves_the_others() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(factory("widgets", &[], &[APP]), None)
            .expect("declared");
        let mut changed = |of: &[(&str, Option<&str>)]| {
            let change = FactoryChange {
                codes: of
                    .iter()
                    .map(|(held, text)| (repository(held), text.map(code)))
                    .collect(),
                ..FactoryChange::default()
            };
            directory
                .change(&name("widgets"), change)
                .map(|factory| factory.codes().clone())
        };

        assert_eq!(changed(&[]), Ok(codes(&[])));
        assert_eq!(changed(&[(APP, Some("w"))]), Ok(codes(&[(APP, "w")])));
        assert_eq!(
            changed(&[(PLATFORM, Some("wp"))]),
            Ok(codes(&[(APP, "w"), (PLATFORM, "wp")]))
        );
        assert_eq!(
            changed(&[(APP, Some("wp"))]),
            Err(ChangeFactoryError::CodeTaken {
                code: code("wp"),
                repository: Box::new(repository(PLATFORM)),
                factory: name("widgets"),
            })
        );
        assert_eq!(
            changed(&[(APP, Some("wp")), (PLATFORM, Some("w"))]),
            Ok(codes(&[(APP, "wp"), (PLATFORM, "w")]))
        );
        assert_eq!(changed(&[(APP, None)]), Ok(codes(&[(PLATFORM, "w")])));
    }

    #[test]
    fn a_code_that_the_factory_does_not_give_cannot_be_taken_away_from_it() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        let widgets = factory("widgets", &[], &[]).with_codes(codes(&[(PLATFORM, "wp")]));
        directory.declare(widgets, None).expect("declared");
        directory
            .declare(factory("docs", &[], &[]), None)
            .expect("declared");
        let before = directory.clone();
        let mut taken_away = |held: &str| {
            let change = FactoryChange {
                codes: BTreeMap::from([(repository(held), None)]),
                ..FactoryChange::default()
            };
            directory.change(&name("docs"), change).cloned()
        };

        assert_eq!(
            taken_away(APP),
            Err(ChangeFactoryError::NoCode {
                repository: Box::new(repository(APP)),
            })
        );
        assert_eq!(
            taken_away(PLATFORM),
            Err(ChangeFactoryError::CodedElsewhere {
                repository: Box::new(repository(PLATFORM)),
                code: code("wp"),
                factory: name("widgets"),
            })
        );
        assert_eq!(directory, before);
    }

    #[test]
    fn a_factory_is_removed_by_its_name_or_an_alias() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
        directory.declare(komrade.clone(), None).expect("declared");

        assert_eq!(directory.remove(&name("kp")), Ok(komrade));
        assert_eq!(
            directory.remove(&name("komrade")),
            Err(RemoveFactoryError::UnknownFactory {
                name: name("komrade")
            })
        );
    }

    #[test]
    fn a_kept_factory_whose_hub_is_no_machine_of_the_directory_is_not_restored() {
        let elsewhere = Factory::new(
            name("gmq"),
            BTreeSet::new(),
            [repository("github.com/cruxy-eu/gmq")]
                .into_iter()
                .collect(),
            machine("minipc"),
        )
        .expect("a factory");

        let restored = FleetDirectory::restore(
            machine("laptop"),
            [Machine::new(machine("laptop"))],
            [elsewhere],
        );

        assert_eq!(
            restored,
            Err(FleetDirectoryError::Factory {
                factory: name("gmq"),
                error: DeclareFactoryError::UnknownHub {
                    hub: machine("minipc")
                },
            })
        );
    }

    #[test]
    fn what_was_kept_is_checked_as_it_is_restored() {
        let laptop = Machine::new(machine("laptop"));

        let missing = FleetDirectory::restore(machine("devbox"), [laptop.clone()], []);
        let twice =
            FleetDirectory::restore(machine("laptop"), [laptop.clone(), laptop.clone()], []);
        let clash = FleetDirectory::restore(
            machine("laptop"),
            [laptop],
            [
                factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]),
                factory("kp", &[], &["github.com/cruxy-eu/kp"]),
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
            Err(FleetDirectoryError::Factory {
                factory: name("kp"),
                error: DeclareFactoryError::NameTaken {
                    name: name("kp"),
                    factory: name("komrade")
                }
            })
        );
    }

    #[test]
    fn no_two_factories_have_one_directory_and_the_deepest_wins() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(factory("cruxy", &[], &[]), Some(dir("/git/cruxy")))
            .expect("declared");
        directory
            .declare(
                factory("komrade", &[], &[]),
                Some(dir("/git/cruxy/komrade")),
            )
            .expect("declared below another");
        let before = directory.clone();

        let declared = directory.declare(factory("gmq", &[], &[]), Some(dir("/git/cruxy")));
        let changed = directory
            .change(
                &name("komrade"),
                FactoryChange {
                    directory: Some(dir("/git/cruxy")),
                    ..FactoryChange::default()
                },
            )
            .cloned();

        let at = |path: &str| {
            before
                .here()
                .and_then(|here| here.factory_at(Path::new(path)))
        };
        assert_eq!(at("/git/cruxy/komrade/main"), Some(&name("komrade")));
        assert_eq!(at("/git/cruxy/website"), Some(&name("cruxy")));
        assert_eq!(at("/git/cymo"), None);
        assert_eq!(
            declared,
            Err(DeclareFactoryError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                factory: name("cruxy"),
            })
        );
        assert_eq!(
            changed,
            Err(ChangeFactoryError::DirectoryTaken {
                directory: dir("/git/cruxy"),
                factory: name("cruxy"),
            })
        );
        assert_eq!(directory, before);
    }

    #[test]
    fn the_directory_of_a_factory_changes_and_goes_with_it() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(factory("kp", &["platform"], &[]), Some(dir("/git/kp")))
            .expect("declared");

        directory
            .change(
                &name("platform"),
                FactoryChange {
                    directory: Some(dir("/git/cymo/kp")),
                    ..FactoryChange::default()
                },
            )
            .expect("changed");
        let moved = directory.directory_of(&name("kp")).cloned();
        directory.remove(&name("kp")).expect("removed");

        assert_eq!(moved, Some(dir("/git/cymo/kp")));
        assert_eq!(directory, FleetDirectory::new(machine("laptop")));
    }

    #[test]
    fn kept_directories_are_of_factories_and_each_of_one() {
        let laptop = |directories: &[(&str, &str)]| {
            Machine::with_directories(
                machine("laptop"),
                directories
                    .iter()
                    .map(|(factory, directory)| (name(factory), dir(directory)))
                    .collect(),
            )
        };

        let of_none =
            FleetDirectory::restore(machine("laptop"), [laptop(&[("kp", "/git/kp")])], []);
        let twice = FleetDirectory::restore(
            machine("laptop"),
            [laptop(&[("kp", "/git/kp"), ("gmq", "/git/kp")])],
            [factory("kp", &[], &[]), factory("gmq", &[], &[])],
        );

        assert_eq!(
            of_none,
            Err(FleetDirectoryError::DirectoryOfNone {
                machine: machine("laptop"),
                factory: name("kp"),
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
