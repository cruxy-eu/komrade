//! Which workspaces are left in a factory, for whoever is to remove it.

use std::collections::BTreeSet;

use komrade_kernel::{FactoryName, WorkspaceAddress};

use super::{Kept, Request, Step, Workspaces};
use crate::contracts::WorkspaceStoreError;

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
    /// The workspaces that are left in `factory`, by its own name: each but those that were archived, which have
    /// nothing on a disk. Whether its directory can be read does not matter, because this is what was kept.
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
            Kept::Loaded { workspaces, .. } => workspaces,
        };
        let left: BTreeSet<_> = workspaces
            .values()
            .filter(|workspace| workspace.may_have_worktrees())
            .map(|workspace| workspace.address.clone())
            .collect();
        if left.is_empty() && self.is_to_get_one(factory) {
            return Err(LeftInError::BeingMade {
                factory: factory.clone(),
            });
        }
        Ok(left)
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
            Request::End { .. } | Request::Finish { .. } => None,
        }
    }
}
