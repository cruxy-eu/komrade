//! The fleet of `komrade-dev`: one machine, `dev`, and the seeded projects, which become its factories as it starts.

use std::path::PathBuf;

use komrade_fleet::{FactoryDir, FoundClone, MemoryFactoryDirs, ProjectFound};
use komrade_fleet_server::FleetContext;
use komrade_kernel::{MachineName, Repository};

use crate::archive::DevArchive;

/// The machine of `komrade-dev`.
const MACHINE: &str = "dev";

/// Where the directories of its factories are, in memory: nothing of them is on disk.
const ROOT: &str = "/dev/null";

/// The seeded projects: each name, its aliases, and the repository of the one clone in its directory.
const PROJECTS: [(&str, &[&str], &str); 2] = [
    ("widgets", &["w"], "github.com/acme/widgets"),
    ("gadgets", &[], "github.com/acme/gadgets"),
];

/// The fleet's parts in `komrade-dev`: its archive in memory, which keeps no directory when it starts, so the
/// seeded projects become factories, as on a daemon's first start.
pub struct DevFleet {
    archive: DevArchive,
    dirs: MemoryFactoryDirs,
}

/// The directory of the factory `name`.
fn directory(name: &str) -> FactoryDir {
    FactoryDir::new(&format!("{ROOT}/{name}")).expect("a directory")
}

impl DevFleet {
    pub fn seeded(archive: DevArchive) -> Self {
        let clones = PROJECTS.iter().map(|(name, _, repository)| FoundClone {
            path: PathBuf::from(format!("{ROOT}/{name}/main")),
            repository: repository.parse::<Repository>().expect("a repository"),
        });
        Self {
            archive,
            dirs: MemoryFactoryDirs::holding(clones),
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

    fn workspaces_root(&self) -> FactoryDir {
        FactoryDir::new(ROOT).expect("a directory")
    }

    fn this_machine(&self) -> MachineName {
        MachineName::new(MACHINE).expect("a machine name")
    }

    async fn projects(&self) -> Vec<ProjectFound> {
        PROJECTS
            .iter()
            .map(|(name, aliases, _)| ProjectFound {
                name: (*name).to_owned(),
                aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
                repository: None,
                directories: vec![directory(name)],
            })
            .collect()
    }
}
