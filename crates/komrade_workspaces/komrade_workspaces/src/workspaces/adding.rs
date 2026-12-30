//! Adding a repository to a workspace: one more worktree next to those it has, which stay as they are.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use komrade_kernel::{BranchName, MachineName, RemoteUrl, Repository, WorkspaceAddress};

use super::starting::{Making, StartWorkspaceError, is_below, is_same, name_in, not_within};
use super::{Answer, Output, Request, RequestId, Step, Workspaces, WorktreesNotMade, not_started};
use crate::contracts::{
    AtPath, BranchStart, IfOneFails, MakeWorktreeError, ReadTakenError, Taken, WorkspaceStoreError,
    WorktreeToMake,
};
use crate::workspace::{Unfinished, Workspace, WorkspaceError, WorkspaceRepository};

/// Another repository of its project for a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddRepository {
    pub workspace: WorkspaceAddress,
    pub repository: Repository,
}

/// Why a repository was not added to a workspace. The worktrees that the workspace has are as they were.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddRepositoryError {
    #[error("there is no workspace `{workspace}`")]
    NoWorkspace { workspace: WorkspaceAddress },
    #[error("the record of the workspace `{workspace}` cannot be read: {reason}")]
    Unreadable {
        workspace: WorkspaceAddress,
        reason: String,
    },
    #[error("the workspace `{workspace}` is on the machine `{machine}`")]
    OnOtherMachine {
        workspace: WorkspaceAddress,
        machine: MachineName,
    },
    #[error("the workspace `{workspace}` is archived, or is being removed")]
    Ended { workspace: WorkspaceAddress },
    /// Asking again for the repository that is being added goes on with that one.
    #[error("the worktrees of the workspace `{workspace}` are not all made yet")]
    Unfinished { workspace: WorkspaceAddress },
    #[error("the workspace `{workspace}` has `{repository}` already")]
    HasRepository {
        workspace: WorkspaceAddress,
        repository: Box<Repository>,
    },
    /// A second worktree has no place there, and nothing is moved on a disk.
    #[error(
        "the directory of the workspace `{workspace}` is a worktree itself, so another has no place there: archive it, \
         and start a workspace from its branch"
    )]
    IsWorktree { workspace: WorkspaceAddress },
    #[error("there is something at `{}` already, where the worktree goes", path.display())]
    PathTaken { path: PathBuf },
    /// For a reason that a new workspace is refused for too.
    #[error("{error}")]
    Refused { error: Box<StartWorkspaceError> },
    #[error("`{repository}` was not added, because that could not be kept: {error}")]
    NotKept {
        repository: Box<Repository>,
        error: WorkspaceStoreError,
    },
    #[error("`{repository}` was not added, and nothing of it is left: {error}")]
    TakenBack {
        repository: Box<Repository>,
        error: MakeWorktreeError,
    },
    /// It is kept as one of the workspace, because something of its worktree is there, or because it was cut off once
    /// before.
    #[error("the workspace `{workspace}` has `{repository}`, and not its worktree: {error}")]
    NotMade {
        workspace: WorkspaceAddress,
        repository: Box<Repository>,
        error: Box<WorktreesNotMade>,
    },
    /// The next daemon that starts says that it was made.
    #[error("the worktree of `{repository}` is there, and that was not kept: {error}")]
    MadeNotKept {
        workspace: WorkspaceAddress,
        repository: Box<Repository>,
        error: WorkspaceStoreError,
    },
}

/// A repository that joins a workspace, before it is known what is taken there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Joining {
    workspace: Workspace,
    repository: Repository,
    branch: BranchName,
    /// What a new branch may start from, the best first.
    bases: Vec<BranchName>,
    /// The directory of the project, that of the workspace, and that of the new worktree.
    within: PathBuf,
    directory: PathBuf,
    path: PathBuf,
    clone: PathBuf,
    /// The `origin` of that clone.
    origin: RemoteUrl,
}

