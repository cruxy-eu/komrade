//! The live state of workspaces: every project with its folders, its workspaces and what was discovered in it.

use std::path::PathBuf;

use komrade_kernel::{
    BranchName, FolderName, MachineName, ProjectName, Repository, WorkspaceAddress,
};
use serde::{Deserialize, Serialize};

use crate::operation::{FirstSession, Placement};

/// A moment, in UTC. With `serde`, it is RFC 3339: `"2026-12-22T09:00:00Z"`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// Every project that the daemon is the hub of, and the worktrees of its machine that are in none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    /// By name.
    pub projects: Vec<ProjectTree>,
    /// The worktrees below the directory of no project, by path. They cannot be adopted. They are looked for in the
    /// directories of `[projects]` and in the repositories that sessions live in, and leave with `[projects]`.
    pub outside: Vec<OutsideWorktree>,
    /// Missing when it is done.
    #[serde(default, skip_serializing_if = "TreeSearch::is_done")]
    pub search: TreeSearch,
}

/// How far the search is that found what a tree lists. With `serde`: `"first"`, `"again"` or `"done"`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TreeSearch {
    /// The daemon did not search everything yet since it started, or since a project was declared: a worktree that is
    /// not listed may be there.
    First,
    /// Somebody began to follow the tree, so it is searched again. What is listed was found before.
    Again,
    #[default]
    Done,
}

impl TreeSearch {
    fn is_done(&self) -> bool {
        *self == Self::Done
    }
}

/// One project, with everything in it. What a project is, its aliases and its directory, the feature `fleet` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTree {
    pub name: ProjectName,
    /// Whether what is listed is everything.
    #[serde(flatten)]
    pub status: ProjectStatus,
    /// What is in it and in none of its folders, and those folders.
    #[serde(flatten)]
    pub contents: Contents,
}

/// How much is known of a project.
///
/// With `serde`, its `status` key names it, beside the `name` of the project:
/// `"status": "unavailable", "reason": "the disk is full"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ProjectStatus {
    /// Its workspaces are being read, or its directory is searched for the first time. A workspace may be missing, or
    /// its worktrees, which says nothing yet.
    Reading,
    /// Everything that was kept and found is listed.
    Ready,
    /// What was kept of it cannot be read, or its directory cannot be, or that is empty and had something: its disk may
    /// be missing. None can be started.
    Unavailable { reason: String },
}

/// What is directly in a project, or in one folder of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
    /// By name. A child is listed where its own address says, which may be another folder than its parent's.
    pub workspaces: Vec<Workspace>,
    /// The worktrees that are no workspace, by path.
    pub discovered: Vec<Discovered>,
    /// The workspaces whose records cannot be read, by name. Missing when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<UnreadableWorkspace>,
    /// By name. None is empty.
    pub folders: Vec<Folder>,
}

/// A folder of a project, with everything in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub name: FolderName,
    #[serde(flatten)]
    pub contents: Contents,
}

/// A workspace: what was kept of it, and the worktrees that were found of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// Its identity: `kp/0.19/main`.
    pub address: WorkspaceAddress,
    /// When it was started or adopted, which tells it from one that had its address before. Missing on one that was
    /// kept before this was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed_at: Option<Timestamp>,
    /// What it is called in a list.
    pub title: String,
    /// What it was started with. Missing on an adopted one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// What it asked for.
    pub placement: Placement,
    /// The machine it is bound to.
    pub machine: MachineName,
    /// Where it is on that machine. Missing when its project has no directory there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<WorkspaceAddress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_session: Option<FirstSession>,
    /// The repositories it touches. None when its clone names no repository.
    pub repositories: Vec<WorkspaceRepository>,
    /// The other repositories of its project that `add-repository` can add to it now. Missing when there is none: also
    /// when its directory is a worktree itself, once it was archived, and while its worktrees are being made or removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub can_join: Vec<Repository>,
    /// What was found at the places of its worktrees. One that I deleted by hand is not here.
    pub worktrees: Vec<Worktree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<Timestamp>,
    /// What its machine still has to do to its worktrees. Missing when they are as they should be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished: Option<Unfinished>,
}

/// A workspace whose record cannot be read. Its name is taken, and its directory and its sessions are left alone.
/// `forget-workspace` drops the record.
///
/// With `serde`: `{ "address": "kp/main", "directory": "/git/kp/main", "reason": "…" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadableWorkspace {
    pub address: WorkspaceAddress,
    /// Where it is, or most likely is when its record does not even say that. Missing when its project has no directory
    /// on the machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
    /// Why its record cannot be read.
    pub reason: String,
}

