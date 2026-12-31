//! The operations of workspaces, each with its answer and its error.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{
    BranchName, FolderName, ItemNumber, MachineName, ProjectName, Repository, SessionId,
    WorkspaceAddress, WorkspaceName,
};
use serde::{Deserialize, Serialize};

use crate::Workspaces;
use crate::layout::{CloseTab, PlaceTab, ShareSplit};
use crate::tree::{Timestamp, Workspace};

/// Every operation of workspaces, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum WorkspacesOperation {
    StartWorkspace(StartWorkspace),
    ProposeWorkspace(ProposeWorkspace),
    ListBranches(ListBranches),
    AddRepository(AddRepository),
    AdoptWorktree(AdoptWorktree),
    RenameWorkspace(RenameWorkspace),
    ArchiveWorkspace(ArchiveWorkspace),
    RemoveWorkspace(RemoveWorkspace),
    ForgetWorkspace(ForgetWorkspace),
    RemoveWorktree(RemoveWorktree),
    RemoveClone(RemoveClone),
    CleanBuildDirectories(CleanBuildDirectories),
    PlaceTab(PlaceTab),
    CloseTab(CloseTab),
    ShareSplit(ShareSplit),
}

impl AnyOperation for WorkspacesOperation {
    const NAMES: &'static [&'static str] = &[
        StartWorkspace::NAME,
        ProposeWorkspace::NAME,
        ListBranches::NAME,
        AddRepository::NAME,
        AdoptWorktree::NAME,
        RenameWorkspace::NAME,
        ArchiveWorkspace::NAME,
        RemoveWorkspace::NAME,
        ForgetWorkspace::NAME,
        RemoveWorktree::NAME,
        RemoveClone::NAME,
        CleanBuildDirectories::NAME,
        PlaceTab::NAME,
        CloseTab::NAME,
        ShareSplit::NAME,
    ];
}

/// `start-workspace`: start a workspace in `project`, with a worktree for each repository. Answered with the workspace
/// once its worktrees are made, which takes minutes when the machine has to clone a repository first.
///
/// `{ "operation": "start-workspace", "project": "kp", "folders": ["0.19"], "prompt": "Fix the inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartWorkspace {
    pub project: ProjectName,
    /// The folder it goes in, from the top. None of them need be there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderName>,
    /// What it is for: its branch is named after it, and its name too when `name` sets none.
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<WorkspaceName>,
    /// The branch it is on. A new one that is named after `prompt` when there is none here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<StartOn>,
    /// The repositories it touches. The default set of its project when there are none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<Repository>,
    /// The branch that its own starts from, in each repository that has it: the default branch in the others.
    /// It says nothing of a branch that is there already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
    /// The workspace it belongs under. Without a `base`, it is stacked on the top branch of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<WorkspaceAddress>,
    #[serde(default)]
    pub placement: Placement,
}

impl Operation for StartWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "start-workspace";
    type Answer = Workspace;
    type Error = StartWorkspaceError;
}

/// The branch that I chose for a new workspace. With `serde`: `{ "new": "fix/inbox" }`, or `{ "existing": "fix/inbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartOn {
    /// A new one, called just this.
    New(BranchName),
    /// One that is there, checked out as it is. With no repositories named, those of the default set that have it.
    Existing(BranchName),
}

/// `propose-workspace`: say what a workspace that I ask for would be, and change nothing. Answered with
/// [`Proposals`].
///
/// `{ "operation": "propose-workspace", "project": "kp", "folders": ["0.19"], "input": "partition metrics" }`
///
/// It is what reads my words: every client asks here, and then starts just what was proposed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeWorkspace {
    pub project: ProjectName,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderName>,
    /// What I typed: a name, a branch, the number of a pull request or an issue (`#1234`, `kp#1234`), or a link to it.
    pub input: String,
    /// The name that I set myself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<WorkspaceName>,
    /// The branch that I set myself. It is checked out when it is there, and new otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
    /// As [`StartWorkspace::repositories`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<Repository>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
    /// Which forges a number or a link is looked up on: `"ask": "once"` when I say so while one is off.
    #[serde(default, skip_serializing_if = "AskForge::is_if_on")]
    pub ask: AskForge,
}

/// Which forges are asked for a number, or for words of a title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskForge {
    /// None: only what the daemon knows already counts.
    Known,
    /// Those that are switched on.
    #[default]
    IfOn,
    /// Also those that I switched off, for this one question. They stay off.
    Once,
}

impl AskForge {
    fn is_if_on(&self) -> bool {
        *self == Self::IfOn
    }
}

impl Operation for ProposeWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "propose-workspace";
    type Answer = Proposals;
    type Error = StartWorkspaceError;
}

/// What my words may mean, the best first: `{ "proposals": [ … ] }`. None when I typed nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposals {
    pub proposals: Vec<Proposal>,
    /// Why what I typed itself comes to nothing, when it does not. The proposals are then only like it: list them, and
    /// start none that I did not choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<Box<StartWorkspaceError>>,
}

/// One thing that my words may mean.
///
/// With `serde`: `{ "kind": "open", "workspace": "kp/0.19/authz" }`. A `new` one and a `checkout` are what `start-workspace` makes when it is
/// asked for just this name, branch and repositories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Proposal {
    /// A new workspace on a new branch.
    New {
        workspace: WorkspaceAddress,
        branch: BranchName,
        repositories: Vec<Repository>,
        /// Those of them that the machine has to clone first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        to_clone: Vec<Repository>,
        /// What the branch starts from in each of them that has the `base`. In the others, that is the default branch.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        starts_from: Vec<BranchIn>,
    },
    /// A new workspace on a branch that is there.
    Checkout {
        workspace: WorkspaceAddress,
        branch: BranchName,
        repositories: Vec<Repository>,
        /// Those of them that the machine has to clone first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        to_clone: Vec<Repository>,
        /// How that branch stands in each of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stands: Vec<BranchIn>,
    },
    /// A workspace that is there.
    Open {
        workspace: WorkspaceAddress,
        /// The branch that it has checked out, when that is what I typed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<BranchName>,
    },
    /// A worktree that is no workspace has the branch checked out: it may be adopted.
    CheckedOutAt { branch: BranchName, path: PathBuf },
    /// What the pull request or the issue comes to that I typed the number of. When several repositories have the
    /// number there is one for each, and I choose.
    OfItem {
        item: ForgeItem,
        makes: Box<Proposal>,
    },
    /// A pull request or an issue that komrade starts no workspace from.
    Refused {
        item: ForgeItem,
        error: Box<StartWorkspaceError>,
    },
    /// Why the number that I typed is no pull request and no issue, as far as is known. What follows it, if anything,
    /// takes the number as a name.
    NoneFound { error: Box<StartWorkspaceError> },
}

