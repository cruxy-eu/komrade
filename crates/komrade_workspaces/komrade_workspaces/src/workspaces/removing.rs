//! Removing what is no workspace: a worktree or a whole clone that was discovered, and the record of a workspace that
//! cannot be read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{FactoryName, SessionId, WorkspaceAddress};

use super::{
    Answer, Consent, Factory, FactoryUnavailable, ForgetWorkspaceError, Kept, Looked, NotReady,
    Output, RequestId, Step, ToGiveUp, Unknown, Workspaces, WorktreeToRemove, not_removed,
    take_out_merged, to_ask,
};
use crate::contracts::{
    CloneAt, IfWorkIsLost, MergedAt, Occupant, ReadOccupantsError, ReadWorktreeError,
    RemoveWorktreeError, VacateError, WorkAt, WorkspaceStoreError,
};
use crate::discovered::WorktreeKind;

/// What is to go. It is said by whoever asks, so that nobody loses a clone who meant a worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhatToRemove {
    /// A linked worktree. Its branch stays in its clone.
    Worktree,
    /// A whole clone, with every branch, stash and tag in it.
    Clone,
}

/// A clone that goes whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneToRemove {
    pub path: PathBuf,
    pub if_work_is_lost: IfWorkIsLost,
    /// The other repositories in it that may go with it, and its worktrees elsewhere that may lose it.
    pub named: BTreeSet<PathBuf>,
}

/// What was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub path: PathBuf,
    /// The pull request that its commits were merged with, when they were on no remote.
    pub merged: Option<u64>,
}

/// Why a worktree or a clone was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveCheckoutError {
    #[error("no worktree was found at `{}`", path.display())]
    NoWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no factory", path.display())]
    NoFactory { path: PathBuf },
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    /// It may be one of them.
    #[error("the workspaces of the factory `{factory}` are not known: {error}")]
    Unavailable {
        factory: FactoryName,
        error: FactoryUnavailable,
    },
    #[error("`{}` is the workspace `{workspace}`", path.display())]
    IsWorkspace {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    #[error("`{}` is a clone, and no worktree of one", path.display())]
    IsClone { path: PathBuf },
    #[error("`{}` is a worktree, and no clone", path.display())]
    IsNoClone { path: PathBuf },
    /// The workspace is in it, or is a worktree of the clone.
    #[error("the workspace `{workspace}` would go with `{}`, or lose its clone", path.display())]
    HoldsWorkspace {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    /// Not each of these is among what may end, and nothing ended. All of them are here, so that naming each is enough.
    #[error("something runs in `{}`: {}", path.display(), names_of(occupants))]
    Occupied {
        path: PathBuf,
        occupants: BTreeSet<Occupant>,
    },
    /// It goes when each path of these is among what may be lost.
    #[error("work would be lost with `{}`: {to_give_up}", path.display())]
    ConsentNeeded {
        path: PathBuf,
        to_give_up: Box<ToGiveUp>,
        /// The worktrees of the clone that are somewhere else.
        worktrees: BTreeSet<PathBuf>,
    },
    #[error("`{}` was not removed: {reason}", path.display())]
    NotRemoved { path: PathBuf, reason: String },
}

fn names_of(occupants: &BTreeSet<Occupant>) -> String {
    let names: Vec<_> = occupants.iter().map(|it| it.name.as_str()).collect();
    names.join(", ")
}

/// A worktree or a clone that is to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Removing {
    path: PathBuf,
    pub(super) what: WhatToRemove,
    factory: FactoryName,
    /// The directory of that factory.
    within: PathBuf,
    lose_work: BTreeSet<PathBuf>,
    /// What may end.
    end: BTreeSet<SessionId>,
    /// The worktrees elsewhere that it is the clone of, once it was read.
    worktrees: BTreeSet<PathBuf>,
    /// The commit that is checked out, and the pull request that it was merged with.
    merged: Option<(String, u64)>,
}

impl Removing {
    pub(super) fn consent(&self) -> Consent {
        Consent {
            forget: BTreeSet::new(),
            lose_work: self.lose_work.clone(),
        }
    }

    fn if_work_is_lost(&self) -> IfWorkIsLost {
        if self.lose_work.contains(&self.path) {
            IfWorkIsLost::LoseIt
        } else {
            IfWorkIsLost::Refuse
        }
    }

    /// What may be lost next to the work in it.
    fn named(&self) -> BTreeSet<PathBuf> {
        let mut named = self.lose_work.clone();
        named.remove(&self.path);
        named
    }

