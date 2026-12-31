//! Stating the tree: what is in every project, each time that is something else.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{ProjectName, WorkspaceAddress};

use super::searching::{FoundAll, Searched};
use super::{
    AddRepository, AddRepositoryError, Answer, Kept, NotReady, Output, Project, Request,
    StartWorkspaceError, Workspaces, WorkspacesEvent,
};
use crate::discovered::{self, WorktreeKind};
use crate::tree::{
    CloneInProject, Contents, ListedUnreadable, ListedWorkspace, ProjectStatus, ProjectTree, Tree,
    TreeKnown, TreeSearch,
};
use crate::workspace::{Unfinished, Workspace};

impl Workspaces {
    /// Every project with what is in it now, and the worktrees that are in none.
    pub fn tree(&self) -> Tree {
        let mut projects: Vec<_> = self
            .projects
            .iter()
            .map(|(name, project)| ProjectTree {
                name: name.clone(),
                status: project.status(),
                contents: Contents::default(),
            })
            .collect();
        for listed in &mut projects {
            for unreadable in self.unreadable_in(&listed.name) {
                listed
                    .contents
                    .within(&unreadable.address.folders)
                    .unreadable
                    .push(unreadable);
            }
            for workspace in self.of_project(&listed.name) {
                listed
                    .contents
                    .within(&workspace.parts().address.folders)
                    .workspaces
                    .push(self.listed(workspace));
            }
        }
        let mut discovered: Vec<_> = self.discovered().collect();
        discovered.sort_by(|one, other| one.worktree.path.cmp(&other.worktree.path));
        for found in discovered {
            let folders = self
                .project_at(&found.worktree.path)
                .and_then(|(_, _, below)| discovered::folders_of(below.as_path()).ok())
                .unwrap_or_default();
            if let Some(listed) = projects.iter_mut().find(|it| it.name == found.project) {
                listed.contents.within(&folders).discovered.push(found);
            }
        }
        let mut outside: Vec<_> = self.outside().collect();
        outside.sort_by(|one, other| one.worktree.path.cmp(&other.worktree.path));
        Tree {
            projects,
            outside,
            clones: self.known_clones(),
            search: self.tree_search(),
            known: self.tree_known(),
        }
    }

    /// The clones of each project whose directory was searched whole.
    fn known_clones(&self) -> BTreeMap<ProjectName, BTreeSet<CloneInProject>> {
        let searched = self.projects.iter();
        let searched = searched.filter(|(_, project)| project.searched == Searched::Whole);
        let clones = searched.map(|(name, _)| {
            let clones = self.clones(name).map(|(path, _, origin)| CloneInProject {
                path: path.into(),
                repository: origin.repository().clone(),
            });
            (name.clone(), clones.collect())
        });
        clones.collect()
    }

    fn tree_search(&self) -> TreeSearch {
        let is_first = |project: &Project| {
            matches!(project.kept, Kept::Loading) || project.searched == Searched::NotYet
        };
        if !self.outside.is_known() || self.projects.values().any(is_first) {
            TreeSearch::First
        } else if self.outside.is_renewed() || !self.renewed.is_empty() {
            TreeSearch::Again
        } else {
            TreeSearch::Done
        }
    }

    fn tree_known(&self) -> TreeKnown {
        let loaded = |project: &Project| match project.loaded() {
            Some(_) => project.found_all,
            None => FoundAll::NotYet,
        };
        let mut places = self.projects.values().map(loaded);
        let is_missing = |found: FoundAll| match found {
            FoundAll::NotYet => true,
            FoundAll::Once => false,
        };
        match self.tree_search() {
            TreeSearch::First => TreeKnown::NotAll,
            TreeSearch::Again | TreeSearch::Done => {
                match is_missing(self.outside.found_all()) || places.any(is_missing) {
                    true => TreeKnown::WhatCouldBeRead,
                    false => TreeKnown::All,
                }
            }
        }
    }

    /// The workspaces of `project` whose records cannot be read, by their addresses.
    fn unreadable_in(&self, project: &ProjectName) -> Vec<ListedUnreadable> {
        let Some(Project {
            stated,
            kept: Kept::Loaded { unreadable, .. },
            ..
        }) = self.projects.get(project)
        else {
            return Vec::new();
        };
        let listed = unreadable.iter().map(|(address, it)| ListedUnreadable {
            address: address.clone(),
            directory: stated
                .directory
                .as_deref()
                .map(|directory| it.directory.below(directory)),
            reason: it.reason.clone(),
        });
        listed.collect()
    }