impl Proposal {
    /// What is made or opened when I choose it. None for what komrade starts nothing from.
    pub fn makes(&self) -> Option<&Self> {
        match self {
            Self::OfItem { makes, .. } => makes.makes(),
            Self::Refused { .. } | Self::NoneFound { .. } => None,
            Self::New { .. }
            | Self::Checkout { .. }
            | Self::Open { .. }
            | Self::CheckedOutAt { .. } => Some(self),
        }
    }

    /// The pull request or the issue that it is about.
    pub fn item(&self) -> Option<&ForgeItem> {
        match self {
            Self::OfItem { item, .. } | Self::Refused { item, .. } => Some(item),
            Self::New { .. }
            | Self::Checkout { .. }
            | Self::Open { .. }
            | Self::CheckedOutAt { .. }
            | Self::NoneFound { .. } => None,
        }
    }
}

/// A pull request or an issue, as its forge has it.
///
/// `{ "repository": "github.com/acme/widgets", "number": 88, "title": "retry failed uploads", "author": "ada", "kind": "issue", "state": "open" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeItem {
    pub repository: Repository,
    pub number: ItemNumber,
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    #[serde(flatten)]
    pub kind: ItemKind,
    /// When its forge said so last, when that gives no answer now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ItemKind {
    Issue {
        state: IssueState,
    },
    PullRequest {
        state: PullRequestState,
        /// The branch it comes from.
        branch: BranchName,
        /// The branch it merges into.
        base: BranchName,
        /// Whether its branch is in another repository.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        from_fork: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueState {
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PullRequestState {
    Open,
    /// Open, and not ready for a review.
    Draft,
    Merged,
    Closed,
}

/// A branch in one repository.
///
/// With `serde`: `{ "repository": "github.com/acme/platform", "branch": "release/0.19", "standing": "on-origin-alone" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchIn {
    pub repository: Repository,
    pub branch: BranchName,
    pub standing: Standing,
}

/// How a branch of a clone and the one of its `origin`, as last fetched, stand to each other. What starts from it starts
/// from the one of `origin`, unless the one of the clone has commits of its own.
///
/// With `serde`: `"not-on-origin"`, `"on-origin-alone"`, or `{ "both": { "ahead": 0, "behind": 3 } }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Standing {
    /// The clone alone has it.
    NotOnOrigin,
    /// `origin` alone has it.
    OnOriginAlone,
    /// Its forge has it, and the clone has not fetched it: that happens when the workspace is made.
    NotFetched,
    /// `ahead` commits are on the one of the clone alone, and `behind` on the one of `origin` alone.
    Both { ahead: usize, behind: usize },
}

/// `list-branches`: which branches a new workspace in a folder of `project` can start from. Answered with
/// [`BranchesToStartFrom`].
///
/// `{ "operation": "list-branches", "project": "kp", "folders": ["0.19"] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListBranches {
    pub project: ProjectName,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderName>,
}

impl Operation for ListBranches {
    type Feature = Workspaces;
    const NAME: &'static str = "list-branches";
    type Answer = BranchesToStartFrom;
    type Error = StartWorkspaceError;
}

/// What a new workspace can start from, as last fetched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchesToStartFrom {
    /// Every repository of the project.
    pub repositories: Vec<RepositoryBranches>,
    /// The branch to start from in this folder when I name none. The default branch when there is none here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
}

/// One repository of a project with its branches, which are none when the machine has no clone of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryBranches {
    pub repository: Repository,
    pub branches: BTreeSet<BranchName>,
}

/// Where a workspace may run. With `serde`: `"anywhere"`, or `{ "machine": "devbox" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    /// Its hub picks a machine.
    #[default]
    Anywhere,
    Machine(MachineName),
}

/// `add-repository`: add another repository of its project to `workspace`: a worktree next to the others, on the branch
/// of the workspace. Answered with the workspace once that is made, which takes minutes when the machine has to clone the
/// repository first. The worktrees that are there stay as they are.
///
/// `{ "operation": "add-repository", "workspace": "kp/0.19/authz", "repository": "github.com/acme/widgets" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddRepository {
    pub workspace: WorkspaceAddress,
    /// One of those that the workspace [can take](Workspace::can_join).
    pub repository: Repository,
}

impl Operation for AddRepository {
    type Feature = Workspaces;
    const NAME: &'static str = "add-repository";
    type Answer = Workspace;
    type Error = AddRepositoryError;
}

/// `adopt-worktree`: make the discovered worktree at `path` a workspace of the project it is in. Answered with the
/// workspace.
///
/// `{ "operation": "adopt-worktree", "path": "/git/kp/0.19/api_v2", "name": "api" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdoptWorktree {
    /// Its path on the daemon's machine, as the live state says it.
    pub path: PathBuf,
    /// Its name. The one that was proposed when none is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<WorkspaceName>,
}

impl Operation for AdoptWorktree {
    type Feature = Workspaces;
    const NAME: &'static str = "adopt-worktree";
    type Answer = Workspace;
    type Error = AdoptWorktreeError;
}

/// `rename-workspace`: call `workspace` by another `title`. Its name, its address and its directory stay. Answered with
/// the workspace.
///
/// `{ "operation": "rename-workspace", "workspace": "komrade/fix-inbox", "title": "Fix the inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameWorkspace {
    pub workspace: WorkspaceAddress,
    /// It is kept on one line.
    pub title: String,
}

impl Operation for RenameWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "rename-workspace";
    type Answer = Workspace;
    type Error = RenameWorkspaceError;
}

/// `archive-workspace`: remove the worktrees of `workspace`, and keep its branches and its record. Answered with the
/// workspace as it is then.
///
/// `{ "operation": "archive-workspace", "workspace": "komrade/fix-inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveWorkspace {
    pub workspace: WorkspaceAddress,
    #[serde(default, skip_serializing_if = "Consent::is_none")]
    pub consent: Consent,
    /// Who asks, as [`RemoveWorkspace::caller`] says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<Caller>,
}

impl Operation for ArchiveWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "archive-workspace";
    type Answer = Ended;
    type Error = EndWorkspaceError;
}