/// A repository that a workspace touches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRepository {
    pub repository: Repository,
    /// Its stack in the workspace, the lowest first.
    pub branches: Vec<BranchName>,
    /// The branch that the lowest one was started from. Missing when that was the default branch, or is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
}

/// What a machine began to do to the worktrees of a workspace.
///
/// `{ "work": "making" }` while it is at it, or before it took up what was cut off, and
/// `{ "work": "removing", "reason": "…" }` once it could not finish it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unfinished {
    pub work: UnfinishedWork,
    /// Why the last try did not finish it. The next start of the daemon tries it once more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What is being done to the worktrees of a workspace. With `serde`: `"making"`, `"archiving"` or `"removing"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnfinishedWork {
    /// They are made, or the one of a repository that joins the workspace is.
    Making,
    /// They are removed, and the workspace stays, archived.
    Archiving,
    /// They are removed, and the workspace goes.
    Removing,
}

/// A worktree on the daemon's machine, as git says it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub path: PathBuf,
    pub kind: WorktreeKind,
    /// Missing when its clone has no remote that names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
    /// What it has checked out, or the branch that is rebased in it. Missing when HEAD is detached for anything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
}

/// A worktree in no project. With `serde`, its keys are those of the worktree, and `configured_project` when it is in
/// one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideWorktree {
    #[serde(flatten)]
    pub worktree: Worktree,
    /// Missing when it is in none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_project: Option<InConfiguredProject>,
}

/// The directory of a configured project, one of `[projects]`, that a worktree is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InConfiguredProject {
    /// What the directory is called: `gmq`, or `cruxy/komrade` where a `*` matched `komrade`.
    pub name: String,
    /// What it is called under each alias of the configured project: `cx/komrade`.
    pub aliases: Vec<String>,
    pub directory: PathBuf,
}

/// What a worktree is to its clone. With `serde`: `"clone"` or `"linked"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeKind {
    /// The main checkout, the clone itself.
    Clone,
    Linked,
}

/// A worktree in a project that is no workspace. I may adopt it by its path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discovered {
    #[serde(flatten)]
    pub worktree: Worktree,
    /// The address it gets when I set no name. It may be taken, and is then refused. Missing when its directories give
    /// no names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed: Option<WorkspaceAddress>,
}

/// What one part of the tree is now.
///
/// `{ "change": "project-changed", "project": { … } }`, `{ "change": "project-removed", "name": "gmq" }`,
/// `{ "change": "outside-changed", "worktrees": [ … ] }` or `{ "change": "search-changed", "search": "done" }`.
/// A change says the whole of its part, so one that repeats what a client holds changes nothing when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum TreeChange {
    /// The project was declared, or something in it changed, and it is now `project`.
    ProjectChanged { project: ProjectTree },
    /// The project `name` is not in the tree any more.
    ProjectRemoved { name: ProjectName },
    /// The worktrees that are in no project are now `worktrees`.
    OutsideChanged { worktrees: Vec<OutsideWorktree> },
    /// The search is now this far. It comes after everything that was found.
    SearchChanged { search: TreeSearch },
}

impl Tree {
    /// The changes that make this tree `later`: one for each project that is another one, one for each that went,
    /// one for the worktrees in no project, and the search last.
    pub fn changes_to(&self, later: &Tree) -> Vec<TreeChange> {
        let changed = later
            .projects
            .iter()
            .filter(|project| !self.projects.contains(project))
            .map(|project| TreeChange::ProjectChanged {
                project: project.clone(),
            });
        let removed = self
            .projects
            .iter()
            .filter(|project| !later.projects.iter().any(|held| held.name == project.name))
            .map(|project| TreeChange::ProjectRemoved {
                name: project.name.clone(),
            });
        let outside = (self.outside != later.outside).then(|| TreeChange::OutsideChanged {
            worktrees: later.outside.clone(),
        });
        let search = (self.search != later.search).then_some(TreeChange::SearchChanged {
            search: later.search,
        });
        changed
            .chain(removed)
            .chain(outside)
            .chain(search)
            .collect()
    }

    /// The tree with `change` applied, its projects kept by name.
    pub fn apply(&mut self, change: TreeChange) {
        match change {
            TreeChange::ProjectChanged { project } => {
                match self
                    .projects
                    .binary_search_by(|held| held.name.cmp(&project.name))
                {
                    Ok(at) => self.projects[at] = project,
                    Err(at) => self.projects.insert(at, project),
                }
            }
            TreeChange::ProjectRemoved { name } => {
                self.projects.retain(|project| project.name != name);
            }
            TreeChange::OutsideChanged { worktrees } => self.outside = worktrees,
            TreeChange::SearchChanged { search } => self.search = search,
        }
    }
}