    fn not_removed(&self, reason: impl ToString) -> RemoveCheckoutError {
        RemoveCheckoutError::NotRemoved {
            path: self.path.clone(),
            reason: reason.to_string(),
        }
    }
}

impl Workspaces {
    /// What removing the worktree or the clone at `path` takes, when it can go.
    pub(super) fn removing(
        &self,
        path: PathBuf,
        what: WhatToRemove,
        lose_work: BTreeSet<PathBuf>,
        end: BTreeSet<SessionId>,
    ) -> Result<Removing, RemoveCheckoutError> {
        let Some((name, factory, _)) = self.factory_at(&path) else {
            return Err(RemoveCheckoutError::NoFactory { path });
        };
        factory.contents().map_err(|not_ready| match not_ready {
            NotReady::Reading => RemoveCheckoutError::NotLoaded {
                factory: name.clone(),
            },
            NotReady::Unavailable { error } => RemoveCheckoutError::Unavailable {
                factory: name.clone(),
                error,
            },
        })?;
        if let Some(workspace) = self.owner_at(&path) {
            let workspace = workspace.clone();
            return Err(RemoveCheckoutError::IsWorkspace { path, workspace });
        }
        let kind = self
            .found
            .worktrees
            .iter()
            .find(|it| it.path == path)
            .map(|it| it.kind);
        match (kind, what) {
            (Some(WorktreeKind::Clone), WhatToRemove::Clone)
            | (Some(WorktreeKind::Linked), WhatToRemove::Worktree) => {}
            (Some(WorktreeKind::Clone), WhatToRemove::Worktree) => {
                return Err(RemoveCheckoutError::IsClone { path });
            }
            (Some(WorktreeKind::Linked), WhatToRemove::Clone) => {
                return Err(RemoveCheckoutError::IsNoClone { path });
            }
            (Some(WorktreeKind::HalfMade) | None, _) => {
                return Err(match self.unread_at(&path) {
                    Some((path, reason)) => RemoveCheckoutError::NotRead {
                        path: path.into(),
                        reason: reason.into(),
                    },
                    None => RemoveCheckoutError::NoWorktree { path },
                });
            }
        }
        let removing = Removing {
            path,
            what,
            factory: name.clone(),
            within: factory.stated.directory.clone().unwrap_or_default(),
            lose_work,
            end,
            worktrees: BTreeSet::new(),
            merged: None,
        };
        let of_factory = self
            .factories
            .iter()
            .find(|(_, factory)| factory.is_in(&removing.path));
        match of_factory {
            Some((name, _)) => Err(removing.not_removed(format!(
                "the directory of the factory `{name}` would go with it"
            ))),
            None => Ok(removing),
        }
    }

    pub(super) fn read_checkout(&mut self, id: RequestId, removing: Removing) -> Output {
        let (path, within) = (removing.path.clone(), removing.within.clone());
        let output = match removing.what {
            WhatToRemove::Worktree => Output::ReadWork {
                id,
                worktrees: vec![path],
                within,
            },
            WhatToRemove::Clone => Output::ReadClone { id, path, within },
        };
        self.wait(id, Step::ReadingCheckout(removing), output)
    }

    pub(super) fn clone_read(
        &mut self,
        id: RequestId,
        read: Result<CloneAt, ReadWorktreeError>,
    ) -> Vec<Output> {
        match self.take_step(id) {
            Some(Step::ReadingCheckout(mut removing)) if removing.what == WhatToRemove::Clone => {
                let read = read.map(|CloneAt { at, worktrees }| {
                    removing.worktrees = worktrees;
                    at
                });
                vec![self.checkout_read(id, removing, Some(read))]
            }
            step => self.not_now(id, step),
        }
    }