/// `remove-workspace`: remove the worktrees and the record of `workspace`. Its branches stay in the clone, and its name
/// stays taken. Answered with the workspace as it was last.
///
/// `{ "operation": "remove-workspace", "workspace": "komrade/fix-inbox", "consent": { "lose_work": ["/git/komrade/fix-inbox"] } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveWorkspace {
    pub workspace: WorkspaceAddress,
    #[serde(default, skip_serializing_if = "Consent::is_none")]
    pub consent: Consent,
    /// Who asks, when they are in a tmux session. When it is one of the workspace, it ends after the others, and its
    /// clients go to the lobby right before that. So they get no answer that comes later: the live state says what
    /// became of the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<Caller>,
}

/// Whoever archives or removes a workspace from inside a tmux session, which they know and the daemon does not.
///
/// `{ "terminal": "komrade/fix-inbox/claude", "lobby": { "command": "komrade session pick", "directory": "/home/me" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    /// The tmux session they are in.
    pub terminal: String,
    pub lobby: Lobby,
}

/// How the lobby is started when it does not run: the tmux session that my client goes to when the one it shows ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lobby {
    /// What runs in it, as a line for the shell.
    pub command: String,
    pub directory: PathBuf,
}

impl Operation for RemoveWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "remove-workspace";
    type Answer = Ended;
    type Error = EndWorkspaceError;
}

/// `forget-workspace`: drop the record of `workspace`, which [cannot be read](crate::UnreadableWorkspace). Its name stays
/// taken. Nothing on a disk is touched, and no session ends: what is in its directory is discovered from then on.
///
/// `{ "operation": "forget-workspace", "workspace": "komrade/fix-inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgetWorkspace {
    pub workspace: WorkspaceAddress,
}

impl Operation for ForgetWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "forget-workspace";
    type Answer = Forgotten;
    type Error = ForgetWorkspaceError;
}

/// The workspace whose record was dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forgotten {
    pub workspace: WorkspaceAddress,
}

/// `remove-worktree`: remove the discovered linked worktree at `path`, which is no workspace. Its branch stays in its
/// clone. A clone is refused: `remove-clone` removes that.
///
/// `{ "operation": "remove-worktree", "path": "/git/kp/0.19/authz", "lose_work": ["/git/kp/0.19/authz"] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveWorktree {
    /// Its path on the daemon's machine, as the live state says it.
    pub path: PathBuf,
    /// Whose work may be lost, as in a [`Consent`]: this worktree, and each repository nested in it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub lose_work: BTreeSet<PathBuf>,
    /// The sessions there that may end, busy or not. They end once nothing else is in the way, and a session there that
    /// is not among them holds it back.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub end_sessions: BTreeSet<SessionId>,
}

impl Operation for RemoveWorktree {
    type Feature = Workspaces;
    const NAME: &'static str = "remove-worktree";
    type Answer = Removed;
    type Error = RemoveWorktreeError;
}

/// `remove-clone`: remove the whole discovered clone at `path`, which is no workspace: its checkout, its `.git`, and with
/// that every branch, stash and tag. A client has me type its name before it asks this.
///
/// `{ "operation": "remove-clone", "path": "/git/kp/main", "lose_work": ["/git/kp/main"] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveClone {
    /// Its path on the daemon's machine, as the live state says it.
    pub path: PathBuf,
    /// Whose work may be lost, as in a [`Consent`]: this clone, each repository nested in it, and each worktree of it
    /// that is somewhere else.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub lose_work: BTreeSet<PathBuf>,
    /// The sessions there that may end, busy or not. They end once nothing else is in the way, and a session there that
    /// is not among them holds it back.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub end_sessions: BTreeSet<SessionId>,
}

impl Operation for RemoveClone {
    type Feature = Workspaces;
    const NAME: &'static str = "remove-clone";
    type Answer = Removed;
    type Error = RemoveWorktreeError;
}

/// A session in a workspace, a worktree or a clone that is to go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionThere {
    pub id: SessionId,
    /// Its tmux session.
    pub terminal: String,
}

fn terminals_of(sessions: &[SessionThere]) -> String {
    let names: Vec<_> = sessions.iter().map(|it| it.terminal.as_str()).collect();
    names.join(", ")
}

/// The worktree or the clone that was removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub path: PathBuf,
    /// The pull request that its commits were merged with, when they are on no remote. Missing otherwise, and for a
    /// clone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<u64>,
    /// What is still on the disk of a clone, though nothing is at its path any more. Missing when nothing is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<LeftBehind>,
}

/// What is left on the disk after something was removed: of a clone that could not be deleted, or the directory of a
/// workspace, which holds something else than its worktrees.
///
/// With `serde`: `{ "path": "/git/kp/.main.cloning-x1Yz", "reason": "Permission denied" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftBehind {
    /// The hidden directory that the rest of the clone is in, which the next clone next to it tries to remove too, or the
    /// directory of the workspace, which nothing removes.
    pub path: PathBuf,
    pub reason: String,
}

/// `clean-build-directories`: remove every `target` and `node_modules` that git ignores in the worktree at `path`, of a
/// workspace or discovered. Those of a repository nested in it stay, and so does one with a repository in it.
///
/// `{ "operation": "clean-build-directories", "path": "/git/kp/main" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanBuildDirectories {
    /// Its path on the daemon's machine, as the live state says it.
    pub path: PathBuf,
}

impl Operation for CleanBuildDirectories {
    type Feature = Workspaces;
    const NAME: &'static str = "clean-build-directories";
    type Answer = Cleaned;
    type Error = CleanBuildDirectoriesError;
}

/// What cleaning a worktree gave back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleaned {
    /// The worktree.
    pub path: PathBuf,
    /// How much disk the build directories took that went.
    pub bytes: u64,
    /// The build directories that stay, because another repository or worktree is in them, or because they could not be
    /// searched for one. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<PathBuf>,
}

/// The workspace that ended, as it is then, or as it was last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    #[serde(flatten)]
    pub workspace: Workspace,
    /// Where nothing was found of it, though it may be somewhere that cannot be read. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nothing_at: Vec<PathBuf>,
    /// Where the files of a worktree stay, because its `.git` was gone. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files_at: Vec<PathBuf>,
    /// Its worktrees with commits that are on no remote, and that were merged. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<MergedWorktree>,
    /// The directory that held its worktrees, when it stays because something else is in it. Missing otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<LeftBehind>,
}

/// A worktree that went though its commits are on no remote: a pull request of its branch was merged at exactly the
/// commit that was checked out.
///
/// With `serde`: `{ "path": "/git/komrade/fix-inbox", "pull_request": 12 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedWorktree {
    pub path: PathBuf,
    pub pull_request: u64,
}