/// What adding a repository takes first.
enum Join {
    Named(Box<Joining>),
    /// This clone, by its path.
    Cloned(BTreeMap<PathBuf, RemoteUrl>),
    /// To go on with the last try, which left something.
    Again(Box<Workspace>),
}

impl Workspaces {
    pub(super) fn add_repository(&mut self, id: RequestId, asked: AddRepository) -> Vec<Output> {
        let joining = self.joining(&asked);
        // What the last try left may be gone since, and a clone is made only where the disk is there.
        let in_doubt = match &joining {
            Ok(Join::Named(_)) => None,
            Ok(Join::Again(_)) => {
                let project = self.projects.get(&asked.workspace.project);
                project.and_then(|project| project.stated.directory.clone())
            }
            Ok(Join::Cloned(_)) => self.may_be_missing(&asked.workspace.project, None),
            Err(AddRepositoryError::Refused { error }) => {
                self.may_be_missing(&asked.workspace.project, Some(error))
            }
            Err(_) => None,
        };
        if !self.was_looked_for.remove(&id)
            && let Some(directory) = in_doubt
            && let Some(searching) =
                self.look_at(id, &directory, Request::AddRepository(asked.clone()))
        {
            return searching;
        }
        match joining {
            Ok(Join::Named(joining)) => {
                let output = Output::ReadTaken {
                    id,
                    clones: vec![joining.clone.clone()],
                    folder: joining.directory.clone(),
                    compare: BTreeSet::new(),
                };
                vec![self.wait(id, Step::Joining(joining), output)]
            }
            Ok(Join::Cloned(clones)) => self.hold(id, Request::AddRepository(asked), clones),
            Ok(Join::Again(workspace)) => {
                self.asked_about.insert(id, asked.workspace.clone());
                self.not_finished.remove(&asked.workspace);
                self.make_the_rest(id, *workspace, Request::AddRepository(asked))
            }
            Err(error) => vec![not_added(id, error)],
        }
    }

    /// What adding the repository that is `asked` for takes, when it can join.
    fn joining(&self, asked: &AddRepository) -> Result<Join, AddRepositoryError> {
        let AddRepository {
            workspace: address,
            repository,
        } = asked;
        let (project, workspaces, _) = self.loaded_project(&address.project).map_err(refused)?;
        if let Some(unreadable) = project.unreadable().and_then(|all| all.get(address)) {
            return Err(AddRepositoryError::Unreadable {
                workspace: address.clone(),
                reason: unreadable.reason.clone(),
            });
        }
        let workspace = workspaces
            .get(address)
            .ok_or_else(|| AddRepositoryError::NoWorkspace {
                workspace: address.clone(),
            })?;
        self.may_join(workspace)?;
        if let Some(unfinished) = &workspace.parts().unfinished {
            let is_this_one = matches!(unfinished, Unfinished::Adding { repository: added } if added == repository);
            return if is_this_one {
                Ok(Join::Again(Box::new(workspace.clone())))
            } else {
                Err(AddRepositoryError::Unfinished {
                    workspace: address.clone(),
                })
            };
        }
        if workspace.touches(repository) {
            return Err(AddRepositoryError::HasRepository {
                workspace: address.clone(),
                repository: Box::new(repository.clone()),
            });
        }
        if !self
            .repositories_of(&address.project, project)
            .contains(repository)
        {
            return Err(refused(StartWorkspaceError::NotOfProject {
                repository: repository.clone(),
                project: address.project.clone(),
            }));
        }
        let room = workspace.has_room_for(repository);
        room.map_err(|error| no_room(address, error))?;
        let within = project.stated.directory.as_deref().ok_or_else(|| {
            refused(StartWorkspaceError::NoDirectory {
                project: address.project.clone(),
            })
        })?;
        let branch = workspace
            .parts()
            .repositories
            .first()
            .and_then(|touched| touched.branches.first())
            .ok_or_else(|| AddRepositoryError::Unreadable {
                workspace: address.clone(),
                reason: "it names no branch".into(),
            })?;
        let directory = workspace.parts().directory.below(within);
        let found = self.found.worktrees.iter().map(|it| &it.path);
        not_within(&directory, found.chain(self.cloning.keys())).map_err(refused)?;
        let path = directory.join(repository.name());
        let mut known = self.found.worktrees.iter().map(|it| &it.path);
        if known.any(|it| *it == path) {
            return Err(AddRepositoryError::PathTaken { path });
        }
        let folder = directory.parent().unwrap_or(within);
        let Some((clone, origin)) = self.clone_of(&address.project, repository, folder) else {
            let clone = self
                .path_of_clone(&address.project, within, repository)
                .map_err(refused)?;
            let url = self.url_of(project, repository);
            return Ok(Join::Cloned(BTreeMap::from([(clone, url)])));
        };
        Ok(Join::Named(Box::new(Joining {
            workspace: workspace.clone(),
            repository: repository.clone(),
            branch: branch.clone(),
            bases: bases_of(workspace, repository, workspaces),
            within: within.to_path_buf(),
            clone: clone.to_path_buf(),
            origin: origin.clone(),
            directory,
            path,
        })))
    }