    /// Takes what is in the checkout of `removing`.
    pub(super) fn checkout_read(
        &mut self,
        id: RequestId,
        removing: Removing,
        read: Option<Result<WorkAt, ReadWorktreeError>>,
    ) -> Output {
        let mut looked = Looked {
            known: Vec::new(),
            nested: Vec::new(),
            not_read: Vec::new(),
            not_found: Vec::new(),
        };
        match read {
            Some(Ok(mut at)) => {
                looked.nested.append(&mut at.nested);
                looked.known.push(at);
            }
            Some(Err(ReadWorktreeError::NotRead {
                path,
                reason,
                nested,
            })) => {
                looked.nested = nested;
                looked.not_read.push(Unknown { path, reason });
            }
            Some(Err(ReadWorktreeError::Stays { reason, .. })) => {
                return not_removed(id, removing.not_removed(reason));
            }
            Some(Err(ReadWorktreeError::NothingFound { path, reason })) => {
                return not_removed(id, RemoveCheckoutError::NotRead { path, reason });
            }
            None => return not_removed(id, removing.not_removed("nothing was read of it")),
        }
        let mut others = looked
            .nested
            .iter()
            .map(|it| &it.path)
            .chain(&removing.worktrees);
        if let Some(workspace) = others.find_map(|path| self.owner_at(path)) {
            let error = RemoveCheckoutError::HoldsWorkspace {
                path: removing.path,
                workspace: workspace.clone(),
            };
            return not_removed(id, error);
        }
        let (branches, merged) = to_ask(&looked.known, &removing.consent());
        if branches.is_empty() {
            return self.decide_removal(id, removing, looked, merged);
        }
        let output = Output::AskMerged { id, branches };
        self.wait(id, Step::AskingCheckout(removing, looked), output)
    }

    /// Goes on with the removal when everything that would be lost may be, and refuses it otherwise.
    pub(super) fn decide_removal(
        &mut self,
        id: RequestId,
        mut removing: Removing,
        looked: Looked,
        mut merged: BTreeMap<PathBuf, MergedAt>,
    ) -> Output {
        let Looked {
            mut known,
            nested,
            not_read,
            not_found,
        } = looked;
        removing.merged = take_out_merged(&mut known, &merged)
            .remove(&removing.path)
            .map(|merge| (merge.commit, merge.pull_request));
        known.retain(|at| !at.work.is_none());
        let mut to_lose = known
            .iter()
            .map(|at| &at.path)
            .chain(nested.iter().map(|it| &it.path))
            .chain(not_read.iter().map(|it| &it.path))
            .chain(&removing.worktrees);
        if !to_lose.all(|path| removing.lose_work.contains(path)) {
            merged.retain(|path, _| known.iter().any(|at| at.path == *path));
            let error = RemoveCheckoutError::ConsentNeeded {
                path: removing.path,
                to_give_up: Box::new(ToGiveUp {
                    work: known,
                    merged,
                    nested,
                    not_read,
                    not_found,
                }),
                worktrees: removing.worktrees,
            };
            return not_removed(id, error);
        }
        let output = Output::ReadOccupants {
            id,
            directory: removing.path.clone(),
        };
        self.wait(id, Step::CheckingCheckout(removing), output)
    }

    /// Removes it when nothing that komrade knows of runs there, and has what runs there end first when each may.
    pub(super) fn occupants_read(
        &mut self,
        id: RequestId,
        occupants: Result<BTreeSet<Occupant>, ReadOccupantsError>,
    ) -> Vec<Output> {
        let removing = match self.take_step(id) {
            Some(Step::CheckingCheckout(removing)) => removing,
            step => return self.not_now(id, step),
        };
        let occupants = match occupants {
            Ok(occupants) => occupants,
            Err(error) => return vec![not_removed(id, removing.not_removed(error))],
        };
        if occupants.is_empty() {
            return vec![self.remove_checkout(id, removing)];
        }
        if !occupants.iter().all(|it| removing.end.contains(&it.id)) {
            let error = RemoveCheckoutError::Occupied {
                path: removing.path,
                occupants,
            };
            return vec![not_removed(id, error)];
        }
        let output = Output::EndOccupants {
            id,
            directory: removing.path.clone(),
            named: occupants.into_iter().map(|it| it.id).collect(),
        };
        vec![self.wait(id, Step::ClearingCheckout(removing), output)]
    }

    pub(super) fn occupants_ended(
        &mut self,
        id: RequestId,
        ended: Result<(), VacateError>,
    ) -> Vec<Output> {
        match (self.take_step(id), ended) {
            (Some(Step::ClearingCheckout(removing)), Ok(())) => {
                vec![self.remove_checkout(id, removing)]
            }
            (Some(Step::ClearingCheckout(removing)), Err(error)) => {
                vec![not_removed(id, removing.not_removed(error))]
            }
            (step, _) => self.not_now(id, step),
        }
    }