/// Whether a pull request of the branch of a worktree was merged at exactly the commit that is checked out.
///
/// With `serde`: `{ "is": "merged", "pull_request": 12 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum MergedAt {
    /// Its commits are not lost, and `unpushed` does not count them.
    Merged { pull_request: u64 },
    /// Its forge says so of none of this branch, by this name and in this repository.
    NotMerged {
        repository: Repository,
        branch: BranchName,
    },
    /// It could not be asked, for this reason, so the commits count as work to lose.
    NotAnswered { reason: String },
    /// Its repository is on no forge that komrade asks.
    NoForge,
}

impl fmt::Display for MergedAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Merged { pull_request } => write!(f, "its own commits were merged as #{pull_request}"),
            Self::NotMerged { repository, branch } => write!(f, "no pull request of the branch `{branch}` in `{repository}` was merged at the commit that is checked out"),Self::NotAnswered { reason } => {
                write!(f, "whether it was merged could not be asked: {reason}")
            }
            Self::NoForge => {
                f.write_str("whether it was merged is not known: its repository is on no forge that komrade asks")
            }
        }
    }
}

/// What I agree to give up for a workspace to end, by the paths of its worktrees and by its sessions. It counts for one
/// try, and for no other worktree or session: what [is not agreed to](EndWorkspaceError::ConsentNeeded) stops the end before anything goes.
///
/// With `serde`: `{ "forget": ["/git/gmq/fix-links/gmq"], "lose_work": ["/git/gmq/fix-links/gmq-docs"],
/// "end_sessions": ["a1b2c3d4"] }`, where each may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// Forget these, which were [not found](EndWorkspaceError::ConsentNeeded). One that is there after all stays.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub forget: BTreeSet<PathBuf>,
    /// Remove these with the work in them, also when it could not be read what that is, and with what came there since I
    /// was told. A [nested repository](NestedRepository) goes only when its own path is here too.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub lose_work: BTreeSet<PathBuf>,
    /// End these sessions while their agents work. Without the ID of each that works, nothing ends. One whose agent does
    /// not work needs no consent.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub end_sessions: BTreeSet<SessionId>,
}

impl Consent {
    /// Whether nothing is agreed to.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// What would be lost with one worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkToLose {
    /// The worktree.
    pub path: PathBuf,
    /// How many files are changed or new, and not committed. One that git ignores does not count.
    pub uncommitted: usize,
    /// How many commits of what is checked out are on no remote. In a submodule, those of every branch, stash and tag.
    pub unpushed: usize,
    /// How many commits only a tag of a submodule holds: its remote may have the tag, and git does not know.
    pub only_tagged: usize,
    /// Whether its branch was merged. Missing when that was not asked, as none of its own commits is in the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<MergedAt>,
}

impl fmt::Display for WorkToLose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` has {}",
            self.path.display(),
            of_work(self.uncommitted, self.unpushed, self.only_tagged)
        )?;
        match &self.merged {
            Some(merged) => write!(f, " ({merged})"),
            None => Ok(()),
        }
    }
}

fn of_work(uncommitted: usize, unpushed: usize, only_tagged: usize) -> String {
    let work = format!("{uncommitted} files not committed and {unpushed} commits on no remote");
    match only_tagged {
        0 => work,
        _ => format!(
            "{work}, and {only_tagged} commits that only a tag holds, which may be on no remote"
        ),
    }
}

/// Another git repository or worktree in a worktree of a workspace, whether git ignores it or not. It would go with the
/// worktree, so it is said also when it holds no work. A submodule is none: its work is the worktree's.
///
/// With `serde`: `{ "path": "/git/komrade/fix-inbox/target/other", "uncommitted": 0, "unpushed": 1,
/// "only_tagged": 0 }`, or with `"not_read": "<why>"` or `"folder_of": "komrade/other"` for the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NestedRepository {
    pub path: PathBuf,
    #[serde(flatten)]
    pub work: NestedWork,
}

/// What would be lost with a nested repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NestedWork {
    Read {
        uncommitted: usize,
        /// The commits on no remote: of what is checked out, or of every branch, stash and tag when it is a clone
        /// itself.
        unpushed: usize,
        /// The commits that only a tag holds, of a clone with a remote: that may have the tag, and git does not know.
        only_tagged: usize,
    },
    /// It could not be read, for this reason. It may also be a directory that could not be searched.
    NotRead { not_read: String },
    /// It is no repository, and a folder of this workspace: a worktree that lost its `.git`, or the directory above its
    /// worktrees. Nobody knows what is in its files.
    Folder { folder_of: WorkspaceAddress },
}

/// `repositories` by their names: `gizmos, gadgets or widgets`.
fn one_of(repositories: &[Repository]) -> String {
    let names: Vec<&str> = repositories.iter().map(Repository::name).collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, names)) => format!("{} or {last}", names.join(", ")),
        None => "any repository".to_owned(),
    }
}

