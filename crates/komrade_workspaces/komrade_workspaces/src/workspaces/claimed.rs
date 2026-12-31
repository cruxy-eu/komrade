//! What on this machine is a workspace's or a project's, for whoever is to remove a directory that is neither.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_kernel::{ProjectName, WorkspaceAddress};

use crate::{Nested, Workspace};

use super::{Holds, Kept, Step, Workspaces};

/// The directories of this machine that go with a workspace or a project alone, as they are now.
///
/// It is asked in one piece, so that whoever asks can follow the symbolic links in its [`paths`](Self::paths) before
/// they compare them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Claimed {
    places: Vec<(WorkspaceAddress, PathBuf, Holds)>,
    /// The directory of each workspace, which may hold more than its worktrees.
    directories: Vec<(WorkspaceAddress, PathBuf)>,
    projects: BTreeMap<ProjectName, PathBuf>,
    /// The projects whose workspaces are not known, each with why.
    not_known: BTreeMap<ProjectName, String>,
}

/// Why a directory does not go by itself.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HeldBack {
    #[error("it is the workspace `{workspace}`")]
    IsWorkspace { workspace: WorkspaceAddress },
    /// The workspace is in it, or is a worktree of a clone in it.
    #[error("the workspace `{workspace}` would go with it, or lose its clone")]
    HoldsWorkspace { workspace: WorkspaceAddress },
    #[error("the directory of the project `{project}` would go with it")]
    HoldsProject { project: ProjectName },
    /// It is below the directory of the project, and may be one of its workspaces.
    #[error("whether it is a workspace of the project `{project}` is not known: {reason}")]
    NotKnown {
        project: ProjectName,
        reason: String,
    },
    #[error(
        "the workspace `{workspace}` got a place in it only after komrade looked at what is there"
    )]
    CameSince { workspace: WorkspaceAddress },
    #[error("where `{}` really is, is not known", path.display())]
    NotResolved { path: PathBuf },
}

impl Claimed {
    /// Every path that is compared, to be resolved.
    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        let places = self.places.iter().map(|(_, path, _)| path);
        let directories = self.directories.iter().map(|(_, path)| path);
        places.chain(directories).chain(self.projects.values())
    }

    /// Where a worktree of a workspace is, or was, and the directory of each workspace, also of one that is archived:
    /// for whoever looks at what a directory holds.
    pub fn places(&self) -> BTreeMap<PathBuf, WorkspaceAddress> {
        let worktrees = self.places.iter().map(|(of, path, _)| (of, path));
        let directories = self.directories.iter().map(|(of, path)| (of, path));
        // The worktree says more of a place than what is around it.
        directories
            .chain(worktrees)
            .map(|(of, path)| (path.clone(), of.clone()))
            .collect()
    }

    /// Whether no workspace got a place in the directory at `path` since `looked`, by which somebody looked for the folders
    /// in it.
    ///
    /// # Errors
    ///
    /// [`HeldBack`] when one did, or when that is not known.
    pub fn nothing_came(
        &self,
        path: &Path,
        looked: &Self,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Result<(), HeldBack> {
        let around = really_at(path, resolved)?;
        let before = looked.places();
        let mut since = self.places();
        since.retain(|place, _| !before.contains_key(place));
        for (place, workspace) in since {
            if really_at(&place, resolved)?.starts_with(around) {
                return Err(HeldBack::CameSince { workspace });
            }
        }
        Ok(())
    }

    /// Whether the directory at `path` may go, and with it what was found `nested` in it, and the `worktrees` elsewhere
    /// that lose their clone.
    ///
    /// A workspace whose place is in `path` holds it back only when a repository was found there. A
    /// [folder](Nested::is_folder) goes when somebody agrees to that. At any other place nothing is.
    ///
    /// `resolved` says where each of them, and each of [`paths`](Self::paths), really is.
    ///
    /// # Errors
    ///
    /// [`HeldBack`] when a workspace or a project would go too, or when that is not known.
    pub fn may_go(
        &self,
        path: &Path,
        nested: &[Nested],
        worktrees: &BTreeSet<PathBuf>,
        resolved: &BTreeMap<PathBuf, PathBuf>,
    ) -> Result<(), HeldBack> {
        let real = |path: &Path| really_at(path, resolved);
        let path = real(path)?;
        let repositories = nested.iter().filter(|it| !it.is_folder());
        let others = repositories.map(|it| &it.path).chain(worktrees);
        let others = others.map(|other| real(other));
        let others: Vec<_> = others.collect::<Result<_, _>>()?;
        for (workspace, place, holds) in &self.places {
            let at = real(place)?;
            let workspace = || workspace.clone();
            if holds.reaches(at, path) {
                return Err(HeldBack::IsWorkspace {
                    workspace: workspace(),
                });
            }
            if others.iter().any(|other| holds.reaches(at, other)) {
                return Err(HeldBack::HoldsWorkspace {
                    workspace: workspace(),
                });
            }
        }
        for (project, directory) in &self.projects {
            let directory = real(directory)?;
            if directory.starts_with(path) {
                return Err(HeldBack::HoldsProject {
                    project: project.clone(),
                });
            }
            if let Some(reason) = self.not_known.get(project)
                && (path.starts_with(directory)
                    || others.iter().any(|other| other.starts_with(directory)))
            {
                return Err(HeldBack::NotKnown {
                    project: project.clone(),
                    reason: reason.clone(),
                });
            }
        }
        Ok(())
    }
}

fn really_at<'a>(
    path: &Path,
    resolved: &'a BTreeMap<PathBuf, PathBuf>,
) -> Result<&'a PathBuf, HeldBack> {
    let real = resolved.get(path);
    real.ok_or_else(|| HeldBack::NotResolved { path: path.into() })
}

impl Workspaces {
    /// What is a workspace's or a project's on this machine, the workspace that is being adopted among them.
    pub fn claimed(&self) -> Claimed {
        let mut places: Vec<_> = self
            .places()
            .map(|place| (place.workspace.clone(), place.path, place.holds))
            .collect();
        if let Some(Step::Adopting(workspace)) = self.pending.as_ref().map(|pending| &pending.step)
            && let Some(project) = self.projects.get(&workspace.parts().address.project)
            && let Some(directory) = project.stated.directory.as_deref()
        {
            let worktrees = workspace.worktrees(directory).into_iter();
            places.extend(
                worktrees.map(|path| (workspace.parts().address.clone(), path, Holds::Itself)),
            );
        }
        let here = || {
            self.projects.iter().filter_map(|(name, project)| {
                Some((name, project, project.stated.directory.as_ref()?))
            })
        };
        let directories = here().flat_map(|(_, project, of_project)| {
            let workspaces = project.loaded().into_iter().flat_map(BTreeMap::values);
            workspaces
                .map(Workspace::parts)
                .filter(|parts| parts.machine == self.this_machine)
                .map(|parts| (parts.address.clone(), parts.directory.below(of_project)))
        });
        Claimed {
            places,
            directories: directories.collect(),
            projects: here()
                .map(|(name, _, directory)| (name.clone(), directory.clone()))
                .collect(),
            not_known: here()
                .filter_map(|(name, project, _)| {
                    let reason = match &project.kept {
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
