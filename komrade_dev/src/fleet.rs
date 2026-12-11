//! The fleet of `komrade-dev`: one machine, `dev`, and the seeded projects, which become its factories as it starts.

use std::path::PathBuf;

use komrade_fleet::{FoundClone, ProjectFound};
use komrade_fleet_server::FleetContext;
use komrade_kernel::{MachineName, Repository};

use crate::archive::DevArchive;

/// The machine of `komrade-dev`.
const MACHINE: &str = "dev";

/// The seeded projects: each name, its aliases, and the repository of its one clone, which is nowhere on disk.
const PROJECTS: [(&str, &[&str], &str); 2] = [
    ("widgets", &["w"], "github.com/acme/widgets"),
    ("gadgets", &[], "github.com/acme/gadgets"),
];

/// The fleet's parts in `komrade-dev`: its archive in memory, which keeps no directory when it starts, so the
/// seeded projects become factories, as on a daemon's first start.
pub struct DevFleet {
    archive: DevArchive,
}

impl DevFleet {
    pub fn seeded(archive: DevArchive) -> Self {
        Self { archive }
    }
}

impl FleetContext for DevFleet {
    type Stores = DevArchive;

    fn stores(&self) -> &DevArchive {
        &self.archive
    }

    fn this_machine(&self) -> MachineName {
        MachineName::new(MACHINE).expect("a machine name")
    }

    async fn projects(&self) -> Vec<ProjectFound> {
        PROJECTS
            .iter()
            .map(|(name, aliases, repository)| ProjectFound {
                name: (*name).to_owned(),
                aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
                repository: None,
                clones: vec![FoundClone {
                    path: PathBuf::from(format!("/dev/null/{name}")),
                    repository: repository.parse::<Repository>().expect("a repository"),
                }],
            })
            .collect()
    }
}