/// Why a workspace was not started.
///
/// With `serde`: `{ "error": "name-taken", "workspace": "komrade/fix-inbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartWorkspaceError {
    #[error("there is no project `{project}`")]
    UnknownProject { project: ProjectName },
    /// The daemon that was asked reaches no other one yet.
    #[error("the hub of the project `{project}` is `{hub}`, and komrade does not reach that yet")]
    OnOtherHub {
        project: ProjectName,
        hub: MachineName,
    },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    #[error("the project `{project}` has no directory on the machine")]
    NoDirectory { project: ProjectName },
    #[error("nothing can be placed on the machine `{machine}`")]
    CannotPlace { machine: MachineName },
    #[error("a workspace cannot be made in the checkout `{}`", path.display())]
    InCheckout { path: PathBuf },
    #[error("the project `{project}` has no repository yet")]
    NoRepository { project: ProjectName },
    /// It has `clones`, and no `origin` says of which repository they are. `reason` has them in words.
    #[error("{reason}")]
    NoOrigin {
        project: ProjectName,
        clones: Vec<PathBuf>,
        reason: String,
    },
    #[error("`{repository}` is no repository of the project `{project}`")]
    NotOfProject {
        repository: Repository,
        project: ProjectName,
    },
    /// The machine had no clone of one of the repositories, and could not make it. Nothing of the workspace is there.
    #[error("the machine `{machine}` could not clone with its own keys: {reason}")]
    NotCloned {
        machine: MachineName,
        reason: String,
    },
    #[error("two of the repositories would have one directory, called `{name}`")]
    SameDirectory { name: String },
    #[error("there is no workspace `{parent}` in the project `{project}`")]
    UnknownParent {
        parent: WorkspaceAddress,
        project: ProjectName,
    },
    #[error("there is no branch `{branch}` to start from")]
    UnknownBase { branch: BranchName },
    #[error("there is no branch `{branch}` to check out")]
    UnknownBranch { branch: BranchName },
    #[error("there is a branch `{branch}` already")]
    BranchTaken { branch: BranchName },
    /// Git checks out no branch twice.
    #[error("the branch `{branch}` is checked out at `{}`", path.display())]
    CheckedOut { branch: BranchName, path: PathBuf },
    /// The machine had no such branch, and could not fetch it.
    #[error("the branch `{branch}` could not be fetched: {reason}")]
    NotFetched { branch: BranchName, reason: String },
    /// Only a proposal is refused so, and so are the next ones: a prompt may hold anything.
    #[error("{reason}")]
    NoReference { reason: String },
    #[error(
        "no repository of the project `{project}` is called `{called}`, and none has that code"
    )]
    NoRepositoryCalled {
        called: String,
        project: ProjectName,
    },
    /// The link that I typed is one of another project, which I can go to.
    #[error("`{repository}` is a repository of the project `{project}`")]
    OfOtherProject {
        repository: Repository,
        project: ProjectName,
    },
    #[error("no project has {}/{}: add it to one first", repository.owner(), repository.name())]
    OfNoProject { repository: Repository },
    /// No pull request and no issue of `repositories` has the number.
    #[error("there is no #{number} in {}", one_of(repositories))]
    NoItem {
        number: ItemNumber,
        repositories: Vec<Repository>,
    },
    /// Its forge gave no answer, and komrade knows nothing of the number.
    #[error("#{number} could not be looked up: {reason}")]
    NotLookedUp { number: ItemNumber, reason: String },
    /// I switched its forge off, so that is asked for nothing.
    #[error("#{number} is not known here: {host} is switched off")]
    ForgeSwitchedOff { number: ItemNumber, host: String },
    #[error("komrade knows no forge that `{repository}` is on")]
    NoForge { repository: Repository },
    #[error(
        "#{number} comes from a fork: its branch is in another repository, and komrade does not check that out"
    )]
    FromFork { number: ItemNumber },
    #[error("#{number} is on its own branch, `{branch}`, and on no other")]
    HasItsBranch {
        number: ItemNumber,
        branch: BranchName,
    },
    /// Only a proposal is refused so: git takes no branch called what I typed.
    #[error("{reason}")]
    NoBranchName { reason: String },
    #[error("the prompt gives no name of a workspace: choose one")]
    NoName,
    #[error("the name `{workspace}` is taken, or was once: choose another")]
    NameTaken { workspace: WorkspaceAddress },
    #[error("there is something at `{}` already: choose another name", path.display())]
    PathTaken { path: PathBuf },
    /// Git keeps no branch below another.
    #[error("there can be no branch `{branch}` next to the branch `{other}`")]
    BranchInTheWay {
        branch: BranchName,
        other: BranchName,
    },
    /// No worktree of the workspace is there. Its directory may be, under a session or with something else in it.
    #[error("the workspace was not started: {reason}")]
    NotStarted { reason: String },
    /// The workspace is there, and unfinished: it can be archived or removed, and the daemon tries to finish it by
    /// itself, at the latest at its next start.
    #[error("the workspace `{workspace}` is there, and is not finished: {reason}")]
    NotFinished {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a repository was not added to a workspace.
///
/// With `serde`: `{ "error": "is-worktree", "workspace": "kp/main" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AddRepositoryError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    #[error("the record of the workspace `{workspace}` cannot be read: {reason}")]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("the workspace `{workspace}` is on the machine `{machine}`")]
    OnOtherMachine {
        workspace: WorkspaceAddress,
        machine: MachineName,
    },
    #[error("the workspace `{workspace}` is archived, or is being removed")]
    HasEnded { workspace: WorkspaceAddress },
    /// Something else is being made there. Asking again for the repository whose worktree was not made goes on with it.
    #[error("the worktrees of the workspace `{workspace}` are not all made yet")]
    IsUnfinished { workspace: WorkspaceAddress },
    #[error("`{repository}` is no repository of the project `{project}`")]
    UnknownRepository {
        repository: Repository,
        project: ProjectName,
    },
    #[error("the workspace `{workspace}` has `{repository}` already")]
    HasRepository {
        workspace: WorkspaceAddress,
        repository: Box<Repository>,
    },
    #[error(
        "the directory of the workspace `{workspace}` is a worktree itself, so another has no place there: archive it, \
         and start a workspace from its branch"
    )]
    IsWorktree { workspace: WorkspaceAddress },
    /// Git checks out no branch twice.
    #[error("the branch `{branch}` is checked out at `{}`", path.display())]
    CheckedOutAt { branch: BranchName, path: PathBuf },
    #[error("there is something at `{}` already, where the worktree goes", path.display())]
    PathTaken { path: PathBuf },
    /// For a reason that says itself. The workspace is as it was.
    #[error("the repository was not added: {reason}")]
    NotStarted { reason: String },
    /// The workspace has the repository, and its worktree is not made or not kept as made: asking again goes on with it,
    /// and so does the daemon by itself, at the latest at its next start.
    #[error("the workspace `{workspace}` has the repository, and that is not finished: {reason}")]
    NotFinished {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a worktree was not adopted.
///
/// With `serde`: `{ "error": "no-name", "path": "/git/kp/___" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AdoptWorktreeError {
    #[error("no worktree was found at `{}`", path.display())]
    UnknownWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no project", path.display())]
    NoProject { path: PathBuf },
    #[error("`{}` is the workspace `{workspace}` already", path.display())]
    Adopted {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    #[error("the directory `{directory}` gives no name of a folder")]
    NoFolderName { directory: String },
    #[error("`{}` gives no name of a workspace: choose one", path.display())]
    NoName { path: PathBuf },
    #[error("the name `{workspace}` is taken, or was once: choose another")]
    NameTaken { workspace: WorkspaceAddress },
    #[error("the branch `{branch}` is the workspace `{workspace}`'s")]
    BranchTaken {
        branch: BranchName,
        workspace: WorkspaceAddress,
    },
    #[error("nothing changed, because the daemon could not keep it: {reason}")]
    NotKept { reason: String },
    /// The worktree is the workspace, and the daemon tries again to keep that its sessions are part of it.
    #[error(
        "the worktree is the workspace `{workspace}` now, but its sessions do not say so yet, which komrade tries \
         again. Until then, `komrade session rm` on one of them may remove the worktree with it: {reason}"
    )]
    SessionsNotKept {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a workspace was not archived or removed.
///
/// With `serde`: `{ "error": "consent-needed", "workspace": "kp/main", "work": [ … ] }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum EndWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    /// Nothing of it is removed, because where its worktrees are is not known for sure. `forget-workspace` drops the
    /// record alone.
    #[error(
        "the record of the workspace `{workspace}` cannot be read, so nothing of it was removed. Forgetting the \
         workspace drops the record, and leaves its directory as it is: {reason}"
    )]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("the workspace `{workspace}` is on the machine `{machine}`")]
    OnOtherMachine {
        workspace: WorkspaceAddress,
        machine: MachineName,
    },
    #[error("the project `{project}` has no directory on the machine")]
    NoDirectory { project: ProjectName },
    /// Every branch of the clone would go with it.
    #[error("the workspace `{workspace}` is the clone `{}` itself", path.display())]
    IsClone {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// Asking again ends it, with the [`Consent`] to lose what is at each path of `work`, `nested`, `worktrees` and
    /// `not_read`, to forget each of `not_found` and `without_git`, and to end each of `working`: all of them, also those that were agreed
    /// to. Nothing went, and no session ended, unless a worktree was there when all were looked at, and was not found any more when it was to go.
    #[error("the workspace `{workspace}` did not end. {to_give_up}{}", goes_on(*unfinished))]
    ConsentNeeded {
        workspace: WorkspaceAddress,
        #[serde(flatten)]
        to_give_up: Box<ToGiveUp>,
        /// An end that was begun and is not finished. The daemon goes on with it by itself, at the latest at its
        /// next start, also when nobody asks again, unless work would be lost or an agent works. Missing when there is none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unfinished: Option<UnfinishedEnd>,
    },
    /// Nothing changed. The worktree was to be [forgotten](Consent::forget), and is there after all.
    #[error(
        "the worktree `{}` of the workspace `{workspace}` is there again, so it was not forgotten: end the workspace \
         as any other",
        path.display()
    )]
    FoundAgain {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// The live state says whether its end was begun, and is unfinished. Then its sessions may have ended, asking again
    /// goes on, and so does the daemon by itself, at the latest at its next start.
    #[error(
        "the workspace `{workspace}` did not end: {reason}{}",
        still_there(worktrees)
    )]
    NotEnded {
        workspace: WorkspaceAddress,
        reason: String,
        /// Its worktrees that were not removed, when one of them stayed: its sessions have ended by then. Missing when
        /// something else kept the workspace from ending.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        worktrees: Vec<PathBuf>,
    },
}

