//! Removing what is no workspace: a worktree or a whole clone that was discovered, and the record of a workspace that
//! cannot be read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{ProjectName, SessionId, WorkspaceAddress};

use super::claimed::HeldBack;
use super::{
    Answer, Consent, Declared, ForgetWorkspaceError, Kept, Looked, NotLoaded, NotReady, Output,
    Project, ProjectUnavailable, RequestId, Step, ToGiveUp, Unknown, Workspaces, WorkspacesEvent,
    WorktreeToRemove, not_removed, take_out_merged, to_ask,
};
use crate::contracts::{
    EndOccupantsError, IfWorkIsLost, LeftBehind, MergedAt, Occupant, ReadOccupantsError,
    ReadWorktreeError, RemoveWorktreeError, WorkAt, WorkspaceStoreError,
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
    /// What is still on the disk of a clone.
    pub left: Option<LeftBehind>,
}

/// What became of the files of a worktree or a clone that was not removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesLeft {
    All,
    /// Some may be gone. Asking again goes on.
    MaybeNotAll,
}

/// Why a worktree or a clone was not removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoveCheckoutError {
    #[error("no worktree was found at `{}`", path.display())]
    NoWorktree { path: PathBuf },
    /// It may be there: `path` is it, or a directory around it.
    #[error("`{}` cannot be read: {reason}", path.display())]
    NotRead { path: PathBuf, reason: String },
    #[error("`{}` is below the directory of no project, and no worktree was found there", path.display())]
    NoProject { path: PathBuf },
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    /// It may be one of them.
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: ProjectUnavailable,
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
    },
    #[error("`{}` was not removed: {reason}{}", path.display(), by_then(ended, *files))]
    NotRemoved {
        path: PathBuf,
        reason: String,
        /// What ran there and ended before that.
        ended: BTreeSet<Occupant>,
        files: FilesLeft,
    },
}

fn not_ready_to_remove(project: &ProjectName, not_ready: NotReady) -> RemoveCheckoutError {
    let project = project.clone();
    match not_ready {
        NotReady::Reading => RemoveCheckoutError::NotLoaded { project },
        NotReady::Unavailable { error } => RemoveCheckoutError::Unavailable { project, error },
    }
}

/// What had happened by the time that a removal failed.
fn by_then(ended: &BTreeSet<Occupant>, files: FilesLeft) -> String {
    let mut text = String::new();
    if !ended.is_empty() {
        text.push_str(&format!("; these had ended by then: {}", names_of(ended)));
    }
    if files == FilesLeft::MaybeNotAll {
        text.push_str("; some of its files may be gone");
    }
    text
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
    /// None when it is in none.
    project: Option<ProjectName>,
    /// The directory of that project, or of its configured project.
    within: PathBuf,
    lose_work: BTreeSet<PathBuf>,
    /// What may end.
    end: BTreeSet<SessionId>,
    /// What ran there and ended.
    ended: BTreeSet<Occupant>,
    /// The commit that is checked out, and the pull request that it was merged with.
    merged: Option<(String, u64)>,
    /// The projects that were declared when it was looked at what is in it.
    declared: Declared,
}

