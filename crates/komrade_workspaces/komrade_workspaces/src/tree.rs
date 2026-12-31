//! Everything that is known of the workspaces of a hub, as one tree.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_kernel::{FolderName, ProjectName, Repository, WorkspaceAddress};

use crate::discovered::{Discovered, FoundWorktree, OutsideWorktree};
use crate::workspace::Workspace;
use crate::workspaces::ProjectUnavailable;

/// Every project with what is in it, and the worktrees that are in none.
///
/// It is always whole, so the last one says everything that any before it said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    /// By name.
    pub projects: Vec<ProjectTree>,
    /// The worktrees below the directory of no project, by path.
    pub outside: Vec<OutsideWorktree>,
    /// Every clone and worktree that has a repository, by the project whose directory it is in, also those that
    /// [`projects`](Self::projects) does not list, as a bare clone. A project whose directory was not searched yet, or
    /// could not be, is not in it: nobody knows what is there.
    pub clones: BTreeMap<ProjectName, BTreeSet<CloneInProject>>,
    pub search: TreeSearch,
    pub known: TreeKnown,
}

/// A clone, or a worktree of one, in the directory of a project.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CloneInProject {
    pub path: PathBuf,
    /// The one that the `origin` of the clone names.
    pub repository: Repository,
}

/// How far the search is that found what a [`Tree`] lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TreeSearch {
    /// Some of it was never searched to the end, so something that is there may be missing.
    First,
    /// Somebody began to look, and it is searched again for them: what is listed may have gone, and what is new is
    /// missing.
    Again,
    #[default]
    Done,
}

/// Whether a [`Tree`] lists, or did since the daemon started, everything that is there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TreeKnown {
    /// The first search of some of it goes on, so something that is missing may be there.
    #[default]
    NotAll,
    /// Every first search is over, and some of it could not be read: only what is there may be missing.
    WhatCouldBeRead,
    All,
}

/// One project, with everything in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectTree {
    pub name: ProjectName,
    pub status: ProjectStatus,
    pub contents: Contents,
}

/// How much is known of a project. What is missing from one that is not [ready](Self::Ready) may be there all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectStatus {
    /// Its workspaces are being read, or its directory was not searched yet.
    Reading,
    Ready,
    /// What was kept of it could not be read, or its directory. What is listed of it is what was known last.
    Unavailable {
        error: ProjectUnavailable,
    },
}

/// What is directly in a project, or in one folder of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    /// By name, the archived ones among them.
    pub workspaces: Vec<ListedWorkspace>,
    /// By path. One whose directories give no names of folders is in the project itself.
    pub discovered: Vec<Discovered>,
    /// The workspaces whose records cannot be read, by name.
    pub unreadable: Vec<ListedUnreadable>,
    /// By name. None is empty.
    pub folders: Vec<Folder>,
}

/// A folder of a project, with everything in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub name: FolderName,
    pub contents: Contents,
}

/// A workspace, with what is known of it and not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedWorkspace {
    pub workspace: Workspace,
    /// Where it is on this machine. None when it is on another, or its project has no directory here.
    pub directory: Option<PathBuf>,
    /// What the last search found where its worktrees are.
    pub worktrees: Vec<FoundWorktree>,
    /// The checkouts where it is that are [somebody else's](crate::Premises::of_others).
    pub of_others: Vec<PathBuf>,
    /// The repositories of its project that can [join](crate::AddRepository) it now, by their names.
    pub can_join: Vec<Repository>,
    /// Why the last try did not finish what is [unfinished](Workspace::unfinished) of it. A daemon that starts knows of
    /// none.
    pub not_finished: Option<String>,
}

/// A workspace whose record cannot be read, with where it is on this machine: none when its project has no directory
/// here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedUnreadable {
    pub address: WorkspaceAddress,
    pub directory: Option<PathBuf>,
    pub reason: String,
}

impl Contents {
    /// What is in the folder `folders`, from the top, which is there from now on.
    pub(crate) fn within(&mut self, folders: &[FolderName]) -> &mut Contents {
        let Some((first, rest)) = folders.split_first() else {
            return self;
        };
        let at = match self
            .folders
            .binary_search_by(|folder| folder.name.cmp(first))
        {
            Ok(at) => at,
            Err(at) => {
                let folder = Folder {
                    name: first.clone(),
                    contents: Contents::default(),
                };
                self.folders.insert(at, folder);
                at
            }
        };
        self.folders[at].contents.within(rest)
    }
}