/// How a workspace goes whose end is not finished. With `serde`: `"archiving"` or `"removing"`, as in the live state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnfinishedEnd {
    Archiving,
    Removing,
}

fn goes_on(unfinished: Option<UnfinishedEnd>) -> String {
    let done = match unfinished {
        None => return String::new(),
        Some(UnfinishedEnd::Archiving) => "archived",
        Some(UnfinishedEnd::Removing) => "removed",
    };
    format!(
        ". It began to be {done} before, and the daemon goes on with that by itself, at the latest at its next start, \
         unless work would be lost or an agent works"
    )
}

fn still_there(worktrees: &[PathBuf]) -> String {
    if worktrees.is_empty() {
        return String::new();
    }
    let paths: Vec<_> = worktrees
        .iter()
        .map(|it| format!("`{}`", it.display()))
        .collect();
    format!(
        ". Its sessions ended, and these worktrees were not removed: {}",
        paths.join(", ")
    )
}

/// Why a workspace has the title that it had.
///
/// With `serde`: `{ "error": "title-too-long", "length": 61, "longest": 60 }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RenameWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    #[error("the record of the workspace `{workspace}` cannot be read: {reason}")]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("a title says something")]
    NoTitle,
    #[error("a title has {longest} characters at most, and this one has {length}")]
    TitleTooLong { length: usize, longest: usize },
    #[error("a title has no control character: {title:?}")]
    ControlCharacter { title: String },
    #[error("the title of the workspace `{workspace}` was not kept: {reason}")]
    NotKept {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why the record of a workspace was not dropped.
///
/// With `serde`: `{ "error": "readable", "workspace": "kp/main" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ForgetWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    #[error(
        "the record of the workspace `{workspace}` can be read: archive or remove the workspace instead"
    )]
    Readable { workspace: WorkspaceAddress },
    #[error("the record of the workspace `{workspace}` is still there: {reason}")]
    NotForgotten {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a discovered worktree or clone was not removed.
///
/// With `serde`: `{ "error": "is-clone", "path": "/git/kp/main" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RemoveWorktreeError {
    #[error("no worktree was found at `{}`", path.display())]
    UnknownWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no project, and no worktree was found there", path.display())]
    NoProject { path: PathBuf },
    /// Asking again a moment later may do.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    /// Without them, it is not known whether it is one.
    #[error("the workspaces of the project `{project}` are not known: {reason}")]
    Unavailable {
        project: ProjectName,
        reason: String,
    },
    #[error("`{}` is the workspace `{workspace}`: remove that instead", path.display())]
    IsWorkspace {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    /// The whole clone goes only when that is what is asked for.
    #[error("`{}` is a whole clone, and no worktree of one", path.display())]
    IsClone { path: PathBuf },
    #[error("`{}` is a worktree, and no clone", path.display())]
    IsNoClone { path: PathBuf },
    /// No consent covers another workspace: that one is removed first.
    #[error("the workspace `{workspace}` would go with `{}`, or lose its clone: remove that one first", path.display())]
    HoldsWorkspace {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    /// Not each of these may end, and none did. Asking again removes it, with the `id` of each in `end_sessions`.
    #[error("these sessions are in `{}`: {}", path.display(), terminals_of(sessions))]
    HoldsSessions {
        path: PathBuf,
        /// Every session there, also those that were in `end_sessions`.
        sessions: Vec<SessionThere>,
    },
    /// Nothing went. Asking again removes it, with each path of `work`, `nested`, `not_read` and `worktrees` in
    /// `lose_work`: all of them, also those that were there already.
    #[error("`{}` was not removed. {}", path.display(), to_give_up)]
    ConsentNeeded {
        path: PathBuf,
        /// What would be lost. Nothing of it is `not_found`.
        #[serde(flatten)]
        to_give_up: Box<ToGiveUp>,
    },
    #[error("`{}` was not removed: {reason}{}", path.display(), by_then(ended, *files))]
    NotRemoved {
        path: PathBuf,
        reason: String,
        /// The sessions there that ended before that. Missing when none did.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ended: Vec<SessionThere>,
        /// Missing when every file is there.
        #[serde(default, skip_serializing_if = "FilesLeft::is_all")]
        files: FilesLeft,
    },
}

/// What became of the files of a worktree or a clone that was not removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FilesLeft {
    #[default]
    All,
    /// Some may be gone. Asking again goes on.
    MaybeNotAll,
}

impl FilesLeft {
    fn is_all(&self) -> bool {
        *self == Self::All
    }
}

/// What had happened by the time that a removal failed.
fn by_then(ended: &[SessionThere], files: FilesLeft) -> String {
    let mut text = String::new();
    if !ended.is_empty() {
        text.push_str(&format!(
            ". These sessions had ended by then: {}",
            terminals_of(ended)
        ));
    }
    if files == FilesLeft::MaybeNotAll {
        text.push_str(". Some of its files may be gone: ask again to go on");
    }
    text
}

/// Why the build directories of a worktree were not cleaned.
///
/// With `serde`: `{ "error": "unknown-worktree", "path": "/git/kp/main" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum CleanBuildDirectoriesError {
    /// Only one that the live state lists is cleaned.
    #[error("no worktree was found at `{}`", path.display())]
    UnknownWorktree { path: PathBuf },
    /// Some may be gone.
    #[error("the build directories of `{}` were not all removed: {reason}", path.display())]
    NotCleaned { path: PathBuf, reason: String },
}

