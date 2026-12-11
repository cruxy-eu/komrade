//! The fleet's parts, as `komrade daemon` builds them.

use komrade_archive_sqlite::SqliteArchive;
use komrade_fleet::ProjectFound;
use komrade_fleet_server::FleetContext;
use komrade_kernel::MachineName;
use komrade_machine::Config;

/// What the fleet of this daemon is handed: the archive, this machine's name, and the configuration whose
/// `[projects]` become factories on the daemon's first start.
pub struct FleetParts {
    archive: SqliteArchive,
    this_machine: MachineName,
    config: Config,
}

/// What this machine is called when its host name is no name of a machine.
pub const FALLBACK_MACHINE: &str = "machine";

impl FleetParts {
    /// The parts over `archive`, for the machine called `host_name`, with the projects of `config`.
    pub fn new(archive: SqliteArchive, host_name: &str, config: Config) -> Self {
        let this_machine = MachineName::new(host_name).unwrap_or_else(|error| {
            tracing::warn!(
                host_name,
                %error,
                fallback = FALLBACK_MACHINE,
                "the host name is no machine name: a directory made on this start keeps the fallback for good"
            );
            MachineName::new(FALLBACK_MACHINE).expect("the fallback is a machine name")
        });
        Self {
            archive,
            this_machine,
            config,
        }
    }
}

impl FleetContext for FleetParts {
    /// The archive context of the daemon, of which the fleet sees its own stores.
    type Stores = SqliteArchive;

    fn stores(&self) -> &SqliteArchive {
        &self.archive
    }

    fn this_machine(&self) -> MachineName {
        self.this_machine.clone()
    }

    /// The projects of `[projects]`, searched on the blocking pool: it reads the directories and the clones.
    async fn projects(&self) -> Vec<ProjectFound> {
        let config = self.config.clone();
        tokio::task::spawn_blocking(move || komrade_daemon::projects_found(&config))
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, "the projects of the configuration could not be searched");
                Vec::new()
            })
    }
}
