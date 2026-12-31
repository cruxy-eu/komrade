//! Finishing what was cut off: a workspace whose worktrees were being made, or removed, when its daemon ended.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_kernel::{BranchName, RemoteUrl, WorkspaceAddress};

use super::adding::not_made;
use super::starting::{Making, StartWorkspaceError, name_in, not_within};
use super::{
    Answer, Consent, End, EndWorkspaceError, Ending, LastTry, NotReady, Output, Project, Request,
    RequestId, Step, Tried, Workspaces, not_ended,
};
use crate::contracts::{AtPath, BranchStart, IfOneFails, IfWorkIsLost, Taken, WorktreeToMake};
use crate::discovered::WorktreeKind;
use crate::workspace::{Unfinished, Workspace};

/// A workspace whose missing worktrees are made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Resuming {
    pub(super) workspace: Workspace,
    missing: Vec<Missing>,
}

/// A worktree that is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Missing {
    path: PathBuf,
    at_path: AtPath,
    clone: PathBuf,
    /// The `origin` of that clone.
    origin: RemoteUrl,
    branch: BranchName,
    /// What the branch starts from when it is not there either.
    base: Option<BranchName>,
}

/// What making the rest of a workspace takes first.
enum Resume {
    /// Nothing: every worktree is there.
    Made,
    /// These clones, by their paths.
    Cloned(BTreeMap<PathBuf, RemoteUrl>),
    /// To know the names in `folder`, which the worktrees go in.
    Named {
        resuming: Box<Resuming>,
        folder: PathBuf,
    },
}

impl Workspaces {
    /// The workspaces of this machine that were cut off before this daemon started, and that it did not begin to finish
    /// or to end since: each is to be asked for with [`Request::Finish`], once. One is not listed any more from then
    /// on, unless that request came to its turn when its project was not searched, or could not be.
    ///
    /// Those of a project are known once it was read, and its directory was searched after it was stated.
    /// One that cannot be finished stays [`Unfinished`]: the next daemon lists it again, and it can be ended.
    pub fn unfinished(&self) -> impl Iterator<Item = &Workspace> {
        self.projects
            .values()
            .filter_map(|project| project.contents().ok())
            .flat_map(|(workspaces, _)| workspaces.values())
            .filter(|workspace| {
                workspace.parts().machine == self.this_machine
                    && (workspace.parts().unfinished.is_some() || workspace.is_ending())
                    && match self.last_tries.get(&workspace.parts().address) {
                        None | Some(LastTry::IsDue) => true,
                        Some(LastTry::MetNotLoaded { .. }) => {
                            self.not_loaded().all(|it| match it.why {
                                NotReady::Reading => false,
                                // It is tried once more, and gives up.
                                NotReady::Unavailable { .. } => true,
                            })
                        }
                        Some(LastTry::Begun | LastTry::MetGit | LastTry::GoesOn) => false,
                    }
            })
    }

    /// Lists the workspaces again whose worktrees git was still at work on, to be made or to go. One that is asked about
    /// now waits for the next search.
    pub(super) fn finish_what_was_left_to_git(&mut self) {
        for (address, last) in &mut self.last_tries {
            if *last != LastTry::MetGit || self.asked_about.values().any(|asked| asked == address) {
                continue;
            }
            let project = self.projects.get(&address.project);
            let is_cut_off = project
                .and_then(|project| project.loaded()?.get(address))
                .is_some_and(|workspace| {
                    workspace.parts().unfinished.is_some() || workspace.is_ending()
                });
            *last = match is_cut_off {
                true => LastTry::IsDue,
                false => LastTry::Begun,
            };
        }
    }