impl Removing {
    pub(super) fn consent(&self) -> Consent {
        Consent {
            lose_work: self.lose_work.clone(),
            ..Consent::default()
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
            ended: self.ended.clone(),
            files: FilesLeft::All,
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
        let (project, within, kind) = match self.project_at(&path) {
            Some((name, project, _)) => {
                let contents = project.contents();
                contents.map_err(|not_ready| not_ready_to_remove(name, not_ready))?;
                let mut found = self.found.worktrees.iter();
                let within = project.stated.directory.clone().unwrap_or_default();
                let kind = found.find(|it| it.path == path).map(|it| it.kind);
                (Some(name.clone()), within, kind)
            }
            None => {
                let Some(outside) = self.outside().find(|it| it.worktree.path == path) else {
                    return Err(RemoveCheckoutError::NoProject { path });
                };
                (None, outside.within(), Some(outside.worktree.kind))
            }
        };
        self.every_project_is_loaded()?;
        if let Some(workspace) = self.owner_at(&path) {
            let workspace = workspace.clone();
            return Err(RemoveCheckoutError::IsWorkspace { path, workspace });
        }
        match (kind, what) {
            (Some(WorktreeKind::Clone), WhatToRemove::Clone)
            | (Some(WorktreeKind::Linked | WorktreeKind::HalfRemoved), WhatToRemove::Worktree) => {}
            (Some(WorktreeKind::Clone), WhatToRemove::Worktree) => {
                return Err(RemoveCheckoutError::IsClone { path });
            }
            (Some(WorktreeKind::Linked | WorktreeKind::HalfRemoved), WhatToRemove::Clone) => {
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
        Ok(Removing {
            path,
            what,
            project,
            within,
            lose_work,
            end,
            ended: BTreeSet::new(),
            merged: None,
            declared: Declared::new(),
        })
    }

    /// Each project of which it is not known what it keeps, so that nobody knows which worktrees are its workspaces. One
    /// with no directory on this machine has none here.
    pub(super) fn not_loaded(&self) -> impl Iterator<Item = NotLoaded> {
        self.projects.iter().filter_map(|(name, project)| {
            let directory = project.stated.directory.as_deref()?;
            let not_ready = match &project.kept {
                Kept::Loaded { .. } => return None,
                Kept::Loading => NotReady::Reading,
                Kept::Unavailable { error } => NotReady::Unavailable {
                    error: ProjectUnavailable::NotKept {
                        error: error.clone(),
                    },
                },
            };
            Some(NotLoaded {
                project: name.clone(),
                directory: directory.to_path_buf(),
                why: not_ready,
            })
        })
    }

    /// The projects that are declared now.
    pub(super) fn declared(&self) -> Declared {
        let here = self.projects.iter().filter_map(|(name, project)| {
            let directory = project.stated.directory.as_ref()?;
            Some((name.clone(), directory.clone()))
        });
        here.collect()
    }

    /// Whether no project was declared since those of `declared` were, wherever it is. Its folders may be in what goes,
    /// and nobody looked for them.
    ///
    /// # Errors
    ///
    /// The reason why nothing goes then.
    pub(super) fn declared_since(&self, declared: &Declared) -> Result<(), String> {
        let mut now = self.declared().into_iter();
        let since = now.find(|(name, directory)| declared.get(name) != Some(directory));
        since.map_or(Ok(()), |(project, _)| {
            Err(format!(
                "the project `{project}` was declared only after komrade looked at what is in there, so ask again"
            ))
        })
    }

    fn every_project_is_loaded(&self) -> Result<(), RemoveCheckoutError> {
        self.not_loaded()
            .next()
            .map_or(Ok(()), |it| Err(not_ready_to_remove(&it.project, it.why)))
    }

    pub(super) fn read_checkout(&mut self, id: RequestId, mut removing: Removing) -> Output {
        removing.declared = self.declared();
        let (path, within) = (removing.path.clone(), removing.within.clone());
        let places = self.claimed().places();
        let output = match removing.what {
            WhatToRemove::Worktree => Output::ReadWork {
                id,
                worktrees: vec![path],
                within,
                places,
            },
            WhatToRemove::Clone => Output::ReadClone {
                id,
                path,
                within,
                places,
            },
        };
        self.wait(id, Step::ReadingCheckout(removing), output)
    }

    pub(super) fn clone_read(
        &mut self,
        id: RequestId,
        read: Result<WorkAt, ReadWorktreeError>,
    ) -> Vec<Output> {
        match self.take_step(id) {
            Some(Step::ReadingCheckout(removing)) if removing.what == WhatToRemove::Clone => {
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
            worktrees: BTreeSet::new(),
            not_read: Vec::new(),
            not_found: Vec::new(),
            without_git: BTreeSet::new(),
        };
        match read {
            Some(Ok(mut at)) => {
                looked.nested.append(&mut at.nested);
                looked.worktrees.append(&mut at.worktrees);
                looked.known.push(at);
            }
            Some(Err(ReadWorktreeError::NotRead {
                path,
                reason,
                nested,
                worktrees,
            })) => {
                looked.nested = nested;
                looked.worktrees = worktrees;
                looked.not_read.push(Unknown { path, reason });
            }
            Some(Err(ReadWorktreeError::Stays { reason, .. })) => {
                return not_removed(id, removing.not_removed(reason));
            }
            Some(Err(ReadWorktreeError::NothingFound { path, reason })) => {
                return not_removed(id, RemoveCheckoutError::NotRead { path, reason });
            }
            Some(Err(error @ ReadWorktreeError::WithoutGit { .. })) => {
                return not_removed(id, removing.not_removed(error));
            }
            None => return not_removed(id, removing.not_removed("nothing was read of it")),
        }
        let mut paths: BTreeSet<_> = self.claimed().paths().cloned().collect();
        paths.extend(looked.nested.iter().map(|it| it.path.clone()));
        paths.extend(looked.worktrees.iter().cloned());
        paths.insert(removing.path.clone());
        let output = Output::Resolve { id, paths };
        self.wait(id, Step::ResolvingCheckout(removing, looked), output)
    }

    /// Goes on when no workspace and no project is where something would go, or lose its clone.
    pub(super) fn paths_resolved(
        &mut self,
        id: RequestId,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Vec<Output> {
        let (removing, looked) = match self.take_step(id) {
            Some(Step::ResolvingCheckout(removing, looked)) => (removing, looked),
            Some(Step::Resolving(ending, looked)) => {
                return self.go_on_ending(id, ending, looked, resolved);
            }
            step => return self.not_now(id, step),
        };
        if let Err(error) = self.may_go(&removing, &looked, resolved) {
            return vec![not_removed(id, error)];
        }
        let (branches, merged) = to_ask(&looked.known, &removing.consent());
        if branches.is_empty() {
            return vec![self.decide_removal(id, removing, looked, merged)];
        }
        let output = Output::AskMerged { id, branches };
        vec![self.wait(id, Step::AskingCheckout(removing, looked), output)]
    }

    /// Whether nothing of a workspace, and no project, is in the way of `removing`, by where each path really is.
    fn may_go(
        &self,
        removing: &Removing,
        looked: &Looked,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Result<(), RemoveCheckoutError> {
        // One may have come since the request did.
        self.every_project_is_loaded()?;
        let path = removing.path.clone();
        self.claimed()
            .may_go(&removing.path, &looked.nested, &looked.worktrees, resolved)
            .map_err(|held_back| match held_back {
                HeldBack::IsWorkspace { workspace } => {
                    RemoveCheckoutError::IsWorkspace { path, workspace }
                }
                HeldBack::HoldsWorkspace { workspace } => {
                    RemoveCheckoutError::HoldsWorkspace { path, workspace }
                }
                other => removing.not_removed(other.to_string()),
            })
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
            worktrees,
            not_read,
            not_found,
            without_git,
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
            .chain(&worktrees);
        if !to_lose.all(|path| removing.lose_work.contains(path)) {
            merged.retain(|path, _| known.iter().any(|at| at.path == *path));
            let error = RemoveCheckoutError::ConsentNeeded {
                path: removing.path,
                to_give_up: Box::new(ToGiveUp {
                    work: known,
                    merged,
                    nested,
                    worktrees,
                    not_read,
                    not_found,
                    without_git,
                    ..ToGiveUp::default()
                }),
            };
            return not_removed(id, error);
        }
        let output = Output::ReadOccupants {
            id,
            directory: removing.path.clone(),
        };
        self.wait(id, Step::CheckingCheckout(removing), output)
    }

    /// Removes the checkout when nothing that komrade knows of runs there, and has what runs there end first when each
    /// may.
    pub(super) fn occupants_read(
        &mut self,
        id: RequestId,
        occupants: Result<BTreeSet<Occupant>, ReadOccupantsError>,
    ) -> Vec<Output> {
        let mut removing = match self.take_step(id) {
            Some(Step::CheckingCheckout(removing)) => removing,
            Some(Step::RecountingCheckout { removing, reason }) => {
                return vec![not_removed(id, recounted(removing, reason, occupants))];
            }
            step => return self.not_now(id, step),
        };
        if let Err(reason) = self.declared_since(&removing.declared) {
            return vec![not_removed(id, removing.not_removed(reason))];
        }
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
            asked_by: self.who_asked(id),
            directory: removing.path.clone(),
            named: occupants.iter().map(|it| it.id.clone()).collect(),
        };
        removing.ended = occupants;
        vec![self.wait(id, Step::ClearingCheckout(removing), output)]
    }

    pub(super) fn occupants_ended(
        &mut self,
        id: RequestId,
        ended: Result<(), EndOccupantsError>,
    ) -> Vec<Output> {
        match (self.take_step(id), ended) {
            (Some(Step::ClearingCheckout(removing)), Ok(())) => {
                vec![match self.declared_since(&removing.declared) {
                    Ok(()) => self.remove_checkout(id, removing),
                    Err(reason) => not_removed(id, removing.not_removed(reason)),
                }]
            }
            (Some(Step::ClearingCheckout(removing)), Err(EndOccupantsError { reason })) => {
                let output = Output::ReadOccupants {
                    id,
                    directory: removing.path.clone(),
                };
                vec![self.wait(id, Step::RecountingCheckout { removing, reason }, output)]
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
                    named: removing.named(),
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
        removed: Result<Option<LeftBehind>, RemoveWorktreeError>,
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
        removed: Result<Option<LeftBehind>, RemoveWorktreeError>,
    ) -> Vec<Output> {
        self.outdate(&removing.path);
        let left = match removed {
            Ok(left) => left,
            Err(RemoveWorktreeError::NothingFound { path, reason })
                if removing.ended.is_empty() =>
            {
                return vec![not_removed(
                    id,
                    RemoveCheckoutError::NotRead { path, reason },
                )];
            }
            Err(RemoveWorktreeError::NotRemoved { reason, .. }) => {
                return vec![not_removed(id, removing.not_removed(reason))];
            }
            Err(RemoveWorktreeError::GitAtWork { .. }) => {
                let reason = RemoveWorktreeError::GIT_AT_WORK;
                return vec![not_removed(id, removing.not_removed(reason))];
            }
            Err(RemoveWorktreeError::HalfRemoved { path, reason }) => {
                let error = RemoveCheckoutError::NotRemoved {
                    path,
                    reason,
                    ended: removing.ended,
                    files: FilesLeft::MaybeNotAll,
                };
                return vec![not_removed(id, error)];
            }
            Err(error) => return vec![not_removed(id, removing.not_removed(error))],
        };
        let is_gone = |path: &Path| path.starts_with(&removing.path);
        self.found.retain(|path| !is_gone(path));
        self.outside.is_gone(&removing.path);
        let project = removing.project.as_ref();
        if let Some(project) = project.and_then(|name| self.projects.get_mut(name)) {
            project.is_cleared = true;
        }
        let mut outputs = vec![
            Output::Emit(WorkspacesEvent::CheckoutRemoved {
                path: removing.path.clone(),
            }),
            Output::Answer {
                id,
                answer: Answer::Removed(Ok(Removed {
                    path: removing.path,
                    merged: removing.merged.map(|(_, pull_request)| pull_request),
                    left,
                })),
            },
        ];
        if removing.what == WhatToRemove::Clone {
            // Its worktrees elsewhere cannot be read any more.
            outputs.extend(self.search_all());
        }
        outputs
    }

    /// Drops the record of `workspace`, when that is one that cannot be read.
    pub(super) fn forget(&mut self, id: RequestId, workspace: WorkspaceAddress) -> Output {
        let refused = match self.projects.get(&workspace.project).map(|it| &it.kept) {
            None => ForgetWorkspaceError::NoWorkspace { workspace },
            Some(Kept::Loading) => ForgetWorkspaceError::NotLoaded {
                project: workspace.project,
            },
            Some(Kept::Unavailable { error }) => ForgetWorkspaceError::Unavailable {
                project: workspace.project,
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
                if let Some(Project {
                    kept: Kept::Loaded { unreadable, .. },
                    ..
                }) = self.projects.get_mut(&workspace.project)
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

/// Why `removing` stays, when something did not end for `reason`, and `still_there` runs there after that.
fn recounted(
    mut removing: Removing,
    mut reason: String,
    still_there: Result<BTreeSet<Occupant>, ReadOccupantsError>,
) -> RemoveCheckoutError {
    match still_there {
        Ok(still_there) => removing
            .ended
            .retain(|ended| !still_there.iter().any(|it| it.id == ended.id)),
        Err(error) => {
            removing.ended.clear();
            reason.push_str(&format!("; what ended by then is not known: {error}"));
        }
    }
    removing.not_removed(reason)
}
