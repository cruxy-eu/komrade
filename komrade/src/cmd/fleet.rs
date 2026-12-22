//! The fleet's parts, as `komrade daemon` builds them.

use std::path::Path;

use komrade_archive_sqlite::SqliteArchive;
use komrade_daemon::MachineFactoryDirs;
use komrade_dirs::KomradeDirs;
use komrade_fleet::{FactoryDir, FactoryDirError, ProjectFound};
use komrade_fleet_server::FleetContext;
use komrade_kernel::MachineName;
use komrade_machine::Config;
use komrade_machine::worktree::expand_path;

/// What the fleet of this daemon is handed: the archive, the directories on this machine's disk, this machine's
/// name, where new directories of factories go, and the configuration whose
/// `[projects]` become factories on the daemon's first start.
pub struct FleetParts {
    archive: SqliteArchive,
    dirs: MachineFactoryDirs,
    this_machine: MachineName,
    workspaces_root: FactoryDir,
    config: Config,
}

/// What this machine is called when its host name is no name of a machine.
pub const FALLBACK_MACHINE: &str = "machine";

impl FleetParts {
    /// The parts over `archive`, for the machine called `host_name`, with the projects of `config`, and with new
    /// directories of factories in its `[daemon] workspaces_root`, or in the data directory of `dirs`.
    ///
    /// # Errors
    ///
    /// [`FactoryDirError`] when `workspaces_root` is no absolute path.
    pub fn new(
        archive: SqliteArchive,
        host_name: &str,
        config: Config,
        dirs: &KomradeDirs,
    ) -> Result<Self, FactoryDirError> {
        let workspaces_root = workspaces_root(&config, dirs)?;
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
            dirs: MachineFactoryDirs,
            this_machine,
            workspaces_root,
            config,
        })
    }
}

/// Where the directory of a factory is made that is declared with none.
fn workspaces_root(config: &Config, dirs: &KomradeDirs) -> Result<FactoryDir, FactoryDirError> {
    let path = match &config.daemon.workspaces_root {
        // A path that is neither `~/...` nor absolute stays as it is, and is refused.
        Some(root) => expand_path(root, Path::new("")),
        None => dirs.factories(),
    };
    FactoryDir::new(&path.to_string_lossy())
}

impl FleetContext for FleetParts {
    /// The archive context of the daemon, of which the fleet sees its own stores.
    type Stores = SqliteArchive;

    fn stores(&self) -> &SqliteArchive {
        &self.archive
    }

    type Dirs = MachineFactoryDirs;

    fn dirs(&self) -> &MachineFactoryDirs {
        &self.dirs
    }

    fn workspaces_root(&self) -> FactoryDir {
        self.workspaces_root.clone()
    }

    fn this_machine(&self) -> MachineName {
        self.this_machine.clone()
    }

    /// The projects of `[projects]`, read on the blocking pool: it follows the links in their paths.
    async fn projects(&self) -> Vec<ProjectFound> {
        let config = self.config.clone();
        tokio::task::spawn_blocking(move || komrade_daemon::projects_found(&config))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, "the projects of the configuration could not be read");
                Vec::new()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_directories_go_where_the_configuration_says_or_in_the_data_directory() {
        let dirs = KomradeDirs::at("/k");
        let rooted = |root: Option<&str>| {
            let mut config = Config::default();
            config.daemon.workspaces_root = root.map(Into::into);
            workspaces_root(&config, &dirs).map(|root| root.to_string())
        };

        assert_eq!(rooted(None), Ok("/k/data/factories".into()));
        assert_eq!(rooted(Some("/srv/work")), Ok("/srv/work".into()));
        assert!(rooted(Some("work")).is_err());
    }
}