    pub(super) fn finish(&mut self, id: RequestId, address: WorkspaceAddress) -> Vec<Output> {
        let project = self.projects.get(&address.project);
        if project.is_some_and(|project| project.contents().is_ok()) {
            self.asked_about.insert(id, address.clone());
        } else {
            // It did not come to its turn, so it is listed again.
            match self.last_tries.get_mut(&address) {
                Some(last @ LastTry::GoesOn) => *last = LastTry::IsDue,
                _ => {
                    self.last_tries.remove(&address);
                }
            }
        }
        let workspace = project
            .and_then(|project| project.loaded()?.get(&address))
            .filter(|workspace| workspace.parts().machine == self.this_machine)
            .cloned();
        match workspace {
            Some(workspace) if workspace.is_ending() => {
                vec![match self.ending_again(&workspace) {
                    // Also when its work may be lost: what is there now and cannot be read may be somebody's.
                    Ok(ending) => self.read_work(id, ending),
                    Err(
                        error @ (EndWorkspaceError::NotLoaded { .. }
                        | EndWorkspaceError::Unavailable { .. }),
                    ) => not_ended(id, error),
                    Err(error) => self.give_up(id, &address, error),
                }]
            }
            Some(workspace) if workspace.parts().unfinished.is_some() => {
                self.make_the_rest(id, workspace, Request::Finish { workspace: address })
            }
            _ => vec![Output::Answer {
                id,
                answer: Answer::NothingToFinish { workspace: address },
            }],
        }
    }

    /// Makes what is missing of `workspace`, one that is not ending, for `request`.
    pub(super) fn make_the_rest(
        &mut self,
        id: RequestId,
        workspace: Workspace,
        request: Request,
    ) -> Vec<Output> {
        match self.resume(&workspace) {
            Ok(Resume::Made) => vec![self.settle(id, workspace)],
            Ok(Resume::Cloned(clones)) => self.hold(id, request, clones),
            Ok(Resume::Named { resuming, folder }) => {
                let clones = resuming.missing.iter().map(|it| it.clone.clone()).collect();
                let output = Output::ReadTaken {
                    id,
                    clones,
                    folder,
                    compare: BTreeSet::new(),
                };
                vec![self.wait(id, Step::Resuming(*resuming), output)]
            }
            Err(error) => vec![not_made(id, &workspace, error)],
        }
    }

    /// The end of `workspace` that was cut off.
    ///
    /// Its work is read again first, and lost only when that was asked for and each worktree is still the workspace's.
    fn ending_again(&self, workspace: &Workspace) -> Result<Ending, EndWorkspaceError> {
        let how = workspace.how_it_ends().unwrap_or(End::Remove);
        let if_work_is_lost = match workspace.parts().unfinished {
            Some(Unfinished::Ending { if_work_is_lost }) => if_work_is_lost,
            Some(Unfinished::Making | Unfinished::Adding { .. }) | None => IfWorkIsLost::Refuse,
        };
        let project = &workspace.parts().address.project;
        let contents = self.projects.get(project).map(Project::contents);
        // I may end it now, and nothing is tried by itself.
        if let Some(Err(NotReady::Unavailable { error })) = contents {
            return Err(EndWorkspaceError::Unavailable {
                project: project.clone(),
                error,
            });
        }
        let mut ending = self.ending(&workspace.parts().address, how, Consent::default())?;
        ending.tried = match self.last_tries.get(&workspace.parts().address) {
            Some(LastTry::MetGit | LastTry::IsDue | LastTry::GoesOn) => Tried::AfterGit,
            Some(LastTry::MetNotLoaded { again }) => *again,
            None | Some(LastTry::Begun) => Tried::Again,
        };
        if if_work_is_lost == IfWorkIsLost::LoseIt {
            ending.consent.lose_work = ending.worktrees.iter().cloned().collect();
        }
        Ok(ending)
    }

