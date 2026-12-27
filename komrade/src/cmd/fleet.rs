//! The fleet's parts, as `komrade daemon` builds them.

use std::path::Path;

use komrade_archive_sqlite::SqliteArchive;
use komrade_daemon::{MachineProjectDirs, MeshPairing, PollingHealth};
use komrade_dirs::KomradeDirs;
use komrade_fleet::{ProjectDir, ProjectDirError};
use komrade_fleet_server::FleetContext;
use komrade_kernel::MachineName;
use komrade_machine::config::DaemonConfig;
use komrade_machine::worktree::expand_path;

/// What the fleet of this daemon is handed: the archive, the directories on this machine's disk, its pairing with
/// others, the health of the daemon, this machine's name, and where new directories of projects go.
pub struct FleetParts {
    archive: SqliteArchive,
    dirs: MachineProjectDirs,
    pairing: MeshPairing,
    health: PollingHealth,
    this_machine: MachineName,
    workspaces_root: ProjectDir,
}

/// What this machine is called when its host name is no name of a machine.
pub const FALLBACK_MACHINE: &str = "machine";

impl FleetParts {
    /// The parts over `archive`, for the machine called `host_name`, with new directories of
    /// projects in the `workspaces_root` of `config`, its `[daemon]`, or in the data directory of `dirs`.
    ///
    /// # Errors
    ///
    /// [`ProjectDirError`] when `workspaces_root` is no absolute path.
    pub fn new(
        archive: SqliteArchive,
        pairing: MeshPairing,
        health: PollingHealth,
        host_name: &str,
        config: &DaemonConfig,
        dirs: &KomradeDirs,
    ) -> Result<Self, ProjectDirError> {
        let workspaces_root = workspaces_root(config, dirs)?;
        let this_machine = MachineName::new(host_name).unwrap_or_else(|error| {
            tracing::warn!(
                host_name,
                %error,
                fallback = FALLBACK_MACHINE,
                "the host name is no machine name: a directory made on this start keeps the fallback for good"
            );
            MachineName::new(FALLBACK_MACHINE).expect("the fallback is a machine name")
        });
        Ok(Self {
            archive,
            dirs: MachineProjectDirs,
            pairing,
            health,
            this_machine,
            workspaces_root,
        })
    }
}

/// Where the directory of a project is made that is declared with none.
fn workspaces_root(
    config: &DaemonConfig,
    dirs: &KomradeDirs,
) -> Result<ProjectDir, ProjectDirError> {
    let path = match &config.workspaces_root {
        // A path that is neither `~/...` nor absolute stays as it is, and is refused.
        Some(root) => expand_path(root, Path::new("")),
        None => dirs.projects(),
    };
    ProjectDir::new(&path.to_string_lossy())
}

impl FleetContext for FleetParts {
    /// The archive context of the daemon, of which the fleet sees its own stores.
    type Stores = SqliteArchive;

    fn stores(&self) -> &SqliteArchive {
        &self.archive
    }

    type Dirs = MachineProjectDirs;

    fn dirs(&self) -> &MachineProjectDirs {
        &self.dirs
    }

    type Pairing = MeshPairing;

    fn pairing(&self) -> &MeshPairing {
        &self.pairing
    }

    type Health = PollingHealth;

    fn health(&self) -> &PollingHealth {
        &self.health
    }

    fn workspaces_root(&self) -> ProjectDir {
        self.workspaces_root.clone()
    }

    fn this_machine(&self) -> MachineName {
        self.this_machine.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_directories_go_where_the_configuration_says_or_in_the_data_directory() {
        let dirs = KomradeDirs::at("/k");
        let rooted = |root: Option<&str>| {
            let config = DaemonConfig {
                workspaces_root: root.map(Into::into),
                ..DaemonConfig::default()
            };
            workspaces_root(&config, &dirs).map(|root| root.to_string())
        };

        assert_eq!(rooted(None), Ok("/k/data/projects".into()));
        assert_eq!(rooted(Some("/srv/work")), Ok("/srv/work".into()));
        assert!(rooted(Some("work")).is_err());
    }
}
