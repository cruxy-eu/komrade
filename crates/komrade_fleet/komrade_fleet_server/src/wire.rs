//! The fleet as it travels: each type of `komrade_fleet` that the feature shows, as the wire's.

use komrade_fleet::{
    self as fleet, FactoryChange, FactoryError, FleetDirectory, FleetEvent, Request,
};
use komrade_fleet_api::{
    self as api, ChangeFactory, DeclareFactory, Directory, DirectoryChange, FleetOperation,
    RemoveFactory,
};

/// The request that an operation is.
pub(crate) fn request(operation: FleetOperation) -> Request {
    match operation {
        FleetOperation::DeclareFactory(DeclareFactory {
            name,
            aliases,
            repositories,
            hub,
        }) => Request::DeclareFactory {
            name,
            aliases: aliases.into_iter().collect(),
            repositories: repositories.into_iter().collect(),
            hub,
        },
        FleetOperation::ChangeFactory(ChangeFactory {
            factory,
            aliases,
            repositories,
        }) => Request::ChangeFactory {
            factory,
            change: FactoryChange {
                aliases: aliases.map(|aliases| aliases.into_iter().collect()),
                repositories: repositories.map(|repositories| repositories.into_iter().collect()),
            },
        },
        FleetOperation::RemoveFactory(RemoveFactory { factory }) => {
            Request::RemoveFactory { factory }
        }
    }
}

pub(crate) fn directory(directory: &FleetDirectory) -> Directory {
    Directory {
        this_machine: directory.this_machine().clone(),
        machines: directory
            .machines()
            .map(|machine| api::Machine {
                name: machine.name().clone(),
            })
            .collect(),
        factories: directory.factories().map(factory).collect(),
    }
}

pub(crate) fn factory(factory: &fleet::Factory) -> api::Factory {
    api::Factory {
        name: factory.name().clone(),
        aliases: factory.aliases().iter().cloned().collect(),
        repositories: factory.repositories().iter().cloned().collect(),
        hub: factory.hub().clone(),
    }
}

/// The change of the live state that an event is.
pub(crate) fn change(event: &FleetEvent) -> DirectoryChange {
    match event {
        FleetEvent::FactoryDeclared { factory: declared }
        | FleetEvent::FactoryChanged { factory: declared } => DirectoryChange::FactoryChanged {
            factory: factory(declared),
        },
        FleetEvent::FactoryRemoved { name } => {
            DirectoryChange::FactoryRemoved { name: name.clone() }
        }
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
        fleet::DeclareFactoryError::Invalid {
            error: FactoryError::NoRepository { .. },
        } => api::DeclareFactoryError::NoRepository,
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
        fleet::ChangeFactoryError::Invalid {
            error: FactoryError::NoRepository { .. },
        } => api::ChangeFactoryError::NoRepository,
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
    }
}
