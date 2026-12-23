//! The fleet as it travels: each type of `komrade_fleet` that the feature shows, as the wire's.

use std::path::{Path, PathBuf};

use komrade_control_server::Reply;
use komrade_fleet::{
    self as fleet, FactoryChange, FactoryDir, FactoryError, Fleet, MeshState, Request,
};
use komrade_fleet_api::{
    self as api, AddMachine, ChangeFactory, ChangePolling, DeclareFactory, Directory,
    FleetOperation, ListMachines, PairMachine, RemoveFactory, RemoveMachine,
};
use komrade_kernel::MachineName;

/// Whom an operation is for.
pub(crate) enum Asked {
    /// The fleet directory, which takes one request at a time.
    Directory(Request),
    /// The machine of the daemon, or the daemon.
    Host(HostRequest),
}

/// What is asked of the machine of the daemon, or of the daemon.
pub(crate) enum HostRequest {
    Pair,
    Add {
        name: MachineName,
        ticket: fleet::PairingTicket,
    },
    List,
    Remove {
        name: MachineName,
    },
    ChangePolling(fleet::PollingChange),
}

/// The request that an operation is, or the reply that refuses one whose directory is none.
pub(crate) fn asked(operation: FleetOperation) -> Result<Asked, Reply> {
    Ok(Asked::Directory(match operation {
        FleetOperation::PairMachine(PairMachine {}) => return Ok(Asked::Host(HostRequest::Pair)),
        FleetOperation::AddMachine(AddMachine { name, ticket }) => {
            return Ok(Asked::Host(HostRequest::Add {
                name,
                ticket: fleet::PairingTicket::new(ticket.as_str()),
            }));
        }
        FleetOperation::ListMachines(ListMachines {}) => return Ok(Asked::Host(HostRequest::List)),
        FleetOperation::RemoveMachine(RemoveMachine { name }) => {
            return Ok(Asked::Host(HostRequest::Remove { name }));
        }
        FleetOperation::ChangePolling(ChangePolling { change }) => {
            return Ok(Asked::Host(HostRequest::ChangePolling(polling_change(
                change,
            ))));
        }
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
    }))
}

fn polling_change(change: api::PollingChange) -> fleet::PollingChange {
    match change {
        api::PollingChange::Start => fleet::PollingChange::Start,
        api::PollingChange::Stop => fleet::PollingChange::Stop,
        api::PollingChange::EnableGithub => fleet::PollingChange::EnableGithub,
        api::PollingChange::DisableGithub => fleet::PollingChange::DisableGithub,
    }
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

/// The live state: the directory of `fleet`, each factory with the repositories of the clones found for it, and how
/// this machine stands on the mesh.
pub(crate) fn directory(fleet: &Fleet, mesh: &MeshState) -> Directory {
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
        mesh: Some(self::mesh(mesh)),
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

fn mesh(mesh: &MeshState) -> api::Mesh {
    match mesh.clone() {
        MeshState::Joined { id, machines } => api::Mesh::Joined {
            id,
            machines: machines.into_iter().map(paired_machine).collect(),
        },
        MeshState::Off(fleet::OffMesh::Local) => api::Mesh::Local,
        MeshState::Off(fleet::OffMesh::Joining) => api::Mesh::Joining,
        MeshState::Off(fleet::OffMesh::NotJoined { reason }) => api::Mesh::NotJoined { reason },
    }
}

fn off_mesh(error: fleet::OffMesh) -> api::OffMesh {
    match error {
        fleet::OffMesh::Local => api::OffMesh::Local,
        fleet::OffMesh::Joining => api::OffMesh::Joining,
        fleet::OffMesh::NotJoined { reason } => api::OffMesh::NotJoined { reason },
    }
}

pub(crate) fn paired_machine(machine: fleet::PairedMachine) -> api::PairedMachine {
    let fleet::PairedMachine {
        name,
        id,
        outbound,
        inbound,
    } = machine;
    api::PairedMachine {
        name,
        id,
        outbound,
        inbound,
    }
}

pub(crate) fn listed_machine(
    (machine, reach): (fleet::PairedMachine, fleet::Reach),
) -> api::ListedMachine {
    api::ListedMachine {
        machine: paired_machine(machine),
        reach: match reach {
            fleet::Reach::Answers => api::Reach::Answers,
            fleet::Reach::Silent => api::Reach::Silent,
            fleet::Reach::NotAsked => api::Reach::NotAsked,
        },
    }
}

pub(crate) fn invitation(invitation: fleet::Invitation) -> api::Invitation {
    api::Invitation {
        ticket: api::PairingTicket::new(invitation.ticket.as_str()),
        expires_in_secs: invitation.lasts.as_secs(),
    }
}

pub(crate) fn health(health: fleet::Health) -> api::Health {
    api::Health {
        activity: match health.activity {
            fleet::Activity::Active => api::Activity::Active,
            fleet::Activity::Idle => api::Activity::Idle,
        },
        github_polling: health.github_polling,
    }
}

pub(crate) fn pair_error(error: fleet::PairMachineError) -> api::PairMachineError {
    match error {
        fleet::PairMachineError::OffMesh { error } => api::PairMachineError::OffMesh {
            error: off_mesh(error),
        },
        fleet::PairMachineError::RelaySilent => api::PairMachineError::RelaySilent,
    }
}

pub(crate) fn add_error(error: fleet::AddMachineError) -> api::AddMachineError {
    match error {
        fleet::AddMachineError::OffMesh { error } => api::AddMachineError::OffMesh {
            error: off_mesh(error),
        },
        fleet::AddMachineError::NotATicket => api::AddMachineError::NotATicket,
        fleet::AddMachineError::OwnTicket => api::AddMachineError::OwnTicket,
        fleet::AddMachineError::NameTaken { name } => api::AddMachineError::NameTaken { name },
        fleet::AddMachineError::Unreachable => api::AddMachineError::Unreachable,
        fleet::AddMachineError::Refused { reason } => api::AddMachineError::Refused { reason },
        fleet::AddMachineError::NotKept { reason } => api::AddMachineError::NotKept { reason },
    }
}

pub(crate) fn list_error(error: fleet::ListMachinesError) -> api::ListMachinesError {
    match error {
        fleet::ListMachinesError::OffMesh { error } => api::ListMachinesError::OffMesh {
            error: off_mesh(error),
        },
        fleet::ListMachinesError::Unreadable { reason } => {
            api::ListMachinesError::Unreadable { reason }
        }
    }
}

pub(crate) fn remove_machine_error(error: fleet::RemoveMachineError) -> api::RemoveMachineError {
    match error {
        fleet::RemoveMachineError::OffMesh { error } => api::RemoveMachineError::OffMesh {
            error: off_mesh(error),
        },
        fleet::RemoveMachineError::UnknownMachine { name } => {
            api::RemoveMachineError::UnknownMachine { name }
        }
        fleet::RemoveMachineError::NotKept { reason } => {
            api::RemoveMachineError::NotKept { reason }
        }
    }
}
