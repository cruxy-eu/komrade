//! The workspaces of `komrade-dev`: some that its archive has kept, and worktrees in memory, four of which nobody
//! adopted and two of which hold build directories. Review seeds the rows of two: `scratch` and `icons` of `gadgets`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_kernel::{BranchName, RemoteUrl, Repository};
use komrade_workspaces::{
    BranchNaming, FoundWorktree, Layout, MemoryCheckouts, Placement, Workspace, WorkspaceDir,
    WorkspaceParts, WorkspaceRepository, WorkspaceTitle, WorktreeKind,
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
    project: &'static str,
    /// Where it is in the directory of its project, which is what its workspace is called too.
    directory: &'static str,
    repository: &'static str,
    branch: &'static str,
    kind: WorktreeKind,
    origin: Origin,
}

const SEEDS: [Seed; 7] = [
    Seed {
        project: "widgets",
        directory: "main",
        repository: "github.com/acme/widgets",
        branch: "main",
        kind: WorktreeKind::Clone,
        origin: Origin::Adopted,
    },
    Seed {
        project: "widgets",
        directory: "auth",
        repository: "github.com/acme/widgets",
        branch: "feat/auth",
        kind: WorktreeKind::Linked,
        origin: Origin::Started("auth"),
    },
    Seed {
        project: "widgets",
        directory: "0.19/remember-me",
        repository: "github.com/acme/widgets",
        branch: "feat/remember-me",
        kind: WorktreeKind::Linked,
        origin: Origin::Adopted,
    },
    Seed {
        project: "widgets",
        directory: "login",
        repository: "github.com/acme/widgets",
        branch: "feat/login",
        kind: WorktreeKind::Linked,
        origin: Origin::Discovered,
    },
    Seed {
        project: "gadgets",
        directory: "main",
        repository: "github.com/acme/gadgets",
        branch: "main",
        kind: WorktreeKind::Clone,
        origin: Origin::Discovered,
    },
    Seed {
        project: "gadgets",
        directory: "scratch",
        repository: "github.com/acme/gadgets",
        branch: "scratch",
        kind: WorktreeKind::Linked,
        origin: Origin::Discovered,
    },
    Seed {
        project: "gadgets",
        directory: "icons",
        repository: "github.com/acme/gadgets",
        branch: "feat/icons",
        kind: WorktreeKind::Linked,
        origin: Origin::Discovered,
    },
];

/// The files that git tracks in each seeded worktree.
const TRACKED: [&str; 6] = [
    ".gitignore",
    "Cargo.toml",
    "README.md",
    "docs/guide.md",
    "src/lib.rs",
    "src/login/session.rs",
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
            path: PathBuf::from(format!("{ROOT}/{}/{}", self.project, self.directory)),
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
        let address = format!("{}/{}", self.project, self.directory);
        let kept = WorkspaceParts {
            metadata: Workspace::with_worktrees(),
            address: address.parse().expect("an address"),
            machine: machine(),
            directory: WorkspaceDir::new(Path::new(self.directory)).expect("a directory"),
            layout: Layout::IsWorktree,
            title: WorkspaceTitle::new(self.branch).expect("a title"),
            prompt,
            placement: Placement::Anywhere,
            parent: None,
            repositories: vec![WorkspaceRepository {
                repository: self.repository(),
                branches: vec![self.branch()],
                base: None,
            }],
            placed_at: None,
            archived_at: None,
            unfinished: None,
        };
        Some(Workspace::from_parts(kept).expect("a workspace"))
    }
}

/// The workspaces that the archive of `komrade-dev` has kept.
pub fn kept() -> impl Iterator<Item = Workspace> {
    SEEDS.iter().filter_map(Seed::workspace)
}

/// The parts of the workspaces in `komrade-dev`: its archive in memory, and its worktrees, none of which is on disk.
pub struct DevWorkspaces {
    archive: DevArchive,
    checkouts: Arc<MemoryCheckouts>,
}

impl DevWorkspaces {
    pub fn seeded(archive: DevArchive) -> Self {
        let checkouts = MemoryCheckouts::holding(SEEDS.iter().map(Seed::worktree));
        for (seed, bytes) in SEEDS.iter().zip([7_516_192_768, 1_288_490_189]) {
            checkouts.build_in(seed.worktree().path, bytes);
        }
        for seed in &SEEDS {
            checkouts.track(seed.worktree().path, TRACKED.map(PathBuf::from));
        }
        Self {
            archive,
            checkouts: Arc::new(checkouts),
        }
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
    fn every_seed_is_in_the_directory_of_a_seeded_project() {
        let directory = fleet::directory();

        for seed in &SEEDS {
            let project = seed.project.parse().unwrap();
            let of_the_project = directory.directory_of(&project).unwrap();
            assert!(seed.worktree().path.starts_with(of_the_project.as_path()));
        }
        assert_eq!(kept().count(), 3);
    }
}