    /// Whether `workspace` is one that a repository can join, whichever it is.
    fn may_join(&self, workspace: &Workspace) -> Result<(), AddRepositoryError> {
        let address = || workspace.parts().address.clone();
        if workspace.parts().machine != self.this_machine {
            return Err(AddRepositoryError::OnOtherMachine {
                workspace: address(),
                machine: workspace.parts().machine.clone(),
            });
        }
        if workspace.is_ending() || !workspace.may_have_worktrees() {
            return Err(AddRepositoryError::Ended {
                workspace: address(),
            });
        }
        if !workspace.has_directory_above() {
            return Err(AddRepositoryError::IsWorktree {
                workspace: address(),
            });
        }
        Ok(())
    }

    /// The repositories of its project that `workspace` lacks and that can join it now, by their names. The one whose
    /// last try left something is one of them, and alone.
    pub(super) fn can_join(&self, workspace: &Workspace) -> Vec<Repository> {
        let name = &workspace.parts().address.project;
        let Some(project) = self.projects.get(name) else {
            return Vec::new();
        };
        if project.contents().is_err()
            || project.stated.directory.is_none()
            || self.may_join(workspace).is_err()
        {
            return Vec::new();
        }
        match &workspace.parts().unfinished {
            Some(Unfinished::Adding { repository })
                if self.not_finished.contains_key(&workspace.parts().address) =>
            {
                vec![repository.clone()]
            }
            Some(_) => Vec::new(),
            None => self
                .repositories_of(name, project)
                .into_iter()
                .filter(|it| workspace.has_room_for(it).is_ok())
                .collect(),
        }
    }

    /// The names in the directory of the workspace, and the branches of the clone, are `taken`.
    pub(super) fn joined_among(
        &mut self,
        id: RequestId,
        joining: Joining,
        taken: Result<Taken, ReadTakenError>,
    ) -> Vec<Output> {
        let making = taken
            .map_err(|error| refused(StartWorkspaceError::NotRead { error }))
            .and_then(|taken| self.joined(joining, &taken));
        vec![match making {
            Ok(making) => {
                let workspace = making.workspace.clone();
                self.begun.insert(workspace.parts().address.clone());
                self.wait(id, Step::Extending(making), Output::Save { id, workspace })
            }
            Err(error) => not_added(id, error),
        }]
    }

