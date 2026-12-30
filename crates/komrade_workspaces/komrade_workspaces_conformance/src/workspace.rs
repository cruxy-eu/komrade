//! The one way for a test to come to a workspace that no request made.

use std::path::Path;

use komrade_kernel::{MachineName, WorkspaceAddress};
use komrade_workspaces::{
    Layout, Placement, Workspace, WorkspaceDir, WorkspaceParts, WorkspaceTitle,
};

/// The workspace at `address`, as a store kept it, but for what `but` changes: it is on the machine `laptop`, is the
/// worktree in the directory that is called as its folders and its name are, has that name as its title, and touches no
/// repository.
///
/// # Panics
///
/// When `address` is none of a workspace, or when no workspace can be like that.
pub fn a_workspace(address: &str, but: impl FnOnce(&mut WorkspaceParts)) -> Workspace {
    let (_, below) = address.split_once('/').expect("a project and a name");
    let address: WorkspaceAddress = address
        .parse()
        .unwrap_or_else(|error| panic!("`{address}` is no address of a workspace: {error}"));
    let title = WorkspaceTitle::of_name(&address.name);
    let mut parts = WorkspaceParts {
        metadata: Workspace::with_worktrees(),
        address,
        placed_at: None,
        machine: MachineName::new("laptop").expect("a machine name"),
        directory: WorkspaceDir::new(Path::new(below)).expect("a directory"),
        layout: Layout::IsWorktree,
        title,
        prompt: None,
        placement: Placement::Anywhere,
        parent: None,
        first_session: None,
        repositories: vec![],
        archived_at: None,
        unfinished: None,
    };
    but(&mut parts);
    Workspace::from_parts(parts).expect("a workspace")
}

/// `workspace`, but for what `but` changes.
///
/// # Panics
///
/// When no workspace can be like that.
pub fn changed(workspace: Workspace, but: impl FnOnce(&mut WorkspaceParts)) -> Workspace {
    let mut parts = workspace.parts().clone();
    but(&mut parts);
    Workspace::from_parts(parts).expect("a workspace")
}
