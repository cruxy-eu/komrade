//! A factory of the fleet directory: what several projects belong to, with the hub of all of them.

use std::collections::BTreeSet;

use komrade_kernel::{FactoryName, MachineName, ProjectName};

use crate::contracts::DirectoryStoreError;

/// A factory, as the fleet directory declares it: a name, its aliases, and its hub.
///
/// It is an entity of the [`FleetDirectory`](crate::FleetDirectory), by its name.
/// Each [`Project`](crate::Project) names the factory it belongs to. A factory has no directory: its projects have.
/// Who works its board comes with Komrades, milestone E of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Factory {
    name: FactoryName,
    aliases: BTreeSet<FactoryName>,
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
    /// The factory `name`, known by `aliases` too, with its state and that of its projects at `hub`.
    ///
    /// # Errors
    ///
    /// [`FactoryError`] when its own name is among its aliases.
    pub fn new(
        name: FactoryName,
        aliases: BTreeSet<FactoryName>,
        hub: MachineName,
    ) -> Result<Self, FactoryError> {
        if aliases.contains(&name) {
            return Err(FactoryError::AliasIsName { name });
        }
        Ok(Self { name, aliases, hub })
    }

    pub fn name(&self) -> &FactoryName {
        &self.name
    }

    /// The other names that find it.
    pub fn aliases(&self) -> &BTreeSet<FactoryName> {
        &self.aliases
    }

    /// The machine that its state lives on, with that of its projects, and the one writer of it.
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
    /// Projects belong to it.
    #[error(
        "the factory `{factory}` still has projects, which `komrade project rm` or `komrade project set --factory` takes away first: {}",
        listed(projects)
    )]
    HasProjects {
        factory: FactoryName,
        projects: BTreeSet<ProjectName>,
    },
    /// The fleet directory could not be kept, so nothing changed.
    #[error("nothing changed: {error}")]
    NotKept { error: DirectoryStoreError },
}

/// `names`, each as code, one after another.
pub(crate) fn listed<T: std::fmt::Display>(names: &BTreeSet<T>) -> String {
    let named: Vec<_> = names.iter().map(|it| format!("`{it}`")).collect();
    named.join(", ")
}
