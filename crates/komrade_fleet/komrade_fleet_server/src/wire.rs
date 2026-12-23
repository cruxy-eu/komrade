//! The fleet as it travels: each type of `komrade_fleet` that the feature shows, as the wire's.

use std::path::{Path, PathBuf};

use komrade_control_server::Reply;
use komrade_fleet::{self as fleet, FactoryChange, FactoryDir, FactoryError, Fleet, Request};
use komrade_fleet_api::{
    self as api, ChangeFactory, DeclareFactory, Directory, FleetOperation, RemoveFactory,
};

/// The request that an operation is, or the reply that refuses one whose directory is none.
pub(crate) fn request(operation: FleetOperation) -> Result<Request, Reply> {
    Ok(match operation {
        FleetOperation::DeclareFactory(DeclareFactory {
            name,
            aliases,
            repositories,
            default_repositories,
            codes,
            hub,
            directory,
        }) => Request::DeclareFactory {
            name,
            aliases: aliases.into_iter().collect(),
            repositories: repositories.into_iter().collect(),
            default_repositories: default_repositories.into_iter().collect(),
            codes,
            hub,
            directory: factory_dir(directory).map_err(|(directory, reason)| {
                Reply::of::<DeclareFactory>(Err(api::DeclareFactoryError::DirectoryUnusable {
                    directory,
                    reason,
                }))
            })?,
        },
        FleetOperation::ChangeFactory(ChangeFactory {
            factory,
            aliases,
            repositories,
            default_repositories,
            codes,
            directory,
        }) => Request::ChangeFactory {
            factory,
            change: FactoryChange {
                aliases: aliases.map(|aliases| aliases.into_iter().collect()),
                repositories: repositories.map(|repositories| repositories.into_iter().collect()),
                default_repositories: default_repositories
                    .map(|repositories| repositories.into_iter().collect()),
                codes,
                directory: factory_dir(directory).map_err(|(directory, reason)| {
                    Reply::of::<ChangeFactory>(Err(api::ChangeFactoryError::DirectoryUnusable {
                        directory,
                        reason,
                    }))
                })?,
            },
        },
        FleetOperation::RemoveFactory(RemoveFactory { factory }) => {
            Request::RemoveFactory { factory }
        }
    })
}

/// The directory that `path` is, or `path` again with why it is none.
fn factory_dir(path: Option<PathBuf>) -> Result<Option<FactoryDir>, (PathBuf, String)> {
    let Some(path) = path else {
        return Ok(None);
    };
    match FactoryDir::new(&path.to_string_lossy()) {
        Ok(directory) => Ok(Some(directory)),
        Err(error) => Err((path, error.to_string())),
    }
}

/// The live state: the directory of `fleet`, each factory with the repositories of the clones found for it.
pub(crate) fn directory(fleet: &Fleet) -> Directory {
    let directory = fleet.directory();
    Directory {
        this_machine: directory.this_machine().clone(),
        machines: directory
            .machines()
            .map(|machine| api::Machine {
                name: machine.name().clone(),
            })
            .collect(),
        factories: directory
            .factories()
            .map(|declared| factory(fleet, declared))
            .collect(),
    }
}

/// `factory` as `fleet` has it now.
pub(crate) fn factory(fleet: &Fleet, factory: &fleet::Factory) -> api::Factory {
    api::Factory {
        name: factory.name().clone(),
        aliases: factory.aliases().iter().cloned().collect(),
        repositories: fleet.repositories_of(factory).into_iter().collect(),
        default_repositories: factory
            .default_repositories()
            .iter()
            .map(|named| named.repository().clone())
            .collect(),
        codes: factory.codes().clone(),
        hub: factory.hub().clone(),
        directory: fleet
            .directory()
            .directory_of(factory.name())
            .map(FactoryDir::as_path)
            .map(Path::to_path_buf),
    }
}