/// The place of a worktree of which something is not known: `reason` says why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unknown {
    pub path: PathBuf,
    pub reason: String,
}

/// What a workspace has to give up to end. A list that is empty is missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToGiveUp {
    /// Each worktree with work that would be lost.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work: Vec<WorkToLose>,
    /// Every other repository in the worktrees, by its path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested: Vec<NestedRepository>,
    /// Each worktree somewhere else that would lose its clone, because that goes too. Its files stay, and git cannot
    /// read it any more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<PathBuf>,
    /// Each that is there, and whose work could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<Unknown>,
    /// Each that was not found, and may be somewhere that cannot be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_found: Vec<Unknown>,
    /// Each that holds files and lost its `.git`, so nobody can say what is in them. It is forgotten, and they stay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_git: Vec<PathBuf>,
    /// Each session of the workspace whose agent works. A worktree or a clone that is no workspace has none here: its
    /// sessions hold it back whatever they do ([`RemoveWorktreeError::HoldsSessions`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub working: Vec<SessionThere>,
    /// Each session of the workspace that had an agent of which nothing is known now: it may work, wait, or have exited.
    /// It is no reason to refuse, so it is never here alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub may_work: Vec<SessionThere>,
}

impl ToGiveUp {
    /// The consent to lose exactly this: each path and each session that it names, and nothing else.
    pub fn consent(&self) -> Consent {
        let Self {
            work,
            nested,
            worktrees,
            not_read,
            not_found,
            without_git,
            working,
            may_work,
        } = self;
        let lose_work = work
            .iter()
            .map(|it| &it.path)
            .chain(nested.iter().map(|it| &it.path))
            .chain(worktrees)
            .chain(not_read.iter().map(|it| &it.path));
        Consent {
            lose_work: lose_work.cloned().collect(),
            forget: not_found
                .iter()
                .map(|it| &it.path)
                .chain(without_git)
                .cloned()
                .collect(),
            end_sessions: working
                .iter()
                .chain(may_work)
                .map(|it| it.id.clone())
                .collect(),
        }
    }

    /// Whether anything but the work of agents goes with it. The files that are `without_git` stay, and what was not found
    /// is forgotten: whoever finds it again has it as it was.
    pub fn loses_work(&self) -> bool {
        let Self {
            work,
            nested,
            worktrees,
            not_read,
            not_found: _,
            without_git: _,
            working: _,
            may_work: _,
        } = self;
        !(work.is_empty() && nested.is_empty() && worktrees.is_empty() && not_read.is_empty())
    }

    /// Whether everything that a workspace has to give up `now` is among this, which I agreed to. Files and commits are
    /// only counted. A [`Consent`] names paths and not what is there, so whoever asks me looks again before they send one.
    pub fn covers(&self, now: &Self) -> bool {
        let work = now.work.iter().all(|now| {
            self.work.iter().any(|it| {
                it.path == now.path
                    && now.uncommitted <= it.uncommitted
                    && now.unpushed <= it.unpushed
                    && now.only_tagged <= it.only_tagged
            })
        });
        let nested = now.nested.iter().all(|now| {
            let mut mine = self.nested.iter();
            mine.any(|it| it.path == now.path && it.work.covers(&now.work))
        });
        let among = |agreed: &[Unknown], now: &[Unknown]| {
            let mut now = now.iter();
            now.all(|now| agreed.iter().any(|it| it.path == now.path))
        };
        let sessions = now.working.iter().chain(&now.may_work).all(|now| {
            let mut agreed = self.working.iter().chain(&self.may_work);
            agreed.any(|it| it.id == now.id)
        });
        work && nested
            && sessions
            && now.worktrees.iter().all(|it| self.worktrees.contains(it))
            && among(&self.not_read, &now.not_read)
            && among(&self.not_found, &now.not_found)
            && now
                .without_git
                .iter()
                .all(|it| self.without_git.contains(it))
    }
}

impl NestedWork {
    fn covers(&self, now: &Self) -> bool {
        match (self, now) {
            (
                Self::Read {
                    uncommitted,
                    unpushed,
                    only_tagged,
                },
                Self::Read {
                    uncommitted: uncommitted_now,
                    unpushed: unpushed_now,
                    only_tagged: only_tagged_now,
                },
            ) => {
                uncommitted_now <= uncommitted
                    && unpushed_now <= unpushed
                    && only_tagged_now <= only_tagged
            }
            (Self::NotRead { .. }, Self::NotRead { .. }) => true,
            (Self::Folder { folder_of }, Self::Folder { folder_of: now }) => folder_of == now,
            (Self::Read { .. }, Self::NotRead { .. } | Self::Folder { .. })
            | (Self::NotRead { .. }, Self::Read { .. } | Self::Folder { .. })
            | (Self::Folder { .. }, Self::Read { .. } | Self::NotRead { .. }) => false,
        }
    }
}

