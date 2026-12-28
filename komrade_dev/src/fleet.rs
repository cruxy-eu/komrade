//! The fleet of `komrade-dev`: one machine, `dev`, and a factory with the seeded projects, which its archive has kept.

use std::collections::BTreeSet;
use std::path::PathBuf;

use komrade_fleet::{
    Factory, FleetDirectory, FoundClone, MemoryDaemonHealth, MemoryPairing, MemoryProjectDirs,
    NamedRepositories, Project, ProjectDir,
};
use komrade_fleet_server::FleetContext;
use komrade_kernel::{FactoryName, KomradeName, MachineName, ProjectName, Repository};

use crate::archive::DevArchive;

/// The machine of `komrade-dev`.
const MACHINE: &str = "dev";

/// Where the directories of its projects are, in memory: nothing of them is on disk.
pub const ROOT: &str = "/dev/null";

/// The factory of the seeded projects.
const FACTORY: &str = "acme";

/// The seeded projects: each name, its aliases, and the repository of the one clone in its directory.
const PROJECTS: [(&str, &[&str], &str); 2] = [
    ("widgets", &["w"], "github.com/acme/widgets"),
    ("gadgets", &[], "github.com/acme/gadgets"),
];

/// The fleet's parts in `komrade-dev`: its archive in memory, and the clones in the directories of its projects.
/// Its daemon is local, so it pairs with no machine, and its health is what it is told to poll, which it does not.
pub struct DevFleet {
    archive: DevArchive,
    dirs: MemoryProjectDirs,
    pairing: MemoryPairing,
    health: MemoryDaemonHealth,
}

pub fn machine() -> MachineName {
    MachineName::new(MACHINE).expect("a machine name")
}

/// What I am called there.
fn me() -> KomradeName {
    KomradeName::new("dev").expect("a name")
}

/// The fleet directory that the archive of `komrade-dev` has kept: its machine, and its factory with the seeded
/// projects.
pub fn directory() -> FleetDirectory {
    let name = |text: &str| ProjectName::new(text).expect("a project name");
    let factory = FactoryName::new(FACTORY).expect("a factory name");
    let mut directory = FleetDirectory::new(machine()).with_me(me());
    directory
        .declare_factory(
            Factory::new(factory.clone(), BTreeSet::new(), machine()).expect("a factory"),
        )
        .expect("it is the only one");
    for (called, aliases, _) in PROJECTS {
        let project = Project::new(
            name(called),
            aliases.iter().copied().map(name).collect(),
            NamedRepositories::default(),
            factory.clone(),
        )
        .expect("a project");
        let at = ProjectDir::new(&format!("{ROOT}/{called}")).expect("a directory");
        directory
            .declare(project, Some(at))
            .expect("the seeded projects share no name and no directory");
    }
    directory
}

impl DevFleet {
    pub fn seeded(archive: DevArchive) -> Self {
        let clones = PROJECTS.iter().map(|(name, _, repository)| FoundClone {
            path: PathBuf::from(format!("{ROOT}/{name}/main")),
            repository: repository.parse::<Repository>().expect("a repository"),
        });
        Self {
            archive,
            dirs: MemoryProjectDirs::holding(clones),
            pairing: MemoryPairing::default(),
            health: MemoryDaemonHealth::default(),
        }
    }
}

impl FleetContext for DevFleet {
    type Stores = DevArchive;
    type Dirs = MemoryProjectDirs;

    fn stores(&self) -> &DevArchive {
        &self.archive
    }

    fn dirs(&self) -> &MemoryProjectDirs {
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

    fn workspaces_root(&self) -> ProjectDir {
        ProjectDir::new(ROOT).expect("a directory")
    }

    fn this_machine(&self) -> MachineName {
        machine()
    }

    fn me(&self) -> KomradeName {
        me()
    }
}
