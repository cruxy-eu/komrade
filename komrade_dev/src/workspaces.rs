//! The workspaces of `komrade-dev`: some that its archive has kept, and worktrees in memory, two of which nobody
//! adopted and two of which hold build directories.

use std::path::{Path, PathBuf};

use komrade_kernel::{BranchName, RemoteUrl, Repository};
use komrade_workspaces::{
    BranchNaming, FoundWorktree, MemoryCheckouts, Placement, Workspace, WorkspaceDir,
    WorkspaceRepository, WorktreeKind,
};
use komrade_workspaces_server::WorkspacesContext;

use crate::archive::DevArchive;
use crate::fleet::{ROOT, machine};

/// How a seeded worktree came to be.
enum Origin {
    /// Nobody adopted it.
    Discovered,
    Adopted,
    /// It was started with this prompt.
    Started(&'static str),
}

struct Seed {
    factory: &'static str,
    /// Where it is in the directory of its factory, which is what its workspace is called too.
    directory: &'static str,
    repository: &'static str,
    branch: &'static str,
    kind: WorktreeKind,
    origin: Origin,
}

const SEEDS: [Seed; 5] = [
    Seed {
        factory: "widgets",
        directory: "main",
        repository: "github.com/acme/widgets",
        branch: "main",
        kind: WorktreeKind::Clone,
        origin: Origin::Adopted,
    },
    Seed {
        factory: "widgets",
        directory: "auth",
        repository: "github.com/acme/widgets",
        branch: "feat/auth",
        kind: WorktreeKind::Linked,
        origin: Origin::Started("auth"),
    },
    Seed {
        factory: "widgets",
        directory: "0.19/remember-me",
        repository: "github.com/acme/widgets",
        branch: "feat/remember-me",
        kind: WorktreeKind::Linked,
        origin: Origin::Adopted,
    },
    Seed {
        factory: "widgets",
        directory: "login",
        repository: "github.com/acme/widgets",
        branch: "feat/login",
        kind: WorktreeKind::Linked,
        origin: Origin::Discovered,
    },
    Seed {
        factory: "gadgets",
        directory: "main",
        repository: "github.com/acme/gadgets",
        branch: "main",
        kind: WorktreeKind::Clone,
        origin: Origin::Discovered,
    },
];

impl Seed {
    fn repository(&self) -> Repository {
        self.repository.parse().expect("a repository")
    }

    fn branch(&self) -> BranchName {
        BranchName::new(self.branch).expect("a branch name")
    }

    fn worktree(&self) -> FoundWorktree {
        FoundWorktree {
            path: PathBuf::from(format!("{ROOT}/{}/{}", self.factory, self.directory)),
            origin: Some(RemoteUrl::ssh(&self.repository())),
            branch: Some(self.branch()),
            kind: self.kind,
        }
    }

    /// Its workspace, when it is one.
    fn workspace(&self) -> Option<Workspace> {
        let prompt = match self.origin {
            Origin::Discovered => return None,
            Origin::Adopted => None,
            Origin::Started(prompt) => Some(prompt.to_owned()),
        };
        let address = format!("{}/{}", self.factory, self.directory);
        Some(Workspace {
            metadata: Workspace::with_worktrees(),
            address: address.parse().expect("an address"),
            machine: machine(),
            directory: WorkspaceDir::new(Path::new(self.directory)).expect("a directory"),
            title: self.branch.to_owned(),
            prompt,
            placement: Placement::Anywhere,
            parent: None,
            first_session: None,
            repositories: vec![WorkspaceRepository {
                repository: self.repository(),
                branches: vec![self.branch()],
                base: None,
            }],
            archived_at: None,
            unfinished: None,
        })
    }
}

/// The workspaces that the archive of `komrade-dev` has kept.
pub fn kept() -> impl Iterator<Item = Workspace> {
    SEEDS.iter().filter_map(Seed::workspace)
}

/// The parts of the workspaces in `komrade-dev`: its archive in memory, and its worktrees, none of which is on disk.
pub struct DevWorkspaces {
    archive: DevArchive,
    checkouts: MemoryCheckouts,
}

impl DevWorkspaces {
    pub fn seeded(archive: DevArchive) -> Self {
        let checkouts = MemoryCheckouts::holding(SEEDS.iter().map(Seed::worktree));
        for (seed, bytes) in SEEDS.iter().zip([7_516_192_768, 1_288_490_189]) {
            checkouts.build_in(seed.worktree().path, bytes);
        }
        Self { archive, checkouts }
    }
}

impl WorkspacesContext for DevWorkspaces {
    type Stores = DevArchive;
    type Checkouts = MemoryCheckouts;

    fn stores(&self) -> &DevArchive {
        &self.archive
    }

    fn checkouts(&self) -> &MemoryCheckouts {
        &self.checkouts
    }

    fn branch_naming(&self) -> BranchNaming {
        BranchNaming::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet;

    #[test]
    fn every_seed_is_in_the_directory_of_a_seeded_factory() {
        let directory = fleet::directory();

        for seed in &SEEDS {
            let factory = seed.factory.parse().unwrap();
            let of_the_factory = directory.directory_of(&factory).unwrap();
            assert!(seed.worktree().path.starts_with(of_the_factory.as_path()));
        }
        assert_eq!(kept().count(), 3);
    }
}
