//! Stating the tree: what is in every factory, each time that is something else.

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{FactoryName, WorkspaceAddress};

use super::searching::Searched;
use super::{
    Answer, Factory, Kept, NotReady, Output, Request, StartWorkspaceError, Workspaces,
    WorkspacesEvent,
};
use crate::discovered::{self, WorktreeKind};
use crate::tree::{
    Contents, FactoryStatus, FactoryTree, ListedUnreadable, ListedWorkspace, Tree, TreeSearch,
};
use crate::workspace::{Unfinished, Workspace};

impl Workspaces {
    /// Every factory with what is in it now, and the worktrees that are in none.
    pub fn tree(&self) -> Tree {
        let mut factories: Vec<_> = self
            .factories
            .iter()
            .map(|(name, factory)| FactoryTree {
                name: name.clone(),
                status: factory.status(),
                contents: Contents::default(),
            })
            .collect();
        for listed in &mut factories {
            for unreadable in self.unreadable_in(&listed.name) {
                listed
                    .contents
                    .within(&unreadable.address.folders)
                    .unreadable
                    .push(unreadable);
            }
            for workspace in self.of_factory(&listed.name) {
                listed
                    .contents
                    .within(&workspace.address.folders)
                    .workspaces
                    .push(self.listed(workspace));
            }
        }
        let mut discovered: Vec<_> = self.discovered().collect();
        discovered.sort_by(|one, other| one.worktree.path.cmp(&other.worktree.path));
        for found in discovered {
            let folders = self
                .factory_at(&found.worktree.path)
                .and_then(|(_, _, below)| discovered::folders_of(below.as_path()).ok())
                .unwrap_or_default();
            if let Some(listed) = factories.iter_mut().find(|it| it.name == found.factory) {
                listed.contents.within(&folders).discovered.push(found);
            }
        }
        let mut outside: Vec<_> = self.outside().collect();
        outside.sort_by(|one, other| one.worktree.path.cmp(&other.worktree.path));
        Tree {
            factories,
            outside,
            search: self.tree_search(),
        }
    }

    fn tree_search(&self) -> TreeSearch {
        let is_first = |factory: &Factory| {
            matches!(factory.kept, Kept::Loading) || factory.searched == Searched::NotYet
        };
        if !self.outside.is_known() || self.factories.values().any(is_first) {
            TreeSearch::First
        } else if self.outside.is_renewed() || !self.renewed.is_empty() {
            TreeSearch::Again
        } else {
            TreeSearch::Done
        }
    }

    /// The workspaces of `factory` whose records cannot be read, by their addresses.
    fn unreadable_in(&self, factory: &FactoryName) -> Vec<ListedUnreadable> {
        let Some(Factory {
            stated,
            kept: Kept::Loaded { unreadable, .. },
            ..
        }) = self.factories.get(factory)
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
        let of_factory = self
            .factories
            .get(&workspace.address.factory)
            .and_then(|factory| factory.stated.directory.as_deref())
            .filter(|_| workspace.machine == self.this_machine);
        let mut worktrees = Vec::new();
        let of_others = of_factory
            .map(|of_factory| self.premises(workspace, of_factory).of_others)
            .unwrap_or_default();
        if let Some(of_factory) = of_factory
            && workspace.may_have_worktrees()
        {
            let paths = workspace.worktrees(of_factory);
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
            directory: of_factory.map(|directory| workspace.directory.below(directory)),
            worktrees,
            of_others,
            not_finished: self.not_finished.get(&workspace.address).cloned(),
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
                            .is_some_and(|it| it.unfinished == Some(Unfinished::Making))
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
        let factories = &self.factories;
        self.not_finished.retain(|address, _| {
            let known = factories.get(&address.factory).and_then(Factory::loaded);
            // A factory that went may come back.
            known.is_none_or(|workspaces| {
                workspaces
                    .get(address)
                    .is_some_and(|it| it.unfinished.is_some() || it.is_ending())
            })
        });
    }

    /// `request` with the name of a factory wherever it has an alias of one.
    pub(super) fn by_name(&self, mut request: Request) -> Request {
        match &mut request {
            Request::Adopt { .. } | Request::Remove { .. } => {}
            Request::Start(asked) => {
                self.name_factory(&mut asked.factory);
                if let Some(parent) = &mut asked.parent {
                    self.name_factory(&mut parent.factory);
                }
            }
            Request::Propose(asked) => self.name_factory(&mut asked.factory),
            Request::ListBranches(asked) => self.name_factory(&mut asked.factory),
            Request::End { workspace, .. }
            | Request::Finish { workspace }
            | Request::Forget { workspace } => {
                self.name_factory(&mut workspace.factory);
            }
        }
        request
    }

    fn name_factory(&self, called: &mut FactoryName) {
        if self.factories.contains_key(called) {
            return;
        }
        let of_alias = self
            .factories
            .values()
            .find(|factory| factory.stated.aliases.contains(called));
        if let Some(factory) = of_alias {
            *called = factory.stated.name.clone();
        }
    }

    fn kept(&self, address: &WorkspaceAddress) -> Option<&Workspace> {
        self.factories.get(&address.factory)?.loaded()?.get(address)
    }
}

impl Factory {
    fn status(&self) -> FactoryStatus {
        match self.contents() {
            Ok(_) => FactoryStatus::Ready,
            Err(NotReady::Reading) => FactoryStatus::Reading,
            Err(NotReady::Unavailable { error }) => FactoryStatus::Unavailable { error },
        }
    }
}
