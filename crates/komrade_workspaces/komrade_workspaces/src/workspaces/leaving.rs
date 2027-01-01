//! Which workspaces are left in a project, for whoever is to remove it, and what becomes of its clones once it is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{ProjectName, WorkspaceAddress};

use super::searching::Searched;
use super::{Kept, Output, Project, Request, Step, Workspaces, leave_children};
use crate::contracts::{ForgottenClone, WorkspaceStoreError};
use crate::discovered::WorktreeKind;
use crate::workspace::Workspace;

/// Why it is not known which workspaces are left in a project.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LeftInError {
    /// Or it was not heard of yet.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: WorkspaceStoreError,
    },
    /// Some are left, and none of them can end while its directory, or one around it, cannot be read.
    #[error(
        "`{}` cannot be read: {reason}. Nothing in the project ends while that is so. Bring its directory back with a \
         clone in it, or give it another one that has a clone, with `komrade project set {project} --dir <path>`. It \
         is searched again within five minutes. Then archive or remove its workspaces",
        path.display()
    )]
    NotSearched {
        project: ProjectName,
        path: PathBuf,
        reason: String,
    },
    /// It has no name yet, or is not kept yet, or is being kept with another title.
    #[error("a workspace of the project `{project}` is being started, adopted or renamed")]
    BeingMade { project: ProjectName },
}

impl Workspaces {
    /// The workspaces that hold back the removal of `project`, by its own name: each, also one whose record cannot be
    /// read, but for those that were archived, which have nothing on a disk, and those that are a clone themselves.
    /// Such a clone is only [forgotten](Workspaces::project_removed) with its project.
    ///
    /// # Errors
    ///
    /// [`LeftInError`] when they are not known, or none is left and one is about to be there.
    pub fn left_in(
        &self,
        project: &ProjectName,
    ) -> Result<BTreeSet<WorkspaceAddress>, LeftInError> {
        let not_loaded = || LeftInError::NotLoaded {
            project: project.clone(),
        };
        let known = self.projects.get(project).ok_or_else(not_loaded)?;
        let workspaces = match &known.kept {
            Kept::Loading => return Err(not_loaded()),
            Kept::Unavailable { error } => {
                return Err(LeftInError::Unavailable {
                    project: project.clone(),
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
                .map(|it| &it.parts().address)
                .chain(unreadable.keys()),
        };
        let left: BTreeSet<_> = workspaces.cloned().collect();
        if !left.is_empty() {
            match &known.searched {
                // Before the first search, one that is left may be a clone.
                Searched::NotYet => return Err(not_loaded()),
                Searched::Unreadable { path, reason } => {
                    return Err(LeftInError::NotSearched {
                        project: project.clone(),
                        path: path.clone(),
                        reason: reason.clone(),
                    });
                }
                Searched::Whole | Searched::Empty | Searched::Emptied => {}
            }
        }
        if left.is_empty() && self.is_to_get_one(project) {
            return Err(LeftInError::BeingMade {
                project: project.clone(),
            });
        }
        Ok(left)
    }

    /// Whether `workspace`, of the project `known`, is a clone itself, as the last search found it.
    fn is_clone(&self, known: &Project, workspace: &Workspace) -> bool {
        let Some(directory) = known.stated.directory.as_deref() else {
            return false;
        };
        let place = workspace.parts().directory.below(directory);
        workspace.parts().machine == self.this_machine
            && workspace.parts().unfinished.is_none()
            && !workspace.parts().metadata.is_deleted()
            && !workspace.has_directory_above()
            && self
                .found
                .worktrees
                .iter()
                .any(|it| it.kind == WorktreeKind::Clone && it.path == place)
    }

    /// Forgets the workspaces of `project` that are clones, because the project was removed. Nothing on a disk is
    /// touched, and no session ends. Their names stay taken, but for the directory that had each.
    pub(super) fn project_removed(&mut self, project: &ProjectName) -> Vec<Output> {
        let Some(known) = self.projects.get(project) else {
            return Vec::new();
        };
        let directory = known.stated.directory.as_deref().unwrap_or(Path::new(""));
        let clones: BTreeMap<_, _> = self
            .of_project(project)
            .filter(|it| it.may_have_worktrees() && self.is_clone(known, it))
            .map(|it| {
                let clone = ForgottenClone {
                    directory: it.parts().directory.below(directory),
                    placed_at: it.parts().placed_at,
                };
                (it.parts().address.clone(), clone)
            })
            .collect();
        if clones.is_empty() {
            return Vec::new();
        }
        if let Some(Project {
            kept:
                Kept::Loaded {
                    workspaces,
                    retired,
                    forgotten,
                    ..
                },
            ..
        }) = self.projects.get_mut(project)
        {
            for clone in clones.keys() {
                workspaces.remove(clone);
                leave_children(workspaces, clone);
            }
            retired.extend(clones.keys().cloned());
            forgotten.extend(clones.clone());
        }
        self.dropping.insert(project.clone());
        vec![Output::Drop {
            project: project.clone(),
            workspaces: clones,
        }]
    }

    /// The records of `project` were dropped: when it is declared again already, it is read only now.
    pub(super) fn dropped(&mut self, project: &ProjectName) -> Vec<Output> {
        self.dropping.remove(project);
        let waits = self
            .projects
            .get(project)
            .is_some_and(|known| known.kept == Kept::Loading);
        let load = waits.then(|| Output::Load {
            project: project.clone(),
        });
        load.into_iter().collect()
    }

    /// Whether a request makes a workspace in `project` that is not kept yet, or is keeping one again under another
    /// title: a clone that is forgotten meanwhile would be there again.
    fn is_to_get_one(&self, project: &ProjectName) -> bool {
        let made_in = match self.pending.as_ref().map(|pending| &pending.step) {
            Some(Step::Adopting(workspace) | Step::Renaming(workspace)) => {
                Some(&workspace.parts().address.project)
            }
            Some(Step::Naming(starting)) => Some(&starting.asked.project),
            Some(Step::Placing(making)) => Some(&making.workspace.parts().address.project),
            // The workspace of every other step is kept.
            _ => None,
        };
        let waiting = self.waiting.iter().map(|(_, request)| request);
        let held = self.held.iter().map(|held| &held.request);
        let looked_for = self.looked_for.iter().map(|it| &it.request);
        made_in == Some(project)
            || waiting
                .chain(held)
                .chain(looked_for)
                .any(|request| self.makes_one_in(request) == Some(project))
    }

    /// The project that `request` makes a workspace in, when it makes one.
    fn makes_one_in<'a>(&'a self, request: &'a Request) -> Option<&'a ProjectName> {
        match request {
            Request::Adopt { path, .. } => self.project_at(path).map(|(name, ..)| name),
            Request::Start(asked) => Some(&asked.project),
            Request::Propose(_)
            | Request::ListBranches(_)
            | Request::AddRepository(_)
            | Request::Rename { .. }
            | Request::End { .. }
            | Request::Finish { .. }
            | Request::Forget { .. }
            | Request::Remove { .. } => None,
        }
    }
}
