//! The fleet as it travels: each type of `komrade_fleet` that the feature shows, as the wire's.

use std::path::{Path, PathBuf};

use komrade_control_server::Reply;
use komrade_fleet::{
    self as fleet, Fleet, MeshState, ProjectChange, ProjectDir, ProjectError, Request,
};
use komrade_fleet_api::{
    self as api, AddMachine, ChangePolling, ChangeProject, DeclareProject, Directory,
    FleetOperation, ListMachines, PairMachine, RemoveMachine, RemoveProject,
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
        FleetOperation::DeclareProject(DeclareProject {
            name,
            aliases,
            repositories,
            default_repositories,
            codes,
            hub,
            directory,
        }) => Request::DeclareProject {
            name,
            aliases: aliases.into_iter().collect(),
            repositories: repositories.into_iter().collect(),
            default_repositories: default_repositories.into_iter().collect(),
            codes,
            hub,
            directory: project_dir(directory).map_err(|(directory, reason)| {
                Reply::of::<DeclareProject>(Err(api::DeclareProjectError::DirectoryUnusable {
                    directory,
                    reason,
                }))
            })?,
        },
        FleetOperation::ChangeProject(ChangeProject {
            project,
            aliases,
            repositories,
            default_repositories,
            codes,
            directory,
        }) => Request::ChangeProject {
            project,
            change: ProjectChange {
                aliases: aliases.map(|aliases| aliases.into_iter().collect()),
                repositories: repositories.map(|repositories| repositories.into_iter().collect()),
                default_repositories: default_repositories
                    .map(|repositories| repositories.into_iter().collect()),
                codes,
                directory: project_dir(directory).map_err(|(directory, reason)| {
                    Reply::of::<ChangeProject>(Err(api::ChangeProjectError::DirectoryUnusable {
                        directory,
                        reason,
                    }))
                })?,
            },
        },
        FleetOperation::RemoveProject(RemoveProject { project }) => {
            Request::RemoveProject { project }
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
fn project_dir(path: Option<PathBuf>) -> Result<Option<ProjectDir>, (PathBuf, String)> {
    let Some(path) = path else {
        return Ok(None);
    };
    match ProjectDir::new(&path.to_string_lossy()) {
        Ok(directory) => Ok(Some(directory)),
        Err(error) => Err((path, error.to_string())),
    }
}

/// The live state: the directory of `fleet`, each project with the repositories of the clones found for it, and how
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
        projects: directory
            .projects()
            .map(|declared| project(fleet, declared))
            .collect(),
        mesh: self::mesh(mesh),
    }
}

/// `project` as `fleet` has it now.
pub(crate) fn project(fleet: &Fleet, project: &fleet::Project) -> api::Project {
    api::Project {
        name: project.name().clone(),
        aliases: project.aliases().iter().cloned().collect(),
        repositories: fleet.repositories_of(project).into_iter().collect(),
        default_repositories: project
            .default_repositories()
            .iter()
            .map(|named| named.repository().clone())
            .collect(),
        codes: project.codes().clone(),
        hub: project.hub().clone(),
        directory: fleet
            .directory()
            .directory_of(project.name())
            .map(ProjectDir::as_path)
            .map(Path::to_path_buf),
    }
}

pub(crate) fn declare_error(error: fleet::DeclareProjectError) -> api::DeclareProjectError {
    match error {
        fleet::DeclareProjectError::NameTaken { name, project } => {
            api::DeclareProjectError::NameTaken { name, project }
        }
        fleet::DeclareProjectError::UnknownHub { hub } => {
            api::DeclareProjectError::UnknownHub { hub }
        }
        fleet::DeclareProjectError::CodeTaken {
            code,
            repository,
            project,
        } => api::DeclareProjectError::CodeTaken {
            code,
            repository: *repository,
            project,
        },
        fleet::DeclareProjectError::CodedElsewhere {
            repository,
            code,
            project,
        } => api::DeclareProjectError::CodedElsewhere {
            repository: *repository,
            code,
            project,
        },
        fleet::DeclareProjectError::DirectoryTaken { directory, project } => {
            api::DeclareProjectError::DirectoryTaken {
                directory: directory.as_path().to_path_buf(),
                project,
            }
        }
        fleet::DeclareProjectError::DirectoryUnusable { directory, reason } => {
            api::DeclareProjectError::DirectoryUnusable {
                directory: directory.as_path().to_path_buf(),
                reason,
            }
        }
        fleet::DeclareProjectError::NotKept { error } => api::DeclareProjectError::NotKept {
            reason: error.reason,
        },
        fleet::DeclareProjectError::Invalid {
            error: ProjectError::AliasIsName { .. },
        } => api::DeclareProjectError::AliasIsName,
    }
}

pub(crate) fn change_error(error: fleet::ChangeProjectError) -> api::ChangeProjectError {
    match error {
        fleet::ChangeProjectError::UnknownProject { name } => {
            api::ChangeProjectError::UnknownProject { name }
        }
        fleet::ChangeProjectError::NameTaken { name, project } => {
            api::ChangeProjectError::NameTaken { name, project }
        }
        fleet::ChangeProjectError::CodeTaken {
            code,
            repository,
            project,
        } => api::ChangeProjectError::CodeTaken {
            code,
            repository: *repository,
            project,
        },
        fleet::ChangeProjectError::CodedElsewhere {
            repository,
            code,
            project,
        } => api::ChangeProjectError::CodedElsewhere {
            repository: *repository,
            code,
            project,
        },
        fleet::ChangeProjectError::NoCode { repository } => api::ChangeProjectError::NoCode {
            repository: *repository,
        },
        fleet::ChangeProjectError::DirectoryTaken { directory, project } => {
            api::ChangeProjectError::DirectoryTaken {
                directory: directory.as_path().to_path_buf(),
                project,
            }
        }
        fleet::ChangeProjectError::DirectoryUnusable { directory, reason } => {
            api::ChangeProjectError::DirectoryUnusable {
                directory: directory.as_path().to_path_buf(),
                reason,
            }
        }
        fleet::ChangeProjectError::NotKept { error } => api::ChangeProjectError::NotKept {
            reason: error.reason,
        },
        fleet::ChangeProjectError::Invalid {
            error: ProjectError::AliasIsName { .. },
        } => api::ChangeProjectError::AliasIsName,
    }
}

pub(crate) fn remove_error(error: fleet::RemoveProjectError) -> api::RemoveProjectError {
    match error {
        fleet::RemoveProjectError::UnknownProject { name } => {
            api::RemoveProjectError::UnknownProject { name }
        }
        fleet::RemoveProjectError::HasWorkspaces {
            project,
            workspaces,
        } => api::RemoveProjectError::HasWorkspaces {
            project,
            workspaces: workspaces.into_iter().collect(),
        },
        fleet::RemoveProjectError::WorkspacesNotKnown { project, error } => {
            api::RemoveProjectError::WorkspacesNotKnown {
                project,
                reason: error.reason,
            }
        }
        fleet::RemoveProjectError::NotKept { error } => api::RemoveProjectError::NotKept {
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
