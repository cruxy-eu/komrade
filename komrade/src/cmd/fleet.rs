//! The fleet's parts, as `komrade daemon` builds them.

use std::path::Path;

use komrade_archive_sqlite::SqliteArchive;
use komrade_daemon::{MachineProjectDirs, MeshPairing, PollingHealth};
use komrade_dirs::KomradeDirs;
use komrade_fleet::{ProjectDir, ProjectDirError};
use komrade_fleet_server::FleetContext;
use komrade_kernel::{KomradeName, MachineName};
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
    me: KomradeName,
    workspaces_root: ProjectDir,
}

/// What this machine is called when its host name is no name of a machine.
pub const FALLBACK_MACHINE: &str = "machine";

/// What I am called when my login name is no name.
const FALLBACK_ME: &str = "me";

impl FleetParts {
    /// The parts over `archive`, for the machine called `host_name` and the user whose login name is `login`, with new
    /// directories of projects in the `workspaces_root` of `config`, its `[daemon]`, or in the data directory of `dirs`.
    ///
    /// # Errors
    ///
    /// [`ProjectDirError`] when `workspaces_root` is no absolute path.
    pub fn new(
        archive: SqliteArchive,
        pairing: MeshPairing,
        health: PollingHealth,
        host_name: &str,
        login: Option<&str>,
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
            me: my_name(login),
            workspaces_root,
        })
    }
}

/// What I am called in a fleet directory that has no name for me yet: my login name, in lowercase and with a `-` for
/// each character that a name cannot have.
fn my_name(login: Option<&str>) -> KomradeName {
    let written: String = login
        .unwrap_or_default()
        .chars()
        .map(|it| match it.to_ascii_lowercase() {
            it @ ('a'..='z' | '0'..='9') => it,
            _ => '-',
        })
        .collect();
    KomradeName::new(&written).unwrap_or_else(|error| {
        tracing::warn!(
            %error,
            fallback = FALLBACK_ME,
            "the login name is no name for me: a directory that has none yet keeps the fallback for good"
        );
        KomradeName::new(FALLBACK_ME).expect("the fallback is a name")
    })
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

    fn me(&self) -> KomradeName {
        self.me.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i_am_called_by_my_login_name_made_a_name() {
        let called = |login| my_name(login).as_str().to_owned();

        assert_eq!(called(Some("tom")), "tom");
        assert_eq!(called(Some("Tom.Verelst")), "tom-verelst");
        for none in [None, Some(""), Some("_www"), Some("1000")] {
            assert_eq!(called(none), FALLBACK_ME, "{none:?}");
        }
    }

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
