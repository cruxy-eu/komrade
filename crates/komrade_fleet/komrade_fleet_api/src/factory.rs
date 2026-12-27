//! The factories of the fleet directory, and the operations on them.

use komrade_control_api::Operation;
use komrade_kernel::{FactoryName, MachineName, ProjectName};
use serde::{Deserialize, Serialize};

use crate::{Fleet, listed};

/// A factory: its name, the other names that find it, and its hub. Each [`Project`](crate::Project) names the one it
/// belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Factory {
    pub name: FactoryName,
    /// Its aliases, sorted.
    pub aliases: Vec<FactoryName>,
    /// The machine that its state lives on, with that of its projects.
    pub hub: MachineName,
}

impl Factory {
    /// Whether `name` is its name or one of its aliases.
    pub fn is_called(&self, name: &FactoryName) -> bool {
        &self.name == name || self.aliases.contains(name)
    }
}

/// `declare-factory`: declare a factory, known by `aliases` too, with its state at `hub`, or at the daemon's machine
/// when none is named. Answered with the factory.
///
/// `{ "operation": "declare-factory", "name": "acme" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclareFactory {
    pub name: FactoryName,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<FactoryName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<MachineName>,
}

impl Operation for DeclareFactory {
    type Feature = Fleet;
    const NAME: &'static str = "declare-factory";
    type Answer = Factory;
    type Error = DeclareFactoryError;
}

/// `change-factory`: change the factory that `factory` finds, by its name or an alias. A part that is there replaces
/// what the factory had, and a part that is not leaves it. Answered with the factory as it is now.
///
/// `{ "operation": "change-factory", "factory": "acme", "aliases": ["ac"] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeFactory {
    pub factory: FactoryName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<FactoryName>>,
}

impl Operation for ChangeFactory {
    type Feature = Fleet;
    const NAME: &'static str = "change-factory";
    type Answer = Factory;
    type Error = ChangeFactoryError;
}

/// `remove-factory`: remove the factory that `factory` finds, by its name or an alias, once no project belongs to it.
/// Answered with the factory as it was.
///
/// `{ "operation": "remove-factory", "factory": "acme" }`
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
/// With `serde`: `{ "error": "name-taken", "name": "ac", "factory": "acme" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DeclareFactoryError {
    /// A factory has that name, or the name of an alias, as its name or as an alias.
    #[error("the name `{name}` is the factory `{factory}`'s")]
    NameTaken {
        name: FactoryName,
        factory: FactoryName,
    },
    /// The hub is no machine of the fleet.
    #[error("no machine of the fleet is called `{hub}`")]
    UnknownHub { hub: MachineName },
    /// The factory has its own name among its aliases.
    #[error("a factory does not have its own name as an alias")]
    AliasIsName,
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

/// Why a factory was not changed.
///
/// With `serde`: `{ "error": "unknown-factory", "name": "acme" }`.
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
    /// The change gives the factory its own name as an alias.
    #[error("a factory does not have its own name as an alias")]
    AliasIsName,
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}

/// Why a factory was not removed.
///
/// With `serde`: `{ "error": "has-projects", "factory": "acme", "projects": ["platform"] }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RemoveFactoryError {
    /// No factory has that name or alias.
    #[error("no factory is called `{name}`")]
    UnknownFactory { name: FactoryName },
    /// Projects belong to it, by their names. It goes once each was removed or went to another factory.
    #[error(
        "the factory `{factory}` still has projects, which `komrade project rm` or `komrade project set --factory` takes away first: {}",
        listed(projects)
    )]
    HasProjects {
        factory: FactoryName,
        projects: Vec<ProjectName>,
    },
    /// The daemon could not keep the change, so nothing changed.
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
}
