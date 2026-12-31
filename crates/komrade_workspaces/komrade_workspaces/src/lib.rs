//! Workspaces, sans-IO: the workspaces of the projects that this daemon is the hub of, and the worktrees that its
//! machine found and that are none yet.
//!
//! `docs/specs/domains/workspaces.md` describes both.
//! While the fleet is one machine, the hub and the machine of every workspace are this one.
//!
//! | Type | Is |
//! |---|---|
//! | [`Workspace`] | The aggregate root: what the hub keeps of one, under its [`WorkspaceAddress`](komrade_kernel::WorkspaceAddress). |
//! | [`Workspaces`] | The state machine over them: [`Workspaces::handle`] takes an [`Input`] and returns [`Output`]s. |
//! | [`Request`], [`Answer`] | What a client asks, and what it is answered. |
//! | [`StartWorkspace`], [`BranchNaming`] | A workspace that is asked for, and how its branch is named after its prompt. |
//! | [`ProposeWorkspace`], [`Proposal`] | What a few words may be, before anything is made: a new workspace, or one, a worktree or a branch that is there. |
//! | [`ForgeItem`], [`ForgeItems`] | A pull request or an issue that one may start from, and the contract that looks it up by its number, or by words of its title. |
//! | [`WorkspacesEvent`] | What happened to a workspace, for the composition root to route. |
//! | [`Tree`] | Everything that is known of them, whole: stated each time it is another one. |
//! | [`FoundWorktree`], [`Discovered`] | A worktree on this machine, and one below the directory of a project that no workspace has. |
//! | [`WorkspaceStore`], [`WorkspaceStores`] | Where workspaces are kept: the contract, and every store of the feature as one trait. |
//! | [`PaneLayout`] | The second aggregate root: the tabs of a workspace and the panes they are in, under the same address. |
//! | [`Layouts`] | The state machine over those, next to [`Workspaces`]. |
//! | [`LayoutStore`] | Where they are kept: the contract. One goes with the record of its workspace. |
//! | [`UnreadableWorkspace`] | One whose record cannot be read: its name is taken, and nothing of it is touched. |
//! | [`Checkouts`] | The worktrees of this machine: the contract, which finds, makes and removes them, makes and removes the clones they share, and cleans their build directories. |
//! | [`OutsideProjects`] | The worktrees of this machine that are in no project: the contract. It leaves with `[projects]`. |
//! | [`Occupants`] | What runs in a workspace: the contract, which has it join a workspace that was adopted, and ends it before the worktrees go. It says what runs in any other directory. |
//!
//! Nothing is adopted by itself: a discovered worktree becomes a workspace when I ask for it.
//! One that is no workspace is removed when I ask for that ([`Request::Remove`]), and so is a whole clone.
//! A workspace is started from a prompt, in the clones that this machine has: a repository with none is cloned first.
//! One whose worktrees were being made or removed when its daemon ended is [unfinished](Workspaces::unfinished), and
//! is finished when that is asked for.
//!
//! Behind the feature `memory`: the stores and the worktrees in memory, for tests and for `komrade-dev`.

mod contracts;
mod discovered;
mod files;
mod item;
mod layouts;
#[cfg(feature = "memory")]
mod memory;
mod naming;
mod panes;
mod title;
mod tree;
mod workspace;
mod workspaces;

/// The metadata of a [`Workspace`], for whoever keeps one.
pub use kibernetika_apimachinery::{Finalizer, ObjectMeta};

pub use contracts::{
    AgentIs, AtPath, BranchAt, BranchOfMade, BranchStart, BuildDirectoriesError, BuildDirectory,
    Caller, Checkouts, Cleaned, EndOccupantsError, EnrollError, FetchBranchError, FindOutsideError,
    ForgottenClone, HeadAt, IfOneFails, IfWorkIsLost, KeptWorkspaces, LayoutStore,
    LayoutStoreError, LeftBehind, Lobby, MadeWorktree, MakeCloneError, MakeWorktreeError, MayEnd,
    MergedAt, Merges, Nested, NestedNotKnown, Occupant, Occupants, Occupied, OutsideProjects,
    Premises, ReadOccupantsError, ReadTakenError, ReadWorktreeError, RemoveWorktreeError, Standing,
    TakeBackError, Taken, UnreadableWorkspace, VacateError, WorkAt, WorkToLose, WorkspaceStore,
    WorkspaceStoreError, WorkspaceStores, WorktreeToMake, WorktreesNotMade,
};
pub use discovered::{
    Discovered, FoundBareClone, FoundCheckouts, FoundWorktree, InConfiguredProject,
    OutsideWorktree, WorktreeKind,
};
pub use files::{BYTES_LISTED, FILES_LISTED, TrackedFiles, TrackedFilesError, WorktreeIndex};
pub use item::{
    AskForge, Extent, ForgeItem, ForgeItems, FoundTitles, IssueState, ItemKind, LookedUp,
    PullRequestState, TitleWords,
};
pub use layouts::{ChangePanes, ChangePanesError, Layouts, LayoutsOutput};
#[cfg(feature = "memory")]
pub use memory::{
    MemoryCheckouts, MemoryIndex, MemoryOutside, MemoryWorkspaceStore, MemoryWorkspaceStores,
};
pub use naming::{BranchNaming, PromptWords};
pub use panes::{
    Direction, LONGEST_SESSION_ID, MOST_PANES, MOST_TABS, Pane, PaneId, PaneLayout,
    PaneLayoutError, PaneLayoutParts, PaneTree, PanesError, Share, ShareError, Split, SplitId, Tab,
    TabPlace, Way,
};
pub use title::{WorkspaceTitle, WorkspaceTitleError};
pub use tree::{
    CloneInProject, Contents, Folder, ListedUnreadable, ListedWorkspace, ProjectStatus,
    ProjectTree, Tree, TreeKnown, TreeSearch,
};
pub use workspace::{
    Layout, Placement, Unfinished, WORKTREES, Workspace, WorkspaceDir, WorkspaceDirError,
    WorkspaceError, WorkspaceParts, WorkspaceRepository,
};
pub use workspaces::{
    AddRepository, AddRepositoryError, AdoptError, Answer, BranchIn, BranchesToStartFrom, Claimed,
    CloneToRemove, Consent, End, EndWorkspaceError, FilesLeft, ForgetWorkspaceError, HeldBack,
    HubProject, Input, LeftInError, ListBranches, NoSuchWorkspace, Output, Placed,
    ProjectUnavailable, Proposal, Proposals, ProposeWorkspace, RemoveCheckoutError, Removed,
    RenameWorkspaceError, RepositoryBranches, Request, RequestId, StartOn, StartWorkspace,
    StartWorkspaceError, ToGiveUp, Unknown, WhatToRemove, Workspaces, WorkspacesEvent,
    WorktreeToRemove,
};