impl fmt::Display for ToGiveUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let each = |unknown: &[Unknown]| {
            let each = unknown.iter();
            let each = each.map(|it| format!("`{}` ({})", it.path.display(), it.reason));
            each.collect::<Vec<_>>().join(" and ")
        };
        let mut needed = Vec::new();
        if !self.work.is_empty() {
            let work: Vec<_> = self.work.iter().map(WorkToLose::to_string).collect();
            needed.push(format!("Agree to lose this work: {}", work.join("; ")));
        }
        if !self.nested.is_empty() {
            needed.push(of_nested(&self.nested));
        }
        if !self.worktrees.is_empty() {
            let worktrees = self.worktrees.iter();
            let paths: Vec<_> = worktrees.map(|it| format!("`{}`", it.display())).collect();
            needed.push(format!(
                "Agree to leave these worktrees without their clone: {}",
                paths.join(", ")
            ));
        }
        if !self.not_read.is_empty() {
            let places = each(&self.not_read);
            needed.push(format!("Agree to lose what could not be read at {places}"));
        }
        if !self.not_found.is_empty() {
            let places = each(&self.not_found);
            needed.push(format!("Agree to forget what was not found at {places}"));
        }
        if !self.without_git.is_empty() {
            let paths = self.without_git.iter();
            let paths: Vec<_> = paths.map(|it| format!("`{}`", it.display())).collect();
            needed.push(format!(
                "Agree to forget these worktrees, whose `.git` is gone and whose files stay: {}",
                paths.join(", ")
            ));
        }
        if !self.working.is_empty() {
            let terminals = terminals_of(&self.working);
            needed.push(format!(
                "Agree to cut off the agents that work in {terminals}"
            ));
        }
        if !self.may_work.is_empty() {
            let terminals = terminals_of(&self.may_work);
            needed.push(format!("An agent may be working in {terminals} too"));
        }
        f.write_str(&needed.join(". "))
    }
}

/// How many nested repositories with nothing to lose are written with their paths. A build can hold hundreds.
const CLEAN_ONES_NAMED: usize = 3;

/// What the nested repositories hold: each with work, or that could not be read, and the others as a number.
fn of_nested(nested: &[NestedRepository]) -> String {
    let mut held = Vec::new();
    let mut clean = Vec::new();
    let mut folders = Vec::new();
    for NestedRepository { path, work } in nested {
        let path = path.display();
        match work {
            NestedWork::Read {
                uncommitted: 0,
                unpushed: 0,
                only_tagged: 0,
            } => clean.push(format!("`{path}`")),
            NestedWork::Read {
                uncommitted,
                unpushed,
                only_tagged,
            } => {
                let work = of_work(*uncommitted, *unpushed, *only_tagged);
                held.push(format!("`{path}` has {work}"));
            }
            NestedWork::NotRead { not_read } => {
                held.push(format!("`{path}` could not be read ({not_read})"));
            }
            NestedWork::Folder { folder_of } => {
                folders.push(format!("`{path}` of the workspace `{folder_of}`"));
            }
        }
    }
    if !clean.is_empty() {
        let more = clean.len().saturating_sub(CLEAN_ONES_NAMED);
        clean.truncate(CLEAN_ONES_NAMED);
        let named = clean.join(", ");
        held.push(match more {
            0 => format!("nothing would be lost with {named}"),
            more => format!("nothing would be lost with {named} and {more} more"),
        });
    }
    let mut needed = Vec::new();
    if !held.is_empty() {
        let held = held.join("; ");
        needed.push(format!(
            "Agree to lose these nested git repositories: {held}"
        ));
    }
    if !folders.is_empty() {
        let folders = folders.join("; ");
        needed.push(format!(
            "Agree to lose the files in these folders, which are no git repositories: {folders}"
        ));
    }
    needed.join(". ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(uncommitted: usize, unpushed: usize) -> ToGiveUp {
        ToGiveUp {
            work: vec![WorkToLose {
                path: "/git/kp/authz".into(),
                uncommitted,
                unpushed,
                only_tagged: 0,
                merged: None,
            }],
            ..ToGiveUp::default()
        }
    }

    #[test]
    fn what_came_while_i_was_asked_is_not_agreed_to() {
        let agreed = holding(2, 1);
        let vendor = |work| ToGiveUp {
            nested: vec![NestedRepository {
                path: "/git/kp/authz/vendor".into(),
                work,
            }],
            ..ToGiveUp::default()
        };
        let read = |unpushed| {
            vendor(NestedWork::Read {
                uncommitted: 0,
                unpushed,
                only_tagged: 0,
            })
        };
        let not_read = vendor(NestedWork::NotRead {
            not_read: "denied".into(),
        });

        assert!(agreed.loses_work() && not_read.loses_work());
        assert!(agreed.covers(&agreed));
        assert!(agreed.covers(&holding(1, 1)));
        assert!(agreed.covers(&ToGiveUp::default()));
        assert!(!agreed.covers(&holding(7, 1)));
        assert!(!agreed.covers(&holding(2, 2)));
        assert!(!agreed.covers(&read(0)));
        assert!(read(1).covers(&read(1)));
        assert!(!read(1).covers(&read(2)));
        assert!(not_read.covers(&not_read));
        assert!(!read(1).covers(&not_read));
        assert!(!not_read.covers(&read(0)));
        let folder = vendor(NestedWork::Folder {
            folder_of: "kp/inner".parse().expect("an address"),
        });
        assert!(folder.loses_work() && folder.covers(&folder));
        assert!(!not_read.covers(&folder) && !folder.covers(&read(0)));
    }

    #[test]
    fn what_was_not_found_is_forgotten_and_what_could_not_be_read_would_be_lost() {
        let unknown = || {
            vec![Unknown {
                path: "/git/kp/authz".into(),
                reason: "denied".to_owned(),
            }]
        };
        let not_found = ToGiveUp {
            not_found: unknown(),
            ..ToGiveUp::default()
        };
        let not_read = ToGiveUp {
            not_read: unknown(),
            ..ToGiveUp::default()
        };
        assert!(!not_found.loses_work() && not_read.loses_work());
    }

    #[test]
    fn i_agreed_to_the_sessions_that_i_was_told_of_and_to_no_other() {
        let there = |ids: &[&str]| {
            let ids = ids.iter().map(|id| SessionThere {
                id: (*id).into(),
                terminal: format!("kp/authz/{id}"),
            });
            ids.collect()
        };
        let holding = |working: &[&str], may_work: &[&str]| ToGiveUp {
            working: there(working),
            may_work: there(may_work),
            ..ToGiveUp::default()
        };
        let agreed = holding(&["claude"], &["docs"]);

        assert!(!agreed.loses_work());
        assert!(agreed.covers(&agreed));
        assert!(agreed.covers(&holding(&["docs"], &["claude"])));
        assert!(!agreed.covers(&holding(&["claude", "tests"], &[])));
        assert!(!agreed.covers(&holding(&["claude"], &["tests"])));
        let named = ["claude", "docs"].map(SessionId::from);
        assert_eq!(agreed.consent().end_sessions, named.into());
    }
}
