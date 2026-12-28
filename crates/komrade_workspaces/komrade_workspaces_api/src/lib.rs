//! What workspaces say over the control plane, as types of its own.
//!
//! The feature `workspaces` serves the tree of every project as its live state, and starts, adopts, archives and
//! removes workspaces. It also removes worktrees and clones that are no workspace, and cleans build directories.
//!
//! | Type | Is |
//! |---|---|
//! | [`Workspaces`] | The feature, as the types that travel for it. |
//! | [`WorkspacesOperation`] | Every operation of workspaces, as one value. |
//! | [`StartWorkspace`], [`AddRepository`], [`AdoptWorktree`], [`ArchiveWorkspace`], [`RemoveWorkspace`] | The operations, each answered with the [`Workspace`] it is about. |
//! | [`RenameWorkspace`] | Gives a workspace another title, and nothing else. |
//! | [`ForgetWorkspace`] | Drops the record of a workspace that cannot be read. |
//! | [`RemoveWorktree`], [`RemoveClone`] | Remove a worktree, or a whole clone, that is no workspace. |
//! | [`CleanBuildDirectories`], [`BuildDirectories`] | Removes the build directories of a worktree, and the subject that says how much disk they take. |
//! | [`WorktreeFiles`] | The subject that says which files git tracks in a worktree. |
//! | [`PlaceTab`], [`CloseTab`], [`ShareSplit`] | Change how the tabs of a workspace are laid out in panes, each answered with its [`WorkspaceLayout`] and where that is in the stream. |
//! | [`WorkspaceLayouts`] | The subject that says how those of every workspace are laid out. |
//! | [`Tree`], [`TreeChange`] | The live state, and what one part of it is now. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_workspaces_api::{ArchiveWorkspace, Consent};
//!
//! let archive = ArchiveWorkspace {
//!     workspace: "kp/0.19/main".parse().expect("an address"),
//!     consent: Consent::default(),
//!     caller: None,
//! };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&archive)).expect("written"),
//!     serde_json::json!({
//!         "operation": "archive-workspace",
//!         "workspace": "kp/0.19/main",
//!     }),
//! );
//! ```

mod build;
mod files;
mod layout;
mod operation;
mod tree;

use komrade_control_api::Feature;

pub use build::{
    BuildDirectories, BuildDirectoriesIn, BuildDirectory, BuildSize, BuildSizeChange, BuildSizes,
};
pub use files::{FileList, FileListChange, FilesIn, WorktreeFiles};
/// The names that workspaces speak of, which their types carry.
pub use komrade_kernel::{
    BranchName, FolderName, MachineName, ProjectName, Repository, SessionId, WorkspaceAddress,
    WorkspaceName,
};
pub use layout::{
    ChangeLayoutError, CloseTab, Direction, EveryWorkspace, LaidOut, LayoutChange, LayoutList,
    Pane, PaneId, PaneTab, PaneTree, PlaceTab, ShareSplit, Split, SplitId, TabPlace, Way,
    WorkspaceLayout, WorkspaceLayouts,
};
pub use operation::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, ArchiveWorkspace,
    AskForge, BranchIn, BranchesToStartFrom, Caller, CleanBuildDirectories,
    CleanBuildDirectoriesError, Cleaned, Consent, EndWorkspaceError, Ended, FilesLeft,
    FirstSession, ForgeItem, ForgetWorkspace, ForgetWorkspaceError, Forgotten, IssueState,
    ItemKind, LeftBehind, ListBranches, Lobby, MergedAt, MergedWorktree, NestedRepository,
    NestedWork, Placement, Proposal, Proposals, ProposeWorkspace, PullRequestState, RemoveClone,
    RemoveWorkspace, RemoveWorktree, RemoveWorktreeError, Removed, RenameWorkspace,
    RenameWorkspaceError, RepositoryBranches, SessionThere, Standing, StartOn, StartWorkspace,
    StartWorkspaceError, ToGiveUp, UnfinishedEnd, Unknown, WorkToLose, WorkspacesOperation,
};
pub use tree::{
    Contents, Discovered, Folder, InConfiguredProject, OutsideWorktree, ProjectStatus, ProjectTree,
    Timestamp, Tree, TreeChange, TreeSearch, Unfinished, UnfinishedWork, UnreadableWorkspace,
    Workspace, WorkspaceRepository, Worktree, WorktreeKind,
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
