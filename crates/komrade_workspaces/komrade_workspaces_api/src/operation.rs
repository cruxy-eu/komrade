//! The operations of workspaces, each with its answer and its error.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{
    BranchName, FactoryName, FolderName, MachineName, Repository, WorkspaceAddress, WorkspaceName,
};
use serde::{Deserialize, Serialize};

use crate::Workspaces;
use crate::tree::Workspace;

/// Every operation of workspaces, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum WorkspacesOperation {
    StartWorkspace(StartWorkspace),
    AdoptWorktree(AdoptWorktree),
    ArchiveWorkspace(ArchiveWorkspace),
    RemoveWorkspace(RemoveWorkspace),
}

impl AnyOperation for WorkspacesOperation {
    const NAMES: &'static [&'static str] = &[
        StartWorkspace::NAME,
        AdoptWorktree::NAME,
        ArchiveWorkspace::NAME,
        RemoveWorkspace::NAME,
    ];
}

/// `start-workspace`: start a workspace in `factory`, with a worktree for each repository. Answered with the workspace
/// once its worktrees are made, which takes minutes when the machine has to clone a repository first.
///
/// `{ "operation": "start-workspace", "factory": "kp", "folders": ["0.19"], "prompt": "Fix the inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartWorkspace {
    pub factory: FactoryName,
    /// The folder it goes in, from the top. None of them need be there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderName>,
    /// What it is for: its branch is named after it, and its name too when `name` sets none.
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<WorkspaceName>,
    /// The repositories it touches. The default set of its factory when there are none here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<Repository>,
    /// The branch that its own starts from, in each repository that has it: the default branch in the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
    /// The workspace it belongs under. Without a `base`, it is stacked on the top branch of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<WorkspaceAddress>,
    #[serde(default)]
    pub placement: Placement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_session: Option<FirstSession>,
}

impl Operation for StartWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "start-workspace";
    type Answer = Workspace;
    type Error = StartWorkspaceError;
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

/// What the first session of a workspace is started with. With `serde`: `"shell"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FirstSession {
    /// My shell alone.
    Shell,
}

/// `adopt-worktree`: make the discovered worktree at `path` a workspace of the factory it is in. Answered with the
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

/// `archive-workspace`: remove the worktrees of `workspace`, and keep its branches and its record. Answered with the
/// workspace as it is then.
///
/// `{ "operation": "archive-workspace", "workspace": "komrade/fix-inbox" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveWorkspace {
    pub workspace: WorkspaceAddress,
    #[serde(default)]
    pub consent: Consent,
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
/// `{ "operation": "remove-workspace", "workspace": "komrade/fix-inbox", "consent": "to-lose-work" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveWorkspace {
    pub workspace: WorkspaceAddress,
    #[serde(default)]
    pub consent: Consent,
}

impl Operation for RemoveWorkspace {
    type Feature = Workspaces;
    const NAME: &'static str = "remove-workspace";
    type Answer = Ended;
    type Error = EndWorkspaceError;
}

/// The workspace that ended, as it is then, or as it was last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    #[serde(flatten)]
    pub workspace: Workspace,
    /// Where nothing was found of it, though it may be somewhere that cannot be read. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nothing_at: Vec<PathBuf>,
}

/// What I agree to give up for a workspace to end. It counts for one try.
///
/// With `serde`: `"nothing"`, `{ "to-forget": ["/git/kp/authz"] }` or `"to-lose-work"`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Consent {
    /// Leave the workspace as it is when work would be lost, or when a worktree is not found, and say so.
    #[default]
    Nothing,
    /// Forget the worktrees at these places, which [were not found](EndWorkspaceError::NothingFound). One that is
    /// there after all is not removed, and no work is lost.
    ToForget(BTreeSet<PathBuf>),
    /// Lose the work that [would be lost](EndWorkspaceError::WorkWouldBeLost). What is not found is forgotten too.
    ToLoseWork,
}

/// What would be lost with one worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkToLose {
    /// The worktree.
    pub path: PathBuf,
    /// How many files are changed or new, and not committed. One that git ignores does not count.
    pub uncommitted: usize,
    /// How many commits of what is checked out are on no remote.
    pub unpushed: usize,
    /// Another git repository or worktree, in a directory that git ignores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<PathBuf>,
}