    /// The workspace of `joining` with its new repository, and the worktree to make for that.
    fn joined(&self, joining: Joining, taken: &Taken) -> Result<Making, AddRepositoryError> {
        let Joining {
            mut workspace,
            repository,
            branch,
            bases,
            within,
            directory,
            path,
            clone,
            origin,
        } = joining;
        // The file system may take two names for one that differ in case alone.
        let is_there = |name: &str| name.eq_ignore_ascii_case(repository.name());
        let known = self.cloning.keys();
        let mut known = known.chain(self.found.worktrees.iter().map(|it| &it.path));
        if taken.entries.iter().any(|entry| is_there(entry))
            || known.any(|it| name_in(&directory, it).is_some_and(|name| is_there(&name)))
        {
            return Err(AddRepositoryError::PathTaken { path });
        }
        let clones = [(&repository, clone.as_path())];
        let project = &workspace.parts().address.project;
        if let Some(path) = self.checked_out(project, &branch, clones.into_iter(), taken) {
            return Err(refused(StartWorkspaceError::BranchElsewhere {
                branch,
                path: path.to_path_buf(),
            }));
        }
        let none = BTreeSet::new();
        let branches = taken.branches.get(&clone).unwrap_or(&none);
        let base = bases.into_iter().find(|base| branches.contains(base));
        let start = if branches.contains(&branch) {
            BranchStart::Existing
        } else {
            let in_the_way = |other: &&BranchName| {
                is_same(&branch, other) || is_below(&branch, other) || is_below(other, &branch)
            };
            if let Some(other) = branches.iter().find(in_the_way) {
                return Err(refused(StartWorkspaceError::BranchInTheWay {
                    other: other.clone(),
                    branch,
                }));
            }
            match &base {
                Some(base) => BranchStart::Branch { base: base.clone() },
                None => BranchStart::DefaultBranch,
            }
        };
        let is_there = start == BranchStart::Existing;
        let joins = WorkspaceRepository {
            repository,
            branches: vec![branch.clone()],
            // A branch that is there starts from nothing.
            base: base.filter(|_| !is_there),
        };
        let added = workspace.add(joins);
        added.map_err(|error| no_room(&workspace.parts().address, error))?;
        Ok(Making {
            workspace,
            directory,
            worktrees: vec![WorktreeToMake {
                clone,
                path,
                branch,
                start,
                at_path: AtPath::Nothing,
            }],
            origins: vec![origin],
            // The directory above stays: it is the workspace's.
            if_one_fails: IfOneFails::TakeBack {
                within,
                directory_above: None,
            },
        })
    }

    /// Keeps `workspace` without the `repository` that was being added, of whose worktree nothing is left.
    pub(super) fn leave_out(
        &mut self,
        id: RequestId,
        workspace: Workspace,
        repository: Repository,
        error: MakeWorktreeError,
    ) -> Output {
        let mut without = workspace.clone();
        without.leave_out(&repository);
        let output = Output::Save {
            id,
            workspace: without.clone(),
        };
        let step = Step::LeavingOut {
            workspace: without,
            repository,
            error,
        };
        self.wait(id, step, output)
    }

    /// That `workspace` is without `repository` again was kept, or was not: then the next try, or the next daemon,
    /// makes its worktree.
    pub(super) fn left_out(
        &mut self,
        id: RequestId,
        workspace: Workspace,
        repository: Repository,
        error: MakeWorktreeError,
        saved: Result<(), WorkspaceStoreError>,
    ) -> Output {
        let error = if saved.is_ok() {
            self.keep(&workspace);
            AddRepositoryError::TakenBack {
                repository: Box::new(repository),
                error,
            }
        } else {
            let left = Vec::new();
            AddRepositoryError::NotMade {
                workspace: workspace.into_parts().address,
                repository: Box::new(repository),
                error: Box::new(WorktreesNotMade { error, left }),
            }
        };
        not_added(id, error)
    }

