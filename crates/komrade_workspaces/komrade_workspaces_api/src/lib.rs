//! What workspaces say over the control plane, as types of its own.
//!
//! The feature `workspaces` serves the tree of every factory as its live state, and starts, adopts, archives and
//! removes workspaces.
//!
//! | Type | Is |
//! |---|---|
//! | [`Workspaces`] | The feature, as the types that travel for it. |
//! | [`WorkspacesOperation`] | Every operation of workspaces, as one value. |
//! | [`StartWorkspace`], [`AdoptWorktree`], [`ArchiveWorkspace`], [`RemoveWorkspace`] | The operations, each answered with the [`Workspace`] it is about. |
//! | [`Tree`], [`TreeChange`] | The live state, and what one part of it is now. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_workspaces_api::{ArchiveWorkspace, Consent};
//!
//! let archive = ArchiveWorkspace {
//!     workspace: "kp/0.19/main".parse().expect("an address"),
//!     consent: Consent::default(),
//! };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&archive)).expect("written"),
//!     serde_json::json!({
//!         "operation": "archive-workspace",
//!         "workspace": "kp/0.19/main",
//!     }),
//! );
//! ```

mod operation;
mod tree;

use komrade_control_api::Feature;

/// The names that workspaces speak of, which their types carry.
pub use komrade_kernel::{
    BranchName, FactoryName, FolderName, MachineName, Repository, WorkspaceAddress, WorkspaceName,
};
pub use operation::{
    AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace, Consent, EndWorkspaceError, Ended,
    FirstSession, MergedAt, MergedWorktree, NestedRepository, NestedWork, Placement,
    RemoveWorkspace, StartWorkspace, StartWorkspaceError, ToGiveUp, Unknown, WorkToLose,
    WorkspacesOperation,
};
pub use tree::{
    Contents, Discovered, FactoryStatus, FactoryTree, Folder, Timestamp, Tree, TreeChange,
    Unfinished, UnfinishedWork, Workspace, WorkspaceRepository, Worktree, WorktreeKind,
};

/// Workspaces, as a feature of the control plane: `/api/workspaces/operations` and `/api/workspaces/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Workspaces;

impl Feature for Workspaces {
    const NAME: &'static str = "workspaces";
    type Operation = WorkspacesOperation;
    type State = Tree;
    type Change = TreeChange;
}