impl fmt::Display for WorkToLose {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` has {} files not committed and {} commits on no remote",
            self.path.display(),
            self.uncommitted,
            self.unpushed
        )?;
        match &self.holds {
            Some(repository) => write!(
                f,
                ", and holds the git repository `{}`",
                repository.display()
            ),
            None => Ok(()),
        }
    }
}

/// Why a workspace was not started.
///
/// With `serde`: `{ "error": "name-taken", "workspace": "komrade/fix-inbox" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum StartWorkspaceError {
    #[error("there is no factory `{factory}`")]
    UnknownFactory { factory: FactoryName },
    /// Asking again a moment later may do.
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    #[error("the workspaces of the factory `{factory}` are not known: {reason}")]
    Unavailable {
        factory: FactoryName,
        reason: String,
    },
    #[error("the factory `{factory}` has no directory on the machine")]
    NoDirectory { factory: FactoryName },
    #[error("nothing can be placed on the machine `{machine}`")]
    CannotPlace { machine: MachineName },
    #[error("a workspace cannot be made in the checkout `{}`", path.display())]
    InCheckout { path: PathBuf },
    #[error("the factory `{factory}` has no repository yet")]
    NoRepository { factory: FactoryName },
    #[error("`{repository}` is no repository of the factory `{factory}`")]
    NotOfFactory {
        repository: Repository,
        factory: FactoryName,
    },
    /// The machine had no clone of one of the repositories, and could not make it. Nothing of the workspace is there.
    #[error("the machine `{machine}` could not clone with its own keys: {reason}")]
    NotCloned {
        machine: MachineName,
        reason: String,
    },
    #[error("two of the repositories would have one directory, called `{name}`")]
    SameDirectory { name: String },
    #[error("there is no workspace `{parent}` in the factory `{factory}`")]
    UnknownParent {
        parent: WorkspaceAddress,
        factory: FactoryName,
    },
    #[error("there is no branch `{branch}` to start from")]
    UnknownBase { branch: BranchName },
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
    /// Nothing of the workspace is there.
    #[error("the workspace was not started: {reason}")]
    NotStarted { reason: String },
    /// The workspace is there, and unfinished: it can be archived or removed, and the next start of the daemon tries to
    /// finish it.
    #[error("the workspace `{workspace}` is there, and is not finished: {reason}")]
    NotFinished {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a worktree was not adopted.
///
/// With `serde`: `{ "error": "no-name", "path": "/git/kp/104-control" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum AdoptWorktreeError {
    #[error("no worktree was found at `{}`", path.display())]
    UnknownWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no factory", path.display())]
    NoFactory { path: PathBuf },
    #[error("`{}` is the workspace `{workspace}` already", path.display())]
    Adopted {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    /// Asking again a moment later may do.
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    #[error("the workspaces of the factory `{factory}` are not known: {reason}")]
    Unavailable {
        factory: FactoryName,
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
}

/// Why a workspace was not archived or removed.
///
/// With `serde`: `{ "error": "work-would-be-lost", "workspace": "kp/main", "worktrees": [ … ] }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum EndWorkspaceError {
    #[error("there is no workspace `{workspace}`")]
    UnknownWorkspace { workspace: WorkspaceAddress },
    /// Asking again a moment later may do.
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    #[error("the workspaces of the factory `{factory}` are not known: {reason}")]
    Unavailable {
        factory: FactoryName,
        reason: String,
    },
    #[error("the workspace `{workspace}` is on the machine `{machine}`")]
    OnOtherMachine {
        workspace: WorkspaceAddress,
        machine: MachineName,
    },
    #[error("the factory `{factory}` has no directory on the machine")]
    NoDirectory { factory: FactoryName },
    /// Every branch of the clone would go with it.
    #[error("the workspace `{workspace}` is the clone `{}` itself", path.display())]
    IsClone {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// Nothing changed. Each worktree with such work, or that holds another repository, is in `worktrees`. Asking again
    /// to [lose it](Consent::ToLoseWork) goes ahead.
    #[error("work in the workspace `{workspace}` would be lost: {lost}", lost = listed(worktrees))]
    WorkWouldBeLost {
        workspace: WorkspaceAddress,
        worktrees: Vec<WorkToLose>,
    },
    /// Whether these worktrees are gone is not known, so the workspace stays. Asking again to
    /// [forget](Consent::ToForget) them ends it.
    #[error(
        "nothing was found of the workspace `{workspace}` at {places}. Agree to forget what is not found, and it ends \
         all the same",
        places = not_found(worktrees)
    )]
    NothingFound {
        workspace: WorkspaceAddress,
        worktrees: Vec<NotFound>,
    },
    /// Nothing changed. The worktree was to be [forgotten](Consent::ToForget), and is there after all.
    #[error(
        "the worktree `{}` of the workspace `{workspace}` is there again, so it was not forgotten: end the workspace \
         as any other",
        path.display()
    )]
    FoundAgain {
        workspace: WorkspaceAddress,
        path: PathBuf,
    },
    /// The live state says whether its end was begun, and is unfinished. Then asking again goes on, and so does the next
    /// start of the daemon.
    #[error("the workspace `{workspace}` did not end: {reason}")]
    NotEnded {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// The place of a worktree where nothing is, though it may be somewhere that cannot be read: `reason` says why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotFound {
    pub path: PathBuf,
    pub reason: String,
}

/// `worktrees` as one line, each with why it is not known whether it is gone.
fn not_found(worktrees: &[NotFound]) -> String {
    let each: Vec<_> = worktrees
        .iter()
        .map(|it| format!("`{}` ({})", it.path.display(), it.reason))
        .collect();
    each.join(" and ")
}

/// `worktrees` as one line, each with what it holds.
fn listed(worktrees: &[WorkToLose]) -> String {
    let each: Vec<_> = worktrees.iter().map(WorkToLose::to_string).collect();
    each.join("; ")
}
