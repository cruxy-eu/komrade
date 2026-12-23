//! The fleet of `komrade-dev`: one machine, `dev`, and the seeded factories, which its archive has kept.

use std::path::PathBuf;

use komrade_fleet::{
    Factory, FactoryDir, FleetDirectory, FoundClone, MemoryDaemonHealth, MemoryFactoryDirs,
    MemoryPairing, NamedRepositories,
};
use komrade_fleet_server::FleetContext;
use komrade_kernel::{FactoryName, MachineName, Repository};

use crate::archive::DevArchive;

/// The machine of `komrade-dev`.
const MACHINE: &str = "dev";

/// Where the directories of its factories are, in memory: nothing of them is on disk.
pub const ROOT: &str = "/dev/null";

/// The seeded factories: each name, its aliases, and the repository of the one clone in its directory.
const FACTORIES: [(&str, &[&str], &str); 2] = [
    ("widgets", &["w"], "github.com/acme/widgets"),
    ("gadgets", &[], "github.com/acme/gadgets"),
];

/// The fleet's parts in `komrade-dev`: its archive in memory, and the clones in the directories of its factories.
/// Its daemon is local, so it pairs with no machine, and its health is what it is told to poll, which it does not.
pub struct DevFleet {
    archive: DevArchive,
    dirs: MemoryFactoryDirs,
    pairing: MemoryPairing,
    health: MemoryDaemonHealth,
}

pub fn machine() -> MachineName {
    MachineName::new(MACHINE).expect("a machine name")
}

/// The fleet directory that the archive of `komrade-dev` has kept: its machine, with the seeded factories.
pub fn directory() -> FleetDirectory {
    let name = |text: &str| FactoryName::new(text).expect("a factory name");
    let mut directory = FleetDirectory::new(machine());
    for (called, aliases, _) in FACTORIES {
        let factory = Factory::new(
            name(called),
            aliases.iter().copied().map(name).collect(),
            NamedRepositories::default(),
            machine(),
        )
        .expect("a factory");
        let at = FactoryDir::new(&format!("{ROOT}/{called}")).expect("a directory");
        directory
            .declare(factory, Some(at))
            .expect("the seeded factories share no name and no directory");
    }
    directory
}

impl DevFleet {
    pub fn seeded(archive: DevArchive) -> Self {
        let clones = FACTORIES.iter().map(|(name, _, repository)| FoundClone {
            path: PathBuf::from(format!("{ROOT}/{name}/main")),
            repository: repository.parse::<Repository>().expect("a repository"),
        });
        Self {
            archive,
            dirs: MemoryFactoryDirs::holding(clones),
            pairing: MemoryPairing::default(),
            health: MemoryDaemonHealth::default(),
        }
    }
}

impl FleetContext for DevFleet {
    type Stores = DevArchive;
    type Dirs = MemoryFactoryDirs;

    fn stores(&self) -> &DevArchive {
        &self.archive
    }

    fn dirs(&self) -> &MemoryFactoryDirs {
        &self.dirs
    }

    type Pairing = MemoryPairing;

    fn pairing(&self) -> &MemoryPairing {
        &self.pairing
    }

    type Health = MemoryDaemonHealth;

    fn health(&self) -> &MemoryDaemonHealth {
        &self.health
    }

    fn workspaces_root(&self) -> FactoryDir {
        FactoryDir::new(ROOT).expect("a directory")
    }

    fn this_machine(&self) -> MachineName {
        machine()
    }
}