    /// The clone that `request` waited for was not made.
    pub(super) fn not_cloned(
        &self,
        id: RequestId,
        request: &Request,
        error: StartWorkspaceError,
    ) -> Output {
        match request {
            Request::AddRepository(asked) => {
                not_added(id, of_adding(error, &asked.workspace, &asked.repository))
            }
            Request::Finish { workspace } => match self.kept(workspace) {
                Some(workspace) => not_made(id, workspace, error),
                None => not_started(id, error),
            },
            _ => not_started(id, error),
        }
    }
}

/// What the new branch of `repository` starts from in `workspace`, the best first: what the others there started from,
/// and for one that is stacked, the top branch of its parent there. The default branch when it is none of them.
fn bases_of(
    workspace: &Workspace,
    repository: &Repository,
    workspaces: &BTreeMap<WorkspaceAddress, Workspace>,
) -> Vec<BranchName> {
    let mut bases = Vec::<BranchName>::new();
    for base in workspace
        .parts()
        .repositories
        .iter()
        .filter_map(|it| it.base.as_ref())
    {
        if !bases.contains(base) {
            bases.push(base.clone());
        }
    }
    let parent = workspace
        .parts()
        .parent
        .as_ref()
        .and_then(|it| workspaces.get(it));
    let Some(parent) = parent else {
        return bases;
    };
    // It may have been started from a base of its own instead.
    let is_stacked = bases.is_empty()
        || parent
            .parts()
            .repositories
            .iter()
            .any(|it| it.branches.iter().any(|branch| bases.contains(branch)));
    let of_parent = parent.parts().repositories.iter();
    let mut of_parent = of_parent.filter(|it| is_stacked && it.repository == *repository);
    bases.extend(of_parent.find_map(|it| it.branches.last().cloned()));
    bases
}

/// Why `workspace` has no room for one more repository.
fn no_room(workspace: &WorkspaceAddress, error: WorkspaceError) -> AddRepositoryError {
    match error {
        WorkspaceError::RepositoryTwice { repository } => AddRepositoryError::HasRepository {
            workspace: workspace.clone(),
            repository: Box::new(repository),
        },
        WorkspaceError::SameDirectory { name } => {
            refused(StartWorkspaceError::SameDirectory { name })
        }
    }
}

fn refused(error: StartWorkspaceError) -> AddRepositoryError {
    AddRepositoryError::Refused {
        error: Box::new(error),
    }
}

/// `error`, which making worktrees ended with, as one of adding `repository` to `workspace`.
fn of_adding(
    error: StartWorkspaceError,
    workspace: &WorkspaceAddress,
    repository: &Repository,
) -> AddRepositoryError {
    let (workspace, repository) = (workspace.clone(), Box::new(repository.clone()));
    match error {
        StartWorkspaceError::PathTaken { path } => AddRepositoryError::PathTaken { path },
        StartWorkspaceError::NotKept { error } => AddRepositoryError::NotKept { repository, error },
        StartWorkspaceError::TakenBack { error } => {
            AddRepositoryError::TakenBack { repository, error }
        }
        StartWorkspaceError::NotMade { error, .. } => AddRepositoryError::NotMade {
            workspace,
            repository,
            error,
        },
        StartWorkspaceError::MadeNotKept { error, .. } => AddRepositoryError::MadeNotKept {
            workspace,
            repository,
            error,
        },
        error => refused(error),
    }
}

fn not_added(id: RequestId, error: AddRepositoryError) -> Output {
    Output::Answer {
        id,
        answer: Answer::RepositoryAdded(Err(error)),
    }
}

/// The answer that the worktrees of `workspace` were not made: of the repository that is being added when one is, and
/// of its start otherwise.
pub(super) fn not_made(id: RequestId, workspace: &Workspace, error: StartWorkspaceError) -> Output {
    match &workspace.parts().unfinished {
        Some(Unfinished::Adding { repository }) => {
            not_added(id, of_adding(error, &workspace.parts().address, repository))
        }
        Some(Unfinished::Making | Unfinished::Ending { .. }) | None => not_started(id, error),
    }
}