    /// What making the rest of `workspace` takes.
    fn resume(&self, workspace: &Workspace) -> Result<Resume, StartWorkspaceError> {
        let name = &workspace.parts().address.project;
        let (project, _, _) = self.loaded_project(name)?;
        let of_project = project.stated.directory.as_deref().ok_or_else(|| {
            StartWorkspaceError::NoDirectory {
                project: name.clone(),
            }
        })?;
        let directory = workspace.parts().directory.below(of_project);
        let within = directory.parent().unwrap_or(of_project);
        let mut missing = Vec::new();
        let mut clones = BTreeMap::new();
        for (path, touched) in workspace
            .worktrees(of_project)
            .into_iter()
            .zip(&workspace.parts().repositories)
        {
            // Another one that is missing was removed by hand.
            if let Some(Unfinished::Adding { repository }) = &workspace.parts().unfinished
                && touched.repository != *repository
            {
                continue;
            }
            let is_of_repository = |repository: Option<&_>| repository == Some(&touched.repository);
            let Some(branch) = touched.branches.last() else {
                continue;
            };
            let at_path = match self.found.worktrees.iter().find(|it| it.path == path) {
                None => AtPath::Nothing,
                Some(found) if !is_of_repository(found.repository()) => {
                    return Err(StartWorkspaceError::PathTaken { path });
                }
                Some(found) => match found.kind {
                    WorktreeKind::Linked => continue,
                    // Taking it back was cut off.
                    WorktreeKind::HalfMade | WorktreeKind::HalfRemoved
                        if found.branch.as_ref() == Some(branch) =>
                    {
                        AtPath::HalfMade {
                            within: of_project.into(),
                        }
                    }
                    WorktreeKind::HalfMade | WorktreeKind::HalfRemoved | WorktreeKind::Clone => {
                        return Err(StartWorkspaceError::PathTaken { path });
                    }
                },
            };
            // I may have moved it there.
            if let Some(elsewhere) = self.found.worktrees.iter().find(|found| {
                found.path != path
                    && is_of_repository(found.repository())
                    && found.branch.as_ref() == Some(branch)
            }) {
                return Err(StartWorkspaceError::BranchElsewhere {
                    branch: branch.clone(),
                    path: elsewhere.path.clone(),
                });
            }
            let (clone, origin) = match self.clone_of(name, &touched.repository, within) {
                Some((clone, origin)) => (clone.to_path_buf(), origin.clone()),
                None => {
                    let path = self.path_of_clone(name, of_project, &touched.repository)?;
                    let url = self.url_of(project, &touched.repository);
                    if clones.insert(path.clone(), url.clone()).is_some() {
                        return Err(StartWorkspaceError::SameDirectory {
                            name: name_in(of_project, &path).unwrap_or_default(),
                        });
                    }
                    (path, url)
                }
            };
            missing.push(Missing {
                path,
                at_path,
                clone,
                origin,
                branch: branch.clone(),
                base: touched.base.clone(),
            });
        }
        if missing.is_empty() {
            return Ok(Resume::Made);
        }
        let folder = if workspace.has_directory_above() {
            directory
        } else {
            within.to_path_buf()
        };
        not_within(&folder, self.found.worktrees.iter().map(|it| &it.path))?;
        if !clones.is_empty() {
            return Ok(Resume::Cloned(clones));
        }
        let resuming = Box::new(Resuming {
            workspace: workspace.clone(),
            missing,
        });
        Ok(Resume::Named { resuming, folder })
    }

    /// The worktrees to make for `resuming`, once it is known what is `taken`.
    pub(super) fn made_again(
        &self,
        resuming: Resuming,
        taken: &Taken,
    ) -> Result<Making, StartWorkspaceError> {
        let mut worktrees = Vec::new();
        let mut origins = Vec::new();
        for missing in resuming.missing {
            let is_there = missing.at_path == AtPath::Nothing
                && missing.path.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    taken
                        .entries
                        .iter()
                        .any(|entry| entry.eq_ignore_ascii_case(&name))
                });
            if is_there || self.cloning.contains_key(&missing.path) {
                return Err(StartWorkspaceError::PathTaken { path: missing.path });
            }
            let has = |branch: &BranchName| {
                taken
                    .branches
                    .get(&missing.clone)
                    .is_some_and(|branches| branches.contains(branch))
            };
            let start = match missing.base {
                // Git makes the branch before the worktree, so the one of a try that was cut off is there.
                _ if has(&missing.branch) => BranchStart::Existing,
                Some(base) if has(&base) => BranchStart::Branch { base },
                Some(branch) => return Err(StartWorkspaceError::NoBase { branch }),
                None => BranchStart::DefaultBranch,
            };
            worktrees.push(WorktreeToMake {
                clone: missing.clone,
                path: missing.path,
                branch: missing.branch,
                start,
                at_path: missing.at_path,
            });
            origins.push(missing.origin);
        }
        Ok(Making {
            workspace: resuming.workspace,
            worktrees,
            origins,
            // Others of it were made before it was cut off.
            if_one_fails: IfOneFails::Keep,
        })
    }
}