pub(crate) fn declare_error(error: fleet::DeclareFactoryError) -> api::DeclareFactoryError {
    match error {
        fleet::DeclareFactoryError::NameTaken { name, factory } => {
            api::DeclareFactoryError::NameTaken { name, factory }
        }
        fleet::DeclareFactoryError::UnknownHub { hub } => {
            api::DeclareFactoryError::UnknownHub { hub }
        }
        fleet::DeclareFactoryError::CodeTaken {
            code,
            repository,
            factory,
        } => api::DeclareFactoryError::CodeTaken {
            code,
            repository: *repository,
            factory,
        },
        fleet::DeclareFactoryError::CodedElsewhere {
            repository,
            code,
            factory,
        } => api::DeclareFactoryError::CodedElsewhere {
            repository: *repository,
            code,
            factory,
        },
        fleet::DeclareFactoryError::DirectoryTaken { directory, factory } => {
            api::DeclareFactoryError::DirectoryTaken {
                directory: directory.as_path().to_path_buf(),
                factory,
            }
        }
        fleet::DeclareFactoryError::DirectoryUnusable { directory, reason } => {
            api::DeclareFactoryError::DirectoryUnusable {
                directory: directory.as_path().to_path_buf(),
                reason,
            }
        }
        fleet::DeclareFactoryError::NotKept { error } => api::DeclareFactoryError::NotKept {
            reason: error.reason,
        },
        fleet::DeclareFactoryError::Invalid {
            error: FactoryError::AliasIsName { .. },
        } => api::DeclareFactoryError::AliasIsName,
    }
}

pub(crate) fn change_error(error: fleet::ChangeFactoryError) -> api::ChangeFactoryError {
    match error {
        fleet::ChangeFactoryError::UnknownFactory { name } => {
            api::ChangeFactoryError::UnknownFactory { name }
        }
        fleet::ChangeFactoryError::NameTaken { name, factory } => {
            api::ChangeFactoryError::NameTaken { name, factory }
        }
        fleet::ChangeFactoryError::CodeTaken {
            code,
            repository,
            factory,
        } => api::ChangeFactoryError::CodeTaken {
            code,
            repository: *repository,
            factory,
        },
        fleet::ChangeFactoryError::CodedElsewhere {
            repository,
            code,
            factory,
        } => api::ChangeFactoryError::CodedElsewhere {
            repository: *repository,
            code,
            factory,
        },
        fleet::ChangeFactoryError::NoCode { repository } => api::ChangeFactoryError::NoCode {
            repository: *repository,
        },
        fleet::ChangeFactoryError::DirectoryTaken { directory, factory } => {
            api::ChangeFactoryError::DirectoryTaken {
                directory: directory.as_path().to_path_buf(),
                factory,
            }
        }
        fleet::ChangeFactoryError::DirectoryUnusable { directory, reason } => {
            api::ChangeFactoryError::DirectoryUnusable {
                directory: directory.as_path().to_path_buf(),
                reason,
            }
        }
        fleet::ChangeFactoryError::NotKept { error } => api::ChangeFactoryError::NotKept {
            reason: error.reason,
        },
        fleet::ChangeFactoryError::Invalid {
            error: FactoryError::AliasIsName { .. },
        } => api::ChangeFactoryError::AliasIsName,
    }
}

pub(crate) fn remove_error(error: fleet::RemoveFactoryError) -> api::RemoveFactoryError {
    match error {
        fleet::RemoveFactoryError::UnknownFactory { name } => {
            api::RemoveFactoryError::UnknownFactory { name }
        }
        fleet::RemoveFactoryError::HasWorkspaces {
            factory,
            workspaces,
        } => api::RemoveFactoryError::HasWorkspaces {
            factory,
            workspaces: workspaces.into_iter().collect(),
        },
        fleet::RemoveFactoryError::WorkspacesNotKnown { factory, error } => {
            api::RemoveFactoryError::WorkspacesNotKnown {
                factory,
                reason: error.reason,
            }
        }
        fleet::RemoveFactoryError::NotKept { error } => api::RemoveFactoryError::NotKept {
            reason: error.reason,
        },
    }
}
