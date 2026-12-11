//! The fleet directory: the aggregate root, and the entries it holds.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::{FactoryName, MachineName, Repository};

/// A machine of the fleet: a computer that runs a komrade daemon.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// Its key, its labels and its capacity come with the fleet of several machines, milestone F of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    name: MachineName,
}

impl Machine {
    pub fn new(name: MachineName) -> Self {
        Self { name }
    }

    pub fn name(&self) -> &MachineName {
        &self.name
    }
}

/// A factory, as the fleet directory declares it: a name, its aliases, the repositories it works on, and its hub.
///
/// It is an entity of the [`FleetDirectory`], by its name.
/// It names repositories and never directories, so every machine agrees on what it holds.
/// Who works its board comes with Komrades, milestone E of the plan, and the default set of its repositories with
/// workspaces, step A4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Factory {
    name: FactoryName,
    aliases: BTreeSet<FactoryName>,
    repositories: BTreeSet<Repository>,
    hub: MachineName,
}

/// What is wrong with the parts of a [`Factory`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FactoryError {
    /// A factory works on at least one repository.
    #[error("the factory `{name}` names no repository")]
    NoRepository { name: FactoryName },
    /// An alias is another name than the factory's own.
    #[error("the factory `{name}` has its own name as an alias")]
    AliasIsName { name: FactoryName },
}

impl Factory {
    /// The factory `name`, known by `aliases` too, on `repositories`, with its state at `hub`.
    ///
    /// # Errors
    ///
    /// [`FactoryError`] when it names no repository, or its own name among its aliases.
    pub fn new(
        name: FactoryName,
        aliases: BTreeSet<FactoryName>,
        repositories: BTreeSet<Repository>,
        hub: MachineName,
    ) -> Result<Self, FactoryError> {
        if repositories.is_empty() {
            return Err(FactoryError::NoRepository { name });
        }
        if aliases.contains(&name) {
            return Err(FactoryError::AliasIsName { name });
        }
        Ok(Self {
            name,
            aliases,
            repositories,
            hub,
        })
    }

    pub fn name(&self) -> &FactoryName {
        &self.name
    }

    /// The other names that find it, in a search and in an address.
    pub fn aliases(&self) -> &BTreeSet<FactoryName> {
        &self.aliases
    }

    pub fn repositories(&self) -> &BTreeSet<Repository> {
        &self.repositories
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
    pub repositories: Option<BTreeSet<Repository>>,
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
/// - a name or an alias belongs to one factory at most, so a name finds one factory.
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
    /// The hub is no machine of the directory.
    #[error("no machine of the fleet is called `{hub}`")]
    UnknownHub { hub: MachineName },
    /// The factory names no repository, or its own name among its aliases.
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
    /// The change leaves the factory with no repository, or with its own name among its aliases.
    #[error("the factory cannot be changed so: {error}")]
    Invalid { error: FactoryError },
}

/// Why a factory was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveFactoryError {
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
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
                .declare(factory)
                .map_err(|error| FleetDirectoryError::Factory {
                    factory: name,
                    error,
                })?;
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

