//! The parts of the workspaces, as `komrade daemon` builds them.

use komrade_machine::config::BranchConfig;
use komrade_workspaces::BranchNaming;
use komrade_workspaces_git::GitCheckouts;
use komrade_workspaces_server::WorkspacesContext;

use crate::runtime::Archive;

/// What the workspaces of this daemon are handed: the archive, the worktrees on this machine's disk, and how `[branch]`
/// names a branch.
pub struct WorkspacesParts {
    archive: Archive,
    checkouts: GitCheckouts,
    branch_naming: BranchNaming,
}

impl WorkspacesParts {
    pub fn new(archive: Archive, branch: BranchConfig) -> Self {
        Self {
            archive,
            checkouts: GitCheckouts,
            branch_naming: BranchNaming {
                components: branch.components,
                default_type: branch.default_type,
            },
        }
    }
}

impl WorkspacesContext for WorkspacesParts {
    /// The archive context of the daemon, of which the workspaces see their own stores.
    type Stores = Archive;
    type Checkouts = GitCheckouts;

    fn stores(&self) -> &Archive {
        &self.archive
    }

    fn checkouts(&self) -> &GitCheckouts {
        &self.checkouts
    }

    fn branch_naming(&self) -> BranchNaming {
        self.branch_naming.clone()
    }
}
