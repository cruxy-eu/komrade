//! What on this machine is a workspace's or a factory's, for whoever is to remove a directory that is neither.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{FactoryName, WorkspaceAddress};

use super::{Holds, Kept, Step, Workspaces};

/// The directories of this machine that go with a workspace or a factory alone, as they are now.
///
/// It is asked in one piece, so that whoever asks can follow the symbolic links in its [`paths`](Self::paths) before
/// they compare them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claimed {
    places: Vec<(WorkspaceAddress, PathBuf, Holds)>,
    factories: BTreeMap<FactoryName, PathBuf>,
    /// The factories whose workspaces are not known, each with why.
    not_known: BTreeMap<FactoryName, String>,
}

/// Why a directory does not go by itself.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HeldBack {
    #[error("it is the workspace `{workspace}`")]
    IsWorkspace { workspace: WorkspaceAddress },
    /// The workspace is in it, or is a worktree of a clone in it.
    #[error("the workspace `{workspace}` would go with it, or lose its clone")]
    HoldsWorkspace { workspace: WorkspaceAddress },
    #[error("the directory of the factory `{factory}` would go with it")]
    HoldsFactory { factory: FactoryName },
    /// It is below the directory of the factory, and may be one of its workspaces.
    #[error("whether it is a workspace of the factory `{factory}` is not known: {reason}")]
    NotKnown {
        factory: FactoryName,
        reason: String,
    },
    #[error("where `{}` really is, is not known", path.display())]
    NotResolved { path: PathBuf },
}

impl Claimed {
    /// Every path that is compared, to be resolved.
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        let places = self.places.iter().map(|(_, path, _)| path);
        places.chain(self.factories.values())
    }

    /// Whether the directory at `path` may go, and with it `others`: what is nested in it, and the worktrees elsewhere
    /// that lose their clone.
    ///
    /// `resolved` says where each of them, and each of [`paths`](Self::paths), really is.
    ///
    /// # Errors
    ///
    /// [`HeldBack`] when a workspace or a factory would go too, or when that is not known.
    pub fn may_go(
        &self,
        path: &Path,
        others: &BTreeSet<PathBuf>,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Result<(), HeldBack> {
        let real = |path: &Path| {
            resolved
                .get(path)
                .ok_or_else(|| HeldBack::NotResolved { path: path.into() })
        };
        let path = real(path)?;
        let others = others.iter().map(|other| real(other));
        let others: Vec<_> = others.collect::<Result<_, _>>()?;
        for (workspace, place, holds) in &self.places {
            let at = real(place)?;
            let workspace = || workspace.clone();
            if holds.reaches(at, path) {
                return Err(HeldBack::IsWorkspace {
                    workspace: workspace(),
                });
            }
            if at.starts_with(path) || others.iter().any(|other| holds.reaches(at, other)) {
                return Err(HeldBack::HoldsWorkspace {
                    workspace: workspace(),
                });
            }
        }
        for (factory, directory) in &self.factories {
            let directory = real(directory)?;
            if directory.starts_with(path) {
                return Err(HeldBack::HoldsFactory {
                    factory: factory.clone(),
                });
            }
            if let Some(reason) = self.not_known.get(factory)
                && (path.starts_with(directory)
                    || others.iter().any(|other| other.starts_with(directory)))
            {
                return Err(HeldBack::NotKnown {
                    factory: factory.clone(),
                    reason: reason.clone(),
                });
            }
        }
        Ok(())
    }
}

impl Workspaces {
    /// What is a workspace's or a factory's on this machine, the workspace that is being adopted among them.
    pub fn claimed(&self) -> Claimed {
        let mut places: Vec<_> = self
            .places()
            .map(|place| (place.workspace.clone(), place.path, place.holds))
            .collect();
        if let Some(Step::Adopting(workspace)) = self.pending.as_ref().map(|pending| &pending.step)
            && let Some(factory) = self.factories.get(&workspace.address.factory)
            && let Some(directory) = factory.stated.directory.as_deref()
        {
            let worktrees = workspace.worktrees(directory).into_iter();
            places.extend(worktrees.map(|path| (workspace.address.clone(), path, Holds::Itself)));
        }
        let here = || {
            self.factories.iter().filter_map(|(name, factory)| {
                Some((name, factory, factory.stated.directory.as_ref()?))
            })
        };
        Claimed {
            places,
            factories: here()
                .map(|(name, _, directory)| (name.clone(), directory.clone()))
                .collect(),
            not_known: here()
                .filter_map(|(name, factory, _)| {
                    let reason = match &factory.kept {
                        Kept::Loaded { .. } => return None,
                        Kept::Loading => "they are still being read".to_owned(),
                        Kept::Unavailable { error } => error.to_string(),
                    };
                    Some((name.clone(), reason))
                })
                .collect(),
        }
    }
}
