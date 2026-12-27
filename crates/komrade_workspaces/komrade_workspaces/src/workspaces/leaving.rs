//! Which workspaces are left in a factory, for whoever is to remove it, and what becomes of its clones once it is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use komrade_kernel::{FactoryName, WorkspaceAddress};

use super::searching::Searched;
use super::{Factory, Kept, Output, Request, Step, Workspaces, leave_children};
use crate::contracts::WorkspaceStoreError;
use crate::discovered::WorktreeKind;
use crate::workspace::Workspace;

/// Why it is not known which workspaces are left in a factory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LeftInError {
    /// Or it was not heard of yet.
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    #[error("the workspaces of the factory `{factory}` are not known: {error}")]
    Unavailable {
        factory: FactoryName,
        error: WorkspaceStoreError,
    },
    /// It has no name yet, or is not kept yet.
    #[error("a workspace of the factory `{factory}` is being started or adopted")]
    BeingMade { factory: FactoryName },
}

impl Workspaces {
    /// The workspaces that hold back the removal of `factory`, by its own name: each, also one whose record cannot be
    /// read, but for those that were archived, which have nothing on a disk, and those that are a clone themselves.
    /// Such a clone is only [forgotten](Workspaces::factory_removed) with its factory.
    ///
    /// # Errors
    ///
    /// [`LeftInError`] when they are not known, or none is left and one is about to be there.
    pub fn left_in(
        &self,
        factory: &FactoryName,
    ) -> Result<BTreeSet<WorkspaceAddress>, LeftInError> {
        let not_loaded = || LeftInError::NotLoaded {
            factory: factory.clone(),
        };
        let known = self.factories.get(factory).ok_or_else(not_loaded)?;
        let workspaces = match &known.kept {
            Kept::Loading => return Err(not_loaded()),
            Kept::Unavailable { error } => {
                return Err(LeftInError::Unavailable {
                    factory: factory.clone(),
                    error: error.clone(),
                });
            }
            Kept::Loaded {
                workspaces,
                unreadable,
                ..
            } => workspaces
                .values()
                .filter(|it| it.may_have_worktrees() && !self.is_clone(known, it))
                .map(|it| &it.address)
                .chain(unreadable.keys()),
        };
        let left: BTreeSet<_> = workspaces.cloned().collect();
        // Before the first search, one that is left may be a clone.
        if !left.is_empty() && known.searched == Searched::NotYet {
            return Err(not_loaded());
        }
        if left.is_empty() && self.is_to_get_one(factory) {
            return Err(LeftInError::BeingMade {
                factory: factory.clone(),
            });
        }
        Ok(left)
    }

    /// Whether `workspace`, of the factory `known`, is a clone itself, as the last search found it.
    fn is_clone(&self, known: &Factory, workspace: &Workspace) -> bool {
        let Some(directory) = known.stated.directory.as_deref() else {
            return false;
        };
        let place = workspace.directory.below(directory);
        workspace.machine == self.this_machine
            && workspace.unfinished.is_none()
            && !workspace.metadata.is_deleted()
            && !workspace.has_directory_above()
            && self
                .found
                .worktrees
                .iter()
                .any(|it| it.kind == WorktreeKind::Clone && it.path == place)
    }

    /// Forgets the workspaces of `factory` that are clones, because the factory was removed. Nothing on a disk is
    /// touched, and no session ends. Their names stay taken, but for the directory that had each.
    pub(super) fn factory_removed(&mut self, factory: &FactoryName) -> Vec<Output> {
        let Some(known) = self.factories.get(factory) else {
            return Vec::new();
        };
        let directory = known.stated.directory.as_deref().unwrap_or(Path::new(""));
        let clones: BTreeMap<_, _> = self
            .of_factory(factory)
            .filter(|it| it.may_have_worktrees() && self.is_clone(known, it))
            .map(|it| (it.address.clone(), it.directory.below(directory)))
            .collect();
        if clones.is_empty() {
            return Vec::new();
        }
        if let Some(Factory {
            kept:
                Kept::Loaded {
                    workspaces,
                    retired,
                    forgotten,
                    ..
                },
            ..
        }) = self.factories.get_mut(factory)
        {
            for clone in clones.keys() {
                workspaces.remove(clone);
                leave_children(workspaces, clone);
            }
            retired.extend(clones.keys().cloned());
            forgotten.extend(clones.clone());
        }
        self.dropping.insert(factory.clone());
        vec![Output::Drop {
            factory: factory.clone(),
            workspaces: clones,
        }]
    }

    /// The records of `factory` were dropped: when it is declared again already, it is read only now.
    pub(super) fn dropped(&mut self, factory: &FactoryName) -> Vec<Output> {
        self.dropping.remove(factory);
        let waits = self
            .factories
            .get(factory)
            .is_some_and(|known| known.kept == Kept::Loading);
        let load = waits.then(|| Output::Load {
            factory: factory.clone(),
        });
        load.into_iter().collect()
    }

    /// Whether a request makes a workspace in `factory` that is not kept yet.
    fn is_to_get_one(&self, factory: &FactoryName) -> bool {
        let made_in = match self.pending.as_ref().map(|pending| &pending.step) {
            Some(Step::Adopting(workspace)) => Some(&workspace.address.factory),
            Some(Step::Naming(starting)) => Some(&starting.asked.factory),
            Some(Step::Placing(making)) => Some(&making.workspace.address.factory),
            // The workspace of every other step is kept.
            _ => None,
        };
        let waiting = self.waiting.iter().map(|(_, request)| request);
        let held = self.held.iter().map(|held| &held.request);
        let looked_for = self.looked_for.iter().map(|it| &it.request);
        made_in == Some(factory)
            || waiting
                .chain(held)
                .chain(looked_for)
                .any(|request| self.makes_one_in(request) == Some(factory))
    }

    /// The factory that `request` makes a workspace in, when it makes one.
    fn makes_one_in<'a>(&'a self, request: &'a Request) -> Option<&'a FactoryName> {
        match request {
            Request::Adopt { path, .. } => self.factory_at(path).map(|(name, ..)| name),
            Request::Start(asked) => Some(&asked.factory),
            Request::Propose(_)
            | Request::ListBranches(_)
            | Request::End { .. }
            | Request::Finish { .. }
            | Request::Forget { .. }
            | Request::Remove { .. } => None,
        }
    }
}