    /// `workspace` with what is known of it and not kept.
    pub fn listed(&self, workspace: &Workspace) -> ListedWorkspace {
        let of_project = self
            .projects
            .get(&workspace.parts().address.project)
            .and_then(|project| project.stated.directory.as_deref())
            .filter(|_| workspace.parts().machine == self.this_machine);
        let mut worktrees = Vec::new();
        let of_others = of_project
            .map(|of_project| self.premises(workspace, of_project).of_others)
            .unwrap_or_default();
        if let Some(of_project) = of_project
            && workspace.may_have_worktrees()
        {
            let paths = workspace.worktrees(of_project);
            worktrees.extend(
                self.found
                    .worktrees
                    .iter()
                    .filter(|it| it.kind != WorktreeKind::HalfMade && paths.contains(&it.path))
                    .cloned(),
            );
            worktrees.sort_by(|one, other| one.path.cmp(&other.path));
        }
        ListedWorkspace {
            directory: of_project.map(|directory| workspace.parts().directory.below(directory)),
            worktrees,
            of_others,
            can_join: self.can_join(workspace),
            not_finished: self.not_finished.get(&workspace.parts().address).cloned(),
            workspace: workspace.clone(),
        }
    }

    /// Says the tree when it is another one than was said last, or none was. Its moment is later than the one before, also
    /// when the clock was set back: whoever hears it may leave out what is not later than what they have.
    pub(super) fn state(&mut self, now: DateTime<Utc>) -> Option<Output> {
        let tree = self.tree();
        let as_of = match &self.stated {
            Some((stated, _)) if *stated == tree => return None,
            Some((_, last)) => now.max(*last + TimeDelta::microseconds(1)),
            None => now,
        };
        self.stated = Some((tree.clone(), as_of));
        Some(Output::Emit(WorkspacesEvent::TreeStated { tree, as_of }))
    }

    /// Holds why each workspace that `outputs` give up on is not finished, and lets go of those that are.
    pub(super) fn note_unfinished(&mut self, outputs: &[Output]) {
        for output in outputs {
            let Output::Answer { id, answer } = output else {
                continue;
            };
            self.asked_by.remove(id);
            let asked = self.asked_about.remove(id);
            let (workspace, reason) = match answer {
                Answer::Started(Err(error)) => {
                    let started = match error {
                        StartWorkspaceError::NotMade { workspace, .. }
                        | StartWorkspaceError::MadeNotKept { workspace, .. } => {
                            Some(workspace.clone())
                        }
                        _ => None,
                    };
                    let workspace = asked.or(started).filter(|workspace| {
                        self.kept(workspace)
                            .is_some_and(|it| it.parts().unfinished == Some(Unfinished::Making))
                    });
                    (workspace, error.to_string())
                }
                Answer::RepositoryAdded(Err(error)) => {
                    let added = match error {
                        AddRepositoryError::NotMade { workspace, .. }
                        | AddRepositoryError::MadeNotKept { workspace, .. } => {
                            Some(workspace.clone())
                        }
                        _ => None,
                    };
                    let workspace = asked.or(added).filter(|workspace| {
                        self.kept(workspace).is_some_and(|it| {
                            matches!(it.parts().unfinished, Some(Unfinished::Adding { .. }))
                        })
                    });
                    (workspace, error.to_string())
                }
                Answer::Ended(Err(error)) => {
                    let workspace = asked
                        .filter(|workspace| self.kept(workspace).is_some_and(Workspace::is_ending));
                    (workspace, error.to_string())
                }
                _ => continue,
            };
            if let Some(workspace) = workspace {
                self.not_finished.insert(workspace, reason);
            }
        }
        let projects = &self.projects;
        self.not_finished.retain(|address, _| {
            let known = projects.get(&address.project).and_then(Project::loaded);
            // A project that went may come back.
            known.is_none_or(|workspaces| {
                workspaces
                    .get(address)
                    .is_some_and(|it| it.parts().unfinished.is_some() || it.is_ending())
            })
        });
    }

    /// `request` with the name of a project wherever it has an alias of one.
    pub(super) fn by_name(&self, mut request: Request) -> Request {
        match &mut request {
            Request::Adopt { .. } | Request::Remove { .. } => {}
            Request::Start(asked) => {
                self.name_project(&mut asked.project);
                if let Some(parent) = &mut asked.parent {
                    self.name_project(&mut parent.project);
                }
            }
            Request::Propose(asked) => self.name_project(&mut asked.project),
            Request::ListBranches(asked) => self.name_project(&mut asked.project),
            Request::AddRepository(AddRepository { workspace, .. })
            | Request::Rename { workspace, .. }
            | Request::End { workspace, .. }
            | Request::Finish { workspace }
            | Request::Forget { workspace } => {
                self.name_project(&mut workspace.project);
            }
        }
        request
    }

    fn name_project(&self, called: &mut ProjectName) {
        if self.projects.contains_key(called) {
            return;
        }
        let of_alias = self
            .projects
            .values()
            .find(|project| project.stated.aliases.contains(called));
        if let Some(project) = of_alias {
            *called = project.stated.name.clone();
        }
    }

    pub(super) fn kept(&self, address: &WorkspaceAddress) -> Option<&Workspace> {
        self.projects.get(&address.project)?.loaded()?.get(address)
    }
}

impl Project {
    fn status(&self) -> ProjectStatus {
        match self.contents() {
            Ok(_) => ProjectStatus::Ready,
            Err(NotReady::Reading) => ProjectStatus::Reading,
            Err(NotReady::Unavailable { error }) => ProjectStatus::Unavailable { error },
        }
    }
}