    /// Declares `factory`.
    ///
    /// # Errors
    ///
    /// [`DeclareFactoryError`] when one of its names is taken, or its hub is no machine of the directory.
    pub fn declare(&mut self, factory: Factory) -> Result<(), DeclareFactoryError> {
        if let Some((name, owner)) = self.taken(&factory, None) {
            return Err(DeclareFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        if !self.machines.contains_key(&factory.hub) {
            return Err(DeclareFactoryError::UnknownHub {
                hub: factory.hub.clone(),
            });
        }
        self.factories.insert(factory.name.clone(), factory);
        Ok(())
    }

    /// Changes the factory that `name` finds, and returns it as it is now.
    ///
    /// # Errors
    ///
    /// [`ChangeFactoryError`] when no factory is called `name`, an alias is another factory's, or the factory would
    /// break its own rules. Nothing changes then.
    pub fn change(
        &mut self,
        name: &FactoryName,
        change: FactoryChange,
    ) -> Result<&Factory, ChangeFactoryError> {
        let unknown = || ChangeFactoryError::UnknownFactory { name: name.clone() };
        let current = self.factory(name).ok_or_else(unknown)?;
        let changed = Factory::new(
            current.name.clone(),
            change.aliases.unwrap_or_else(|| current.aliases.clone()),
            change
                .repositories
                .unwrap_or_else(|| current.repositories.clone()),
            current.hub.clone(),
        )
        .map_err(|error| ChangeFactoryError::Invalid { error })?;
        if let Some((name, owner)) = self.taken(&changed, Some(&changed.name)) {
            return Err(ChangeFactoryError::NameTaken {
                name,
                factory: owner,
            });
        }
        let key = changed.name.clone();
        self.factories.insert(key.clone(), changed);
        self.factories.get(&key).ok_or_else(unknown)
    }

    /// Removes the factory that `name` finds, and returns it.
    ///
    /// # Errors
    ///
    /// [`RemoveFactoryError::UnknownFactory`] when no factory is called `name`.
    pub fn remove(&mut self, name: &FactoryName) -> Result<Factory, RemoveFactoryError> {
        let key = self
            .factory(name)
            .map(|factory| factory.name.clone())
            .ok_or_else(|| RemoveFactoryError::UnknownFactory { name: name.clone() })?;
        self.factories
            .remove(&key)
            .ok_or_else(|| RemoveFactoryError::UnknownFactory { name: name.clone() })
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

    #[test]
    fn a_factory_names_a_repository_and_not_itself_as_an_alias() {
        let none = Factory::new(
            name("gmq"),
            BTreeSet::new(),
            BTreeSet::new(),
            machine("laptop"),
        );
        let itself = Factory::new(
            name("gmq"),
            BTreeSet::from([name("gmq")]),
            BTreeSet::from([repository("github.com/cruxy-eu/gmq")]),
            machine("laptop"),
        );

        assert_eq!(none, Err(FactoryError::NoRepository { name: name("gmq") }));
        assert_eq!(itself, Err(FactoryError::AliasIsName { name: name("gmq") }));
    }

    #[test]
    fn a_name_or_an_alias_finds_one_factory_and_is_never_taken_twice() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(factory(
                "komrade",
                &["kp"],
                &["github.com/cruxy-eu/komrade"],
            ))
            .expect("declared");

        let alias_as_name = directory.declare(factory("kp", &[], &["github.com/cruxy-eu/kp"]));
        let name_as_alias =
            directory.declare(factory("gmq", &["komrade"], &["github.com/cruxy-eu/gmq"]));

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
            BTreeSet::from([repository("github.com/cruxy-eu/gmq")]),
            machine("minipc"),
        )
        .expect("a factory");

        assert_eq!(
            directory.declare(elsewhere),
            Err(DeclareFactoryError::UnknownHub {
                hub: machine("minipc")
            })
        );
    }

    #[test]
    fn a_change_replaces_the_parts_it_names_and_keeps_the_rest() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        directory
            .declare(factory(
                "komrade",
                &["kp"],
                &["github.com/cruxy-eu/komrade"],
            ))
            .expect("declared");

        let changed = directory
            .change(
                &name("kp"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([name("cx")])),
                    repositories: None,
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
            .declare(factory("komrade", &[], &["github.com/cruxy-eu/komrade"]))
            .expect("declared");
        directory
            .declare(factory("gmq", &[], &["github.com/cruxy-eu/gmq"]))
            .expect("declared");
        let before = directory.clone();

        let taken = directory
            .change(
                &name("gmq"),
                FactoryChange {
                    aliases: Some(BTreeSet::from([name("komrade")])),
                    repositories: None,
                },
            )
            .cloned();
        let emptied = directory
            .change(
                &name("gmq"),
                FactoryChange {
                    aliases: None,
                    repositories: Some(BTreeSet::new()),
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
            emptied,
            Err(ChangeFactoryError::Invalid {
                error: FactoryError::NoRepository { name: name("gmq") }
            })
        );
        assert_eq!(directory, before);
    }

    #[test]
    fn a_factory_is_removed_by_its_name_or_an_alias() {
        let mut directory = FleetDirectory::new(machine("laptop"));
        let komrade = factory("komrade", &["kp"], &["github.com/cruxy-eu/komrade"]);
        directory.declare(komrade.clone()).expect("declared");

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
            BTreeSet::from([repository("github.com/cruxy-eu/gmq")]),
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
}