    fn remove_checkout(&mut self, id: RequestId, removing: Removing) -> Output {
        let within = removing.within.clone();
        let output = match removing.what {
            WhatToRemove::Worktree => Output::RemoveWorktrees {
                id,
                worktrees: vec![WorktreeToRemove {
                    path: removing.path.clone(),
                    if_work_is_lost: removing.if_work_is_lost(),
                    nested: removing.named(),
                    merged_at: removing.merged.as_ref().map(|(commit, _)| commit.clone()),
                }],
                within,
                directory_above: None,
            },
            WhatToRemove::Clone => Output::RemoveClone {
                id,
                clone: CloneToRemove {
                    path: removing.path.clone(),
                    if_work_is_lost: removing.if_work_is_lost(),
                    named: removing.named(),
                },
                within,
            },
        };
        self.wait(id, Step::RemovingCheckout(removing), output)
    }

    pub(super) fn clone_removed(
        &mut self,
        id: RequestId,
        removed: Result<(), RemoveWorktreeError>,
    ) -> Vec<Output> {
        match self.take_step(id) {
            Some(Step::RemovingCheckout(removing)) if removing.what == WhatToRemove::Clone => {
                self.checkout_removed(id, removing, removed)
            }
            step => self.not_now(id, step),
        }
    }

    pub(super) fn checkout_removed(
        &mut self,
        id: RequestId,
        removing: Removing,
        removed: Result<(), RemoveWorktreeError>,
    ) -> Vec<Output> {
        self.outdate(&removing.path);
        match removed {
            Ok(()) => {}
            Err(RemoveWorktreeError::NothingFound { path, reason }) => {
                return vec![not_removed(
                    id,
                    RemoveCheckoutError::NotRead { path, reason },
                )];
            }
            Err(RemoveWorktreeError::NotRemoved { reason, .. }) => {
                return vec![not_removed(id, removing.not_removed(reason))];
            }
            Err(error) => return vec![not_removed(id, removing.not_removed(error))],
        }
        let is_gone = |path: &Path| path.starts_with(&removing.path);
        self.found.retain(|path| !is_gone(path));
        if let Some(factory) = self.factories.get_mut(&removing.factory) {
            factory.is_cleared = true;
        }
        let mut outputs = vec![Output::Answer {
            id,
            answer: Answer::Removed(Ok(Removed {
                path: removing.path,
                merged: removing.merged.map(|(_, pull_request)| pull_request),
            })),
        }];
        if removing.what == WhatToRemove::Clone {
            // Its worktrees elsewhere cannot be read any more.
            outputs.extend(self.search_all());
        }
        outputs
    }

    /// Drops the record of `workspace`, when that is one that cannot be read.
    pub(super) fn forget(&mut self, id: RequestId, workspace: WorkspaceAddress) -> Output {
        let refused = match self.factories.get(&workspace.factory).map(|it| &it.kept) {
            None => ForgetWorkspaceError::NoWorkspace { workspace },
            Some(Kept::Loading) => ForgetWorkspaceError::NotLoaded {
                factory: workspace.factory,
            },
            Some(Kept::Unavailable { error }) => ForgetWorkspaceError::Unavailable {
                factory: workspace.factory,
                error: error.clone(),
            },
            Some(Kept::Loaded { unreadable, .. }) if unreadable.contains_key(&workspace) => {
                let output = Output::Forget {
                    id,
                    workspace: workspace.clone(),
                };
                return self.wait(id, Step::Dropping(workspace), output);
            }
            Some(Kept::Loaded { workspaces, .. }) if workspaces.contains_key(&workspace) => {
                ForgetWorkspaceError::Readable { workspace }
            }
            Some(Kept::Loaded { .. }) => ForgetWorkspaceError::NoWorkspace { workspace },
        };
        Output::Answer {
            id,
            answer: Answer::Forgotten(Err(refused)),
        }
    }

    pub(super) fn record_dropped(
        &mut self,
        id: RequestId,
        workspace: WorkspaceAddress,
        forgotten: Result<(), WorkspaceStoreError>,
    ) -> Output {
        let forgotten = match forgotten {
            Ok(()) => {
                if let Some(Factory {
                    kept: Kept::Loaded { unreadable, .. },
                    ..
                }) = self.factories.get_mut(&workspace.factory)
                {
                    unreadable.remove(&workspace);
                }
                Ok(workspace)
            }
            Err(error) => Err(ForgetWorkspaceError::NotForgotten { workspace, error }),
        };
        Output::Answer {
            id,
            answer: Answer::Forgotten(forgotten),
        }
    }
}
