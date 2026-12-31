//! Starting a workspace: its name and its branch from a prompt, and a worktree for each of its repositories.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use komrade_kernel::{
    BranchName, BranchNameError, FolderName, ItemNumber, ItemReferenceError, MachineName,
    NamedRepository, ProjectName, RemoteUrl, Repository, WorkspaceAddress, WorkspaceName,
};

use super::adding::not_made;
use super::{
    Kept, LastTry, NotReady, Output, Placed, Project, ProjectUnavailable, Request, RequestId, Step,
    Workspaces, WorkspacesEvent, not_started, owner_of,
};
use crate::contracts::{
    AtPath, BranchStart, FetchBranchError, IfOneFails, LeftBehind, MakeCloneError,
    MakeWorktreeError, ReadTakenError, Taken, WorkspaceStoreError, WorktreeToMake,
    WorktreesNotMade,
};
use crate::discovered::{self, FoundWorktree, WorktreeKind};
use crate::workspace::{
    Layout, Placement, ToStart, Unfinished, Workspace, WorkspaceDir, WorkspaceError,
    WorkspaceRepository, fit_together,
};

/// A workspace that a client asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartWorkspace {
    pub project: ProjectName,
    /// The folder of the project that it goes in, from the top. None of them need be there.
    pub folders: Vec<FolderName>,
    /// What it is for: its branch is named after it, and its name too when `name` sets none.
    pub prompt: String,
    pub name: Option<WorkspaceName>,
    /// The branch it is on. None for a new one that is named after `prompt`.
    pub branch: Option<StartOn>,
    /// The repositories it touches: the default set of its project when none is named, or every one when it has none.
    pub repositories: Vec<Repository>,
    /// The branch that its own starts from, in each repository that has it: the default branch in the others.
    /// It says nothing of a branch that is there already.
    pub base: Option<BranchName>,
    /// The workspace it belongs under. Without a `base`, it is stacked on the top branch of that one.
    pub parent: Option<WorkspaceAddress>,
    pub placement: Placement,
}

/// The branch that I chose for a new workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartOn {
    /// A new one, called just this.
    New { branch: BranchName },
    /// One that is there, checked out as it is. With no repositories named, those of the default set that have it.
    Existing { branch: BranchName },
}

/// `/git/a`, `/git/b`
fn paths(paths: &[PathBuf]) -> String {
    let paths: Vec<_> = paths
        .iter()
        .map(|it| format!("`{}`", it.display()))
        .collect();
    paths.join(", ")
}

/// Why a workspace was not started, or none is proposed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartWorkspaceError {
    #[error("there is no project `{project}`")]
    NoProject { project: ProjectName },
    #[error("the hub of the project `{project}` is `{hub}`, and komrade does not reach that yet")]
    OnOtherHub {
        project: ProjectName,
        hub: MachineName,
    },
    /// Or its directory was not searched yet.
    #[error("the workspaces of the project `{project}` are still being read")]
    NotLoaded { project: ProjectName },
    #[error("the workspaces of the project `{project}` are not known: {error}")]
    Unavailable {
        project: ProjectName,
        error: ProjectUnavailable,
    },
    #[error("the project `{project}` has no directory on this machine")]
    NoDirectory { project: ProjectName },
    #[error("nothing can be placed on the machine `{machine}`")]
    NoMachine { machine: MachineName },
    /// A worktree in a checkout is one that no search finds.
    #[error("a workspace cannot be made in the checkout `{}`", path.display())]
    InCheckout { path: PathBuf },
    #[error("the project `{project}` has no repository yet")]
    NoRepository { project: ProjectName },
    #[error(
        "the project `{project}` has no repository yet: no `origin` names the one of {}",
        paths(clones)
    )]
    NoOrigin {
        project: ProjectName,
        clones: Vec<PathBuf>,
    },
    #[error("`{repository}` is no repository of the project `{project}`")]
    NotOfProject {
        repository: Repository,
        project: ProjectName,
    },
    /// This machine had no clone of one of the repositories, and could not make it. Nothing of the workspace is there.
    #[error("the machine `{machine}` could not clone with its own keys: {error}")]
    NotCloned {
        machine: MachineName,
        error: MakeCloneError,
    },
    /// The worktree of each is named after its repository, and so is a clone that is made.
    #[error("two of the repositories would have one directory, called `{name}`")]
    SameDirectory { name: String },
    #[error("there is no workspace `{parent}` in the project `{project}`")]
    NoParent {
        parent: WorkspaceAddress,
        project: ProjectName,
    },
    #[error("it is not known which names are taken: {error}")]
    NotRead { error: ReadTakenError },
    #[error("there is no branch `{branch}` to start from")]
    NoBase { branch: BranchName },
    #[error("there is no branch `{branch}` to check out")]
    NoBranch { branch: BranchName },
    #[error("there is a branch `{branch}` already")]
    BranchTaken { branch: BranchName },
    /// The clones had no branch that was asked for, and it could not be fetched.
    #[error("the branch `{branch}` is not on this machine, and could not be fetched: {error}")]
    NotFetched {
        branch: BranchName,
        error: FetchBranchError,
    },
    /// Only a proposal is refused so, and so are the next ones: a prompt may hold anything.
    #[error("{error}")]
    NoReference { error: ItemReferenceError },
    #[error(
        "no repository of the project `{project}` is called `{called}`, and none has that code"
    )]
    NoRepositoryCalled {
        called: String,
        project: ProjectName,
    },
    #[error("`{repository}` is a repository of the project `{project}`")]
    OfOtherProject {
        repository: Repository,
        project: ProjectName,
    },
    #[error("no project has {}/{}: add it to one first", repository.owner(), repository.name())]
    OfNoProject { repository: Repository },
    #[error("there is no #{number} in {}", one_of(repositories))]
    NoItem {
        number: ItemNumber,
        repositories: Vec<Repository>,
    },
    #[error("#{number} could not be looked up: {reason}")]
    NotLookedUp { number: ItemNumber, reason: String },
    #[error("#{number} is not known here: {host} is switched off")]
    ForgeSwitchedOff { number: ItemNumber, host: String },
    #[error("komrade knows no forge that `{repository}` is on")]
    NoForge { repository: Repository },
    /// Its branch is in a repository that no project names.
    #[error(
        "#{number} comes from a fork: its branch is in another repository, and komrade does not check that out"
    )]
    FromFork { number: ItemNumber },
    #[error("#{number} is on its own branch, `{branch}`, and on no other")]
    HasItsBranch {
        number: ItemNumber,
        branch: BranchName,
    },
    /// Only a proposal is refused so: a prompt is made into a branch.
    #[error("{error}")]
    NoBranchName { error: BranchNameError },
    #[error("the prompt gives no name of a workspace: choose one")]
    NoName,
    #[error("the name `{workspace}` is taken, or was once: choose another")]
    NameTaken { workspace: WorkspaceAddress },
    #[error("there is something at `{}` already: choose another name", path.display())]
    PathTaken { path: PathBuf },
    /// Git keeps no branch below another.
    #[error("there can be no branch `{branch}` next to the branch `{other}`")]
    BranchInTheWay {
        branch: BranchName,
        other: BranchName,
    },
    /// Git checks out no branch twice. One of a workspace that was cut off may be where I moved its worktree.
    #[error("the branch `{branch}` is checked out at `{}`", path.display())]
    BranchElsewhere { branch: BranchName, path: PathBuf },
    #[error("the workspace was not kept: {error}")]
    NotKept { error: WorkspaceStoreError },
    /// A worktree was not made. What was made before it was taken back.
    #[error("the workspace was not made, and none of its worktrees is left: {error}{}", and_directory(directory.as_deref()))]
    TakenBack {
        error: MakeWorktreeError,
        /// The directory of the workspace, when it stays: under a session, or with something in it that komrade did not
        /// make. The next workspace cannot have its name.
        directory: Option<Box<LeftBehind>>,
    },
    /// The workspace is kept, because something of it is there: it was cut off once before, or not everything could be
    /// taken back.
    #[error("the workspace `{workspace}` is there, and not all of its worktrees: {error}")]
    NotMade {
        workspace: WorkspaceAddress,
        error: Box<WorktreesNotMade>,
    },
    /// The next daemon that starts says that it was made.
    #[error(
        "the worktrees of the workspace `{workspace}` are there, and that was not kept: {error}"
    )]
    MadeNotKept {
        workspace: WorkspaceAddress,
        error: WorkspaceStoreError,
    },
}

/// That `directory` of a workspace stays which was not made, as the end of a sentence that says why it was not.
pub fn and_directory(directory: Option<&LeftBehind>) -> String {
    match directory {
        Some(LeftBehind { path, reason }) => format!(
            ". The directory `{}` was not removed, because {reason}",
            path.display()
        ),
        None => String::new(),
    }
}

/// A workspace that has no name yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Starting {
    pub(super) asked: StartWorkspace,
    wanted: Wanted,
    /// The directory of its project.
    project: PathBuf,
    /// The directory it goes in, below that.
    folder: PathBuf,
    checkouts: Vec<Checkout>,
    parent: Option<WorkspaceAddress>,
}

/// `repositories` by their names: `gizmos, gadgets or widgets`.
fn one_of(repositories: &[Repository]) -> String {
    let names: Vec<&str> = repositories.iter().map(Repository::name).collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, names)) => format!("{} or {last}", names.join(", ")),
        None => "any repository".to_owned(),
    }
}

/// What a new workspace is to be called, before it is known what is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    pub(super) name: WantedName,
    pub(super) branch: WantedBranch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WantedName {
    /// It is refused when it is taken.
    Chosen(WorkspaceName),
    /// It gets a number when it is taken.
    Proposed(WorkspaceName),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WantedBranch {
    /// A new one, which is refused when it is there.
    Chosen(BranchName),
    /// A new one, which gets a number when it is there.
    Proposed(BranchName),
    Existing(BranchName),
}

/// A workspace that waits for clones that are being made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Held {
    id: RequestId,
    pub(super) request: Request,
    /// The paths of the clones that are not there yet.
    clones: BTreeSet<PathBuf>,
}

/// What starting a workspace takes first.
enum Start {
    Named(Box<Starting>),
    /// These clones, by their paths, before anything else.
    Cloned(BTreeMap<PathBuf, RemoteUrl>),
}

/// One repository of a new workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Checkout {
    clone: PathBuf,
    /// The `origin` of that clone, which names the repository.
    origin: RemoteUrl,
    base: Option<BranchName>,
}

/// A workspace that has its name, and no worktrees yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Making {
    pub(super) workspace: Workspace,
    pub(super) worktrees: Vec<WorktreeToMake>,
    /// The `origin` of each worktree.
    pub(super) origins: Vec<RemoteUrl>,
    pub(super) if_one_fails: IfOneFails,
}

impl Starting {
    /// The branch that is to be checked out, and the clones that lack it in the repositories that I named.
    fn to_fetch(&self, taken: &Taken) -> Option<(BranchName, Vec<PathBuf>)> {
        let branch = self.wanted.branch.existing()?;
        let has = |clone: &PathBuf| {
            let branches = taken.branches.get(clone);
            branches.is_some_and(|branches| branches.contains(branch))
        };
        let clones = self.checkouts.iter().map(|checkout| &checkout.clone);
        let lacking: Vec<PathBuf> = clones.filter(|clone| !has(clone)).cloned().collect();
        let is_named = !self.asked.repositories.is_empty();
        (is_named && !lacking.is_empty()).then(|| (branch.clone(), lacking))
    }
}

impl WantedBranch {
    fn existing(&self) -> Option<&BranchName> {
        match self {
            Self::Existing(branch) => Some(branch),
            Self::Chosen(_) | Self::Proposed(_) => None,
        }
    }
}

impl Checkout {
    fn repository(&self) -> &Repository {
        self.origin.repository()
    }
}

impl Workspaces {
    pub(super) fn start(&mut self, id: RequestId, asked: StartWorkspace) -> Vec<Output> {
        let started = self.starting(&asked);
        let in_doubt = match &started {
            Ok(Start::Named(_)) => None,
            Ok(Start::Cloned(_)) => self.may_be_missing(&asked.project, None),
            Err(error) => self.may_be_missing(&asked.project, Some(error)),
        };
        if !self.was_looked_for.remove(&id)
            && let Some(directory) = in_doubt
            && let Some(searching) = self.look_at(id, &directory, Request::Start(asked.clone()))
        {
            return searching;
        }
        match started {
            Ok(Start::Named(starting)) => {
                let output = Output::ReadTaken {
                    id,
                    clones: starting
                        .checkouts
                        .iter()
                        .map(|checkout| checkout.clone.clone())
                        .collect(),
                    folder: starting.project.join(&starting.folder),
                    // Whoever makes a branch compares the one it starts from.
                    compare: BTreeSet::new(),
                };
                vec![self.wait(id, Step::Naming(*starting), output)]
            }
            Ok(Start::Cloned(clones)) => self.hold(id, Request::Start(asked), clones),
            Err(error) => vec![not_started(id, error)],
        }
    }

    /// The directory of `project`, when its disk may have gone or come back since the last search and nothing that a
    /// request does would notice: a clone is made in the empty directory where a disk was mounted as in any other.
    /// A worktree is not, because the branches of its clone, which is in the same directory, are read first.
    ///
    /// The request takes a clone first when it is not `refused`.
    pub(super) fn may_be_missing(
        &self,
        project: &ProjectName,
        refused: Option<&StartWorkspaceError>,
    ) -> Option<PathBuf> {
        let project = self.projects.get(project)?;
        let is_in_doubt = match refused {
            None => project.had_something(&self.this_machine, &self.found),
            Some(StartWorkspaceError::Unavailable { error, .. }) => {
                matches!(error, ProjectUnavailable::Emptied { .. })
            }
            Some(_) => false,
        };
        project.stated.directory.clone().filter(|_| is_in_doubt)
    }

    /// Holds `request` until `clones` are there, and asks for those that are not being made yet.
    pub(super) fn hold(
        &mut self,
        id: RequestId,
        request: Request,
        clones: BTreeMap<PathBuf, RemoteUrl>,
    ) -> Vec<Output> {
        self.held.push(Held {
            id,
            request,
            clones: clones.keys().cloned().collect(),
        });
        let mut outputs = Vec::new();
        for (path, url) in clones {
            if self.cloning.insert(path.clone(), url.clone()).is_none() {
                outputs.push(Output::Clone { url, path });
            }
        }
        outputs
    }

    /// The clone at `path` is there, or could not be made.
    pub(super) fn cloned(
        &mut self,
        path: &Path,
        cloned: Result<Option<BranchName>, MakeCloneError>,
    ) -> Vec<Output> {
        let Some(origin) = self.cloning.remove(path) else {
            return Vec::new();
        };
        let branch = match cloned {
            Ok(branch) => branch,
            Err(error) => {
                let (refused, held): (Vec<Held>, _) = mem::take(&mut self.held)
                    .into_iter()
                    .partition(|held| held.clones.contains(path));
                self.held = held;
                return refused
                    .into_iter()
                    .map(|held| {
                        let machine = self.this_machine.clone();
                        let error = error.clone();
                        let error = StartWorkspaceError::NotCloned { machine, error };
                        self.not_cloned(held.id, &held.request, error)
                    })
                    .collect();
            }
        };
        self.outdate(path);
        // A search that ran meanwhile may have found it.
        self.found
            .worktrees
            .retain(|worktree| worktree.path != path);
        self.found.worktrees.push(FoundWorktree {
            path: path.into(),
            origin: Some(origin),
            branch,
            kind: WorktreeKind::Clone,
        });
        for held in &mut self.held {
            held.clones.remove(path);
        }
        let (ready, held): (Vec<Held>, _) = mem::take(&mut self.held)
            .into_iter()
            .partition(|held| held.clones.is_empty());
        self.held = held;
        // Much may have changed since it was asked, so it is looked at anew.
        self.waiting
            .extend(ready.into_iter().map(|held| (held.id, held.request)));
        Vec::new()
    }

    pub(super) fn taken_read(
        &mut self,
        id: RequestId,
        taken: Result<Taken, ReadTakenError>,
        now: DateTime<Utc>,
    ) -> Vec<Output> {
        if let Some(proposing) = self.proposing.remove(&id) {
            return vec![self.proposed(id, proposing, taken)];
        }
        let making = match self.take_step(id) {
            Some(Step::Naming(starting)) => {
                let was_fetched = self.was_fetched.remove(&id);
                match taken {
                    Ok(taken) => {
                        if !was_fetched && let Some((branch, clones)) = starting.to_fetch(&taken) {
                            self.fetching.insert(id, starting.asked);
                            return vec![Output::FetchBranch { id, clones, branch }];
                        }
                        self.placed_among(starting, &taken)
                    }
                    Err(error) => Err(StartWorkspaceError::NotRead { error }),
                }
            }
            Some(Step::Joining(joining)) => return self.joined_among(id, *joining, taken),
            Some(Step::Resuming(resuming)) => {
                let workspace = resuming.workspace.clone();
                let making = taken
                    .map_err(|error| StartWorkspaceError::NotRead { error })
                    .and_then(|taken| self.made_again(resuming, &taken));
                return vec![match making {
                    Ok(making) => self.make(id, making),
                    Err(error) => not_made(id, &workspace, error),
                }];
            }
            step => return self.not_now(id, step),
        };
        vec![match making {
            Ok(mut making) => {
                making.workspace.place(now);
                let workspace = making.workspace.clone();
                self.tried_last(&workspace.parts().address, LastTry::Begun);
                self.wait(id, Step::Placing(making), Output::Save { id, workspace })
            }
            Err(error) => not_started(id, error),
        }]
    }

    /// The branch that the request `id` checks out was fetched, or could not be.
    pub(super) fn branch_fetched(
        &mut self,
        id: RequestId,
        fetched: Result<(), FetchBranchError>,
    ) -> Vec<Output> {
        let Some(asked) = self.fetching.remove(&id) else {
            return Vec::new();
        };
        if let Err(error) = fetched
            && let Some(StartOn::New { branch } | StartOn::Existing { branch }) = asked.branch
        {
            return vec![not_started(
                id,
                StartWorkspaceError::NotFetched { branch, error },
            )];
        }
        // Much may have changed since it was asked, so it is looked at anew.
        self.was_fetched.insert(id);
        self.waiting.push_back((id, Request::Start(asked)));
        Vec::new()
    }

    /// The workspace of `making` was kept.
    pub(super) fn placed(&mut self, id: RequestId, making: Making) -> Vec<Output> {
        self.keep(&making.workspace);
        let workspace = making.workspace.clone();
        vec![
            Output::Emit(WorkspacesEvent::WorkspacePlaced {
                workspace,
                how: Placed::Started,
                asked_by: self.who_asked(id),
            }),
            self.make(id, making),
        ]
    }

    /// Has the worktrees of `making` made.
    pub(super) fn make(&mut self, id: RequestId, making: Making) -> Output {
        let worktrees = making.worktrees.clone();
        let output = Output::MakeWorktrees {
            id,
            worktrees,
            if_one_fails: making.if_one_fails.clone(),
        };
        self.wait(id, Step::Making(making), output)
    }

    /// Keeps that every worktree of `workspace` was made.
    pub(super) fn settle(&mut self, id: RequestId, mut workspace: Workspace) -> Output {
        let before = workspace.clone();
        workspace.worktrees_made();
        let output = Output::Save {
            id,
            workspace: workspace.clone(),
        };
        let step = Step::Settling { workspace, before };
        self.wait(id, step, output)
    }

    pub(super) fn worktrees_made(
        &mut self,
        id: RequestId,
        made: Result<(), WorktreesNotMade>,
    ) -> Vec<Output> {
        let Making {
            workspace,
            worktrees,
            origins,
            if_one_fails,
        } = match self.take_step(id) {
            Some(Step::Making(making)) => making,
            step => return self.not_now(id, step),
        };
        for worktree in &worktrees {
            self.outdate(&worktree.path);
        }
        if let Err(WorktreesNotMade {
            error,
            left,
            directory,
        }) = made
        {
            let is_taken_back = matches!(if_one_fails, IfOneFails::TakeBack { .. })
                && !matches!(error, MakeWorktreeError::HalfMade { .. })
                && left.is_empty();
            if let (true, Some(Unfinished::Adding { repository })) =
                (is_taken_back, &workspace.parts().unfinished)
            {
                let repository = repository.clone();
                return vec![self.leave_out(id, workspace, repository, error)];
            }
            if is_taken_back {
                let output = Output::Withdraw {
                    id,
                    workspace: workspace.parts().address.clone(),
                };
                return vec![self.wait(
                    id,
                    Step::TakingBack {
                        workspace,
                        error,
                        directory,
                    },
                    output,
                )];
            }
            if matches!(error, MakeWorktreeError::GitAtWork { .. }) {
                self.tried_last(&workspace.parts().address, LastTry::MetGit);
            }
            let error = StartWorkspaceError::NotMade {
                workspace: workspace.parts().address.clone(),
                error: Box::new(WorktreesNotMade {
                    error,
                    left,
                    directory,
                }),
            };
            return vec![not_made(id, &workspace, error)];
        }
        // A search that ran meanwhile may have found them.
        self.found
            .worktrees
            .retain(|found| worktrees.iter().all(|made| made.path != found.path));
        self.found
            .worktrees
            .extend(
                worktrees
                    .into_iter()
                    .zip(origins)
                    .map(|(made, origin)| FoundWorktree {
                        path: made.path,
                        origin: Some(origin),
                        branch: Some(made.branch),
                        kind: WorktreeKind::Linked,
                    }),
            );
        vec![self.settle(id, workspace)]
    }

    /// The record of `workspace` was withdrawn, whose worktrees were not made because of `error`, or that was not kept.
    pub(super) fn withdrawn(
        &mut self,
        id: RequestId,
        workspace: Workspace,
        error: MakeWorktreeError,
        directory: Option<Box<LeftBehind>>,
        withdrawn: Result<(), WorkspaceStoreError>,
    ) -> Vec<Output> {
        if withdrawn.is_err() {
            // It is there again when the daemon starts, which tries to make it.
            let workspace = workspace.into_parts().address;
            let left = Vec::new();
            let error = Box::new(WorktreesNotMade {
                error,
                left,
                directory,
            });
            let error = StartWorkspaceError::NotMade { workspace, error };
            return vec![not_started(id, error)];
        }
        self.last_tries.remove(&workspace.parts().address);
        if let Some(Project {
            kept: Kept::Loaded { workspaces, .. },
            ..
        }) = self.projects.get_mut(&workspace.parts().address.project)
        {
            workspaces.remove(&workspace.parts().address);
        }
        vec![
            Output::Emit(WorkspacesEvent::WorkspaceWithdrawn { workspace }),
            not_started(id, StartWorkspaceError::TakenBack { error, directory }),
        ]
    }

    /// What starting the workspace that is `asked` for takes, when it can start.
    fn starting(&self, asked: &StartWorkspace) -> Result<Start, StartWorkspaceError> {
        let wanted = self.wanted(asked)?;
        let (starting, missing) = self.prepared(asked, wanted)?;
        if missing.is_empty() {
            return Ok(Start::Named(Box::new(starting)));
        }
        // What is refused whatever is in the clones is refused before they are made.
        let within = starting.project.join(&starting.folder);
        not_within(&within, missing.keys())?;
        let taken = Taken {
            entries: missing
                .keys()
                .filter_map(|path| name_in(&within, path))
                .collect(),
            ..Taken::default()
        };
        self.named(starting, &taken)?;
        Ok(Start::Cloned(missing))
    }

    /// What the workspace that is `asked` for is to be called.
    fn wanted(&self, asked: &StartWorkspace) -> Result<Wanted, StartWorkspaceError> {
        let chosen = asked.name.clone().map(WantedName::Chosen);
        if let Some(on) = &asked.branch {
            let (StartOn::New { branch } | StartOn::Existing { branch }) = on;
            let name = chosen
                .or_else(|| name_of_branch(branch).map(WantedName::Proposed))
                .ok_or(StartWorkspaceError::NoName)?;
            let branch = match on {
                StartOn::New { branch } => WantedBranch::Chosen(branch.clone()),
                StartOn::Existing { branch } => WantedBranch::Existing(branch.clone()),
            };
            return Ok(Wanted { name, branch });
        }
        let words = self.naming.words_of(&asked.prompt);
        let (branch, proposed) = if words.is_none() {
            (None, None)
        } else {
            (
                BranchName::new(&words.branch()).ok(),
                discovered::proposed_name(&words.directory()),
            )
        };
        let name = chosen
            .or_else(|| {
                let proposed = proposed.filter(|_| branch.is_some());
                proposed.map(WantedName::Proposed)
            })
            .ok_or(StartWorkspaceError::NoName)?;
        let branch = match (branch, &name) {
            (Some(branch), _) => branch,
            (None, WantedName::Chosen(name) | WantedName::Proposed(name)) => {
                BranchName::new(name.as_str()).map_err(|_| StartWorkspaceError::NoName)?
            }
        };
        Ok(Wanted {
            name,
            branch: WantedBranch::Proposed(branch),
        })
    }

    /// The workspace that is `asked` for with the clones it takes, and those of them that are not there, by their paths.
    pub(super) fn prepared(
        &self,
        asked: &StartWorkspace,
        wanted: Wanted,
    ) -> Result<(Starting, BTreeMap<PathBuf, RemoteUrl>), StartWorkspaceError> {
        let (project, workspaces, _) = self.loaded_project(&asked.project)?;
        let directory = project.stated.directory.as_deref().ok_or_else(|| {
            StartWorkspaceError::NoDirectory {
                project: asked.project.clone(),
            }
        })?;
        if let Placement::Machine { machine } = &asked.placement
            && machine != &self.this_machine
        {
            return Err(StartWorkspaceError::NoMachine {
                machine: machine.clone(),
            });
        }
        let folder = self.directory_of(&asked.project, workspaces, &asked.folders);
        let within = directory.join(&folder);
        let found = self.found.worktrees.iter().map(|worktree| &worktree.path);
        not_within(&within, found.chain(self.cloning.keys()))?;
        let stacked_on = match &asked.parent {
            Some(parent) => {
                Some(
                    workspaces
                        .get(parent)
                        .ok_or_else(|| StartWorkspaceError::NoParent {
                            parent: parent.clone(),
                            project: asked.project.clone(),
                        })?,
                )
            }
            None => None,
        };
        let mut checkouts = Vec::new();
        let mut missing = BTreeMap::new();
        for repository in self.repositories(asked, project)? {
            let (clone, origin) = match self.clone_of(&asked.project, &repository, &within) {
                Some((clone, origin)) => (clone.to_path_buf(), origin.clone()),
                None => {
                    let path = self.path_of_clone(&asked.project, directory, &repository)?;
                    let url = self.url_of(project, &repository);
                    if missing.insert(path.clone(), url.clone()).is_some() {
                        return Err(StartWorkspaceError::SameDirectory {
                            name: name_in(directory, &path).unwrap_or_default(),
                        });
                    }
                    (path, url)
                }
            };
            let named = asked.base.clone().or_else(|| {
                stacked_on?
                    .parts()
                    .repositories
                    .iter()
                    .find(|touched| touched.repository == repository)?
                    .branches
                    .last()
                    .cloned()
            });
            // A branch that is there starts from nothing.
            let base = named.filter(|_| wanted.branch.existing().is_none());
            checkouts.push(Checkout {
                clone,
                origin,
                base,
            });
        }
        // A workspace that starts from a branch of another is stacked on it.
        let parent = stacked_on
            .or_else(|| {
                checkouts
                    .iter()
                    .find_map(|it| owner_of(workspaces, it.repository(), it.base.as_ref()?))
            })
            .map(|parent| parent.parts().address.clone());
        let starting = Starting {
            project: directory.to_path_buf(),
            folder,
            checkouts,
            parent,
            wanted,
            asked: asked.clone(),
        };
        Ok((starting, missing))
    }

    /// `starting` under its name, once it is known what is `taken`.
    pub(super) fn placed_among(
        &self,
        starting: Starting,
        taken: &Taken,
    ) -> Result<Making, StartWorkspaceError> {
        let checkouts = match starting.wanted.branch.existing() {
            Some(branch) => with_branch(starting.checkouts, branch, &starting.asked, taken)?,
            None => with_bases(starting.checkouts, &starting.asked, taken)?,
        };
        let starting = Starting {
            checkouts,
            ..starting
        };
        self.named(starting, taken)
    }

    /// Where `branch` of one of `clones` is checked out, each of which is one of `project`, by its repository: in that
    /// project, or wherever git says in `taken` that a worktree of the clone is.
    ///
    /// One that was found comes first, because its path is the one that its project has it under.
    pub(super) fn checked_out<'a>(
        &'a self,
        project: &ProjectName,
        branch: &BranchName,
        clones: impl Iterator<Item = (&'a Repository, &'a Path)> + Clone,
        taken: &'a Taken,
    ) -> Option<&'a Path> {
        let mut worktrees = self.found.worktrees.iter();
        let found = worktrees
            .find(|worktree| {
                worktree.branch.as_ref() == Some(branch)
                    && worktree
                        .repository()
                        .is_some_and(|it| clones.clone().any(|(other, _)| other == it))
                    && self
                        .project_at(&worktree.path)
                        .is_some_and(|(name, _, _)| name == project)
            })
            .map(|worktree| worktree.path.as_path());
        let mut clones = clones;
        found.or_else(|| {
            clones
                .find_map(|(_, clone)| taken.checked_out.get(clone)?.get(branch))
                .map(PathBuf::as_path)
        })
    }

    /// The project `name` with its workspaces and the addresses that are not used again, once they were read.
    #[expect(clippy::type_complexity, reason = "three views of one project")]
    pub(super) fn loaded_project(
        &self,
        name: &ProjectName,
    ) -> Result<
        (
            &Project,
            &BTreeMap<WorkspaceAddress, Workspace>,
            &BTreeSet<WorkspaceAddress>,
        ),
        StartWorkspaceError,
    > {
        let project = self
            .projects
            .get(name)
            .ok_or_else(|| match self.elsewhere.get(name) {
                Some(hub) => StartWorkspaceError::OnOtherHub {
                    project: name.clone(),
                    hub: hub.clone(),
                },
                None => StartWorkspaceError::NoProject {
                    project: name.clone(),
                },
            })?;
        // A clone that was not found yet would be made once more.
        match project.contents() {
            Ok((workspaces, retired)) => Ok((project, workspaces, retired)),
            Err(NotReady::Reading) => Err(StartWorkspaceError::NotLoaded {
                project: name.clone(),
            }),
            Err(NotReady::Unavailable { error }) => Err(StartWorkspaceError::Unavailable {
                project: name.clone(),
                error,
            }),
        }
    }

    /// Every repository of `project`: those that were named for it, and those it has a clone of.
    pub(super) fn repositories_of(
        &self,
        name: &ProjectName,
        project: &Project,
    ) -> BTreeSet<Repository> {
        let named = project.named().map(|named| named.repository().clone());
        let clones = self.clones(name);
        named
            .chain(clones.map(|(_, _, origin)| origin.repository().clone()))
            .collect()
    }

    /// Why nothing can be started in `project`, which has no repository: with its clones, when there are some and
    /// nothing says of which repository.
    pub(super) fn no_repository(&self, project: &ProjectName) -> StartWorkspaceError {
        let whole = self.found.worktrees.iter();
        let whole = whole
            .filter(|it| it.kind == WorktreeKind::Clone && it.origin.is_none())
            .map(|it| &it.path);
        let bare = self.found.bare_clones.iter();
        let bare = bare.filter(|it| it.origin.is_none()).map(|it| &it.path);
        let clones: Vec<PathBuf> = whole
            .chain(bare)
            .filter(|path| {
                self.project_at(path)
                    .is_some_and(|(name, _, _)| name == project)
            })
            .cloned()
            .collect();
        let project = project.clone();
        match clones.is_empty() {
            true => StartWorkspaceError::NoRepository { project },
            false => StartWorkspaceError::NoOrigin { project, clones },
        }
    }

    /// The repositories that the workspace that is `asked` for touches, each once.
    fn repositories(
        &self,
        asked: &StartWorkspace,
        project: &Project,
    ) -> Result<Vec<Repository>, StartWorkspaceError> {
        let known = self.repositories_of(&asked.project, project);
        let mut touched = Vec::<Repository>::new();
        for repository in &asked.repositories {
            if !known.contains(repository) {
                return Err(StartWorkspaceError::NotOfProject {
                    repository: repository.clone(),
                    project: asked.project.clone(),
                });
            }
            if !touched.contains(repository) {
                touched.push(repository.clone());
            }
        }
        if touched.is_empty() {
            let default_set: BTreeSet<Repository> = project
                .stated
                .default_repositories
                .iter()
                .map(|named| named.repository().clone())
                .collect();
            touched.extend(if default_set.is_empty() {
                known
            } else {
                default_set
            });
        }
        if touched.is_empty() {
            return Err(self.no_repository(&asked.project));
        }
        let fits = fit_together(&touched.iter().collect::<Vec<_>>());
        fits.map_err(does_not_fit)?;
        Ok(touched)
    }

    /// Every place below the directory of `project` that a worktree can be made from, with its `origin`: the
    /// clones, and the worktrees of one, which may be elsewhere.
    pub(super) fn clones(
        &self,
        project: &ProjectName,
    ) -> impl Iterator<Item = (&Path, WorktreeKind, &RemoteUrl)> {
        let bare = self.found.bare_clones.iter().filter_map(|clone| {
            let origin = clone.origin.as_ref()?;
            Some((clone.path.as_path(), WorktreeKind::Clone, origin))
        });
        let whole = |worktree: &&FoundWorktree| worktree.kind != WorktreeKind::HalfMade;
        let worktrees = self
            .found
            .worktrees
            .iter()
            .filter(whole)
            .filter_map(|worktree| {
                Some((
                    worktree.path.as_path(),
                    worktree.kind,
                    worktree.origin.as_ref()?,
                ))
            });
        bare.chain(worktrees).filter(move |(path, _, _)| {
            self.project_at(path)
                .is_some_and(|(name, _, _)| name == project)
        })
    }

    /// The clone of `repository` that a worktree in `within` shares: the nearest one, because a folder may have a
    /// clone of its own, and of those the one nearest to the top. With its `origin`.
    pub(super) fn clone_of(
        &self,
        project: &ProjectName,
        repository: &Repository,
        within: &Path,
    ) -> Option<(&Path, &RemoteUrl)> {
        let shared = |path: &Path| {
            path.components()
                .zip(within.components())
                .take_while(|(one, other)| one == other)
                .count()
        };
        self.clones(project)
            .filter(|(_, _, origin)| origin.repository() == repository)
            .min_by_key(|(path, kind, _)| {
                (
                    Reverse(shared(path)),
                    *kind != WorktreeKind::Clone,
                    path.components().count(),
                    *path,
                )
            })
            .map(|(path, _, origin)| (path, origin))
    }

    /// Where the clone of `repository` goes that this machine lacks: in `directory`, the one of `project`.
    pub(super) fn path_of_clone(
        &self,
        project: &ProjectName,
        directory: &Path,
        repository: &Repository,
    ) -> Result<PathBuf, StartWorkspaceError> {
        // No search looks into a hidden directory.
        let path = directory.join(repository.name().trim_start_matches('.'));
        let is_of_project = self
            .project_at(&path)
            .is_some_and(|(name, _, _)| name == project);
        let is_free = self
            .cloning
            .get(&path)
            .is_none_or(|other| other.repository() == repository);
        if is_of_project && is_free {
            Ok(path)
        } else {
            Err(StartWorkspaceError::NotCloned {
                machine: self.this_machine.clone(),
                error: MakeCloneError::PathTaken { path },
            })
        }
    }

    /// The URL to clone `repository` from: the one it was named by for `project`, or the `origin` of a clone
    /// elsewhere on this machine. Otherwise one in the form that most checkouts of its host have here, or over SSH.
    pub(super) fn url_of(&self, project: &Project, repository: &Repository) -> RemoteUrl {
        let origins = || {
            let bare = self.found.bare_clones.iter();
            let bare = bare.filter_map(|clone| clone.origin.as_ref());
            let worktrees = self.found.worktrees.iter();
            bare.chain(worktrees.filter_map(|worktree| worktree.origin.as_ref()))
        };
        let real = project
            .named()
            .filter_map(NamedRepository::url)
            .chain(origins())
            .find(|url| url.repository() == repository);
        if let Some(url) = real {
            return url.clone();
        }
        let mut alike = BTreeMap::<RemoteUrl, usize>::new();
        for url in origins().filter_map(|origin| origin.in_same_form(repository)) {
            *alike.entry(url).or_default() += 1;
        }
        alike
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map_or_else(|| RemoteUrl::ssh(repository), |(url, _)| url)
    }

    /// The directory of `folders`, below the one of `project`: the one that is there, whose name need not be the
    /// folder's, and one called after the folder where none is.
    pub(super) fn directory_of(
        &self,
        project: &ProjectName,
        workspaces: &BTreeMap<WorkspaceAddress, Workspace>,
        folders: &[FolderName],
    ) -> PathBuf {
        let found = self.found.worktrees.iter().filter_map(|worktree| {
            let (name, _, directory) = self.project_at(&worktree.path)?;
            (name == project).then_some(directory)
        });
        let known: Vec<WorkspaceDir> = workspaces
            .values()
            .filter(|workspace| workspace.parts().machine == self.this_machine)
            .map(|workspace| workspace.parts().directory.clone())
            .chain(found)
            .collect();
        let (depth, nearest) = known
            .iter()
            .filter_map(|directory| directory.as_path().parent())
            .flat_map(Path::ancestors)
            .filter_map(|directory| {
                let names = discovered::folder_names(directory).ok()?;
                folders
                    .starts_with(&names)
                    .then_some((names.len(), directory))
            })
            .max_by_key(|(depth, _)| *depth)
            .unwrap_or((0, Path::new("")));
        let mut directory = nearest.to_path_buf();
        directory.extend(folders[depth..].iter().map(FolderName::as_str));
        directory
    }

    /// The workspace of `starting` under a name and on a branch that are not `taken`.
    pub(super) fn named(
        &self,
        starting: Starting,
        taken: &Taken,
    ) -> Result<Making, StartWorkspaceError> {
        let Starting {
            asked,
            wanted,
            project,
            folder,
            checkouts,
            parent,
        } = starting;
        let (of_project, workspaces, retired) = self.loaded_project(&asked.project)?;
        let layout = if self.repositories_of(&asked.project, of_project).len() > 1 {
            Layout::HoldsWorktrees
        } else {
            Layout::IsWorktree
        };

        let mut branches: BTreeSet<&BranchName> = taken.branches.values().flatten().collect();
        // One that is not made yet has its branches too. One that was archived has let go of them: git says which are there.
        branches.extend(workspaces.values().flat_map(|workspace| {
            let touched = checkouts.iter().map(|it| it.repository());
            touched.flat_map(|repository| workspace.branches_held(repository))
        }));
        let address = |name: WorkspaceName| WorkspaceAddress {
            project: asked.project.clone(),
            folders: asked.folders.clone(),
            name,
        };
        let is_used = |address: &WorkspaceAddress| {
            workspaces.contains_key(address) || retired.contains(address)
        };
        let within = project.join(&folder);
        // A clone that is being made goes there, and one that was made may have come after `taken` was read.
        let bare = self.found.bare_clones.iter().map(|clone| &clone.path);
        let known: Vec<String> = self
            .cloning
            .keys()
            .chain(self.found.worktrees.iter().map(|worktree| &worktree.path))
            .chain(bare)
            .filter_map(|path| name_in(&within, path))
            .collect();
        // The file system may take two names for one that differ in case alone.
        let is_there = |name: &WorkspaceName| {
            taken
                .entries
                .iter()
                .chain(&known)
                .any(|entry| entry.eq_ignore_ascii_case(name.as_str()))
        };

        if let WantedBranch::Chosen(branch) | WantedBranch::Proposed(branch) = &wanted.branch
            && let Some(other) = branches.iter().find(|other| is_below(branch, other))
        {
            return Err(StartWorkspaceError::BranchInTheWay {
                branch: branch.clone(),
                other: (*other).clone(),
            });
        }
        let is_free = |branch: &BranchName| {
            !branches
                .iter()
                .any(|other| is_same(branch, other) || is_below(other, branch))
        };
        match &wanted.branch {
            WantedBranch::Existing(branch) => {
                let clones = checkouts
                    .iter()
                    .map(|it| (it.repository(), it.clone.as_path()));
                if let Some(path) = self.checked_out(&asked.project, branch, clones, taken) {
                    return Err(StartWorkspaceError::BranchElsewhere {
                        branch: branch.clone(),
                        path: path.to_path_buf(),
                    });
                }
            }
            WantedBranch::Chosen(branch) if !is_free(branch) => {
                return Err(StartWorkspaceError::BranchTaken {
                    branch: branch.clone(),
                });
            }
            WantedBranch::Chosen(_) | WantedBranch::Proposed(_) => {}
        }
        // One number for both, so that a workspace and its branch are found by each other.
        let numbered = |number| match &wanted.branch {
            WantedBranch::Proposed(branch) => numbered_branch(branch, number),
            WantedBranch::Chosen(branch) | WantedBranch::Existing(branch) => Some(branch.clone()),
        };
        let is_free = |branch: &BranchName| match &wanted.branch {
            WantedBranch::Proposed(_) => is_free(branch),
            WantedBranch::Chosen(_) | WantedBranch::Existing(_) => true,
        };
        let (address, branch) = match wanted.name {
            WantedName::Chosen(name) => {
                let address = address(name);
                if is_used(&address) {
                    return Err(StartWorkspaceError::NameTaken { workspace: address });
                }
                if is_there(&address.name) {
                    return Err(StartWorkspaceError::PathTaken {
                        path: within.join(address.name.as_str()),
                    });
                }
                let branch = (1..).filter_map(numbered).find(is_free);
                branch.map(|branch| (address, branch))
            }
            WantedName::Proposed(name) => (1..)
                .filter_map(|number| {
                    Some((address(numbered_name(&name, number)?), numbered(number)?))
                })
                .find(|(address, branch)| {
                    !is_used(address) && !is_there(&address.name) && is_free(branch)
                }),
        }
        .ok_or(StartWorkspaceError::NoName)?;
        let is_there_already = wanted.branch.existing().is_some();

        let directory = WorkspaceDir::new(&folder.join(address.name.as_str()))
            .map_err(|_| StartWorkspaceError::NoName)?;
        let started = Workspace::started(ToStart {
            address,
            machine: self.this_machine.clone(),
            directory,
            layout,
            prompt: asked.prompt,
            placement: asked.placement,
            parent,
            repositories: checkouts
                .iter()
                .map(|checkout| WorkspaceRepository {
                    repository: checkout.repository().clone(),
                    branches: vec![branch.clone()],
                    base: checkout.base.clone(),
                })
                .collect(),
        });
        let workspace = started.map_err(does_not_fit)?;
        let origins = checkouts.iter().map(|it| it.origin.clone()).collect();
        let worktrees = workspace
            .worktrees(&project)
            .into_iter()
            .zip(checkouts)
            .map(|(path, checkout)| WorktreeToMake {
                clone: checkout.clone,
                path,
                branch: branch.clone(),
                start: match checkout.base {
                    _ if is_there_already => BranchStart::Existing,
                    Some(base) => BranchStart::Branch { base },
                    None => BranchStart::DefaultBranch,
                },
                at_path: AtPath::Nothing,
            })
            .collect();
        let directory = workspace.parts().directory.below(&project);
        let if_one_fails = IfOneFails::TakeBack {
            within: project,
            directory_above: workspace.has_directory_above().then(|| directory.clone()),
        };
        Ok(Making {
            workspace,
            worktrees,
            origins,
            if_one_fails,
        })
    }
}

/// Refuses a workspace in the directory `within` when that is in one of `checkouts`.
pub(super) fn not_within<'a>(
    within: &Path,
    mut checkouts: impl Iterator<Item = &'a PathBuf>,
) -> Result<(), StartWorkspaceError> {
    match checkouts.find(|checkout| within.starts_with(checkout)) {
        Some(path) => Err(StartWorkspaceError::InCheckout { path: path.clone() }),
        None => Ok(()),
    }
}

/// The name of `path` in `directory`, when it is directly in it.
pub(super) fn name_in(directory: &Path, path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    (path.parent()? == directory).then(|| name.into_owned())
}

/// The name of a workspace on `branch`: its last part, `offset-overflow` for `fix/offset-overflow`.
pub(super) fn name_of_branch(branch: &BranchName) -> Option<WorkspaceName> {
    discovered::proposed_name(branch.as_str().rsplit('/').next()?)
}

/// Those of `checkouts` whose clone has `branch`: every one, when I named the repositories.
fn with_branch(
    checkouts: Vec<Checkout>,
    branch: &BranchName,
    asked: &StartWorkspace,
    taken: &Taken,
) -> Result<Vec<Checkout>, StartWorkspaceError> {
    let (having, lacking): (Vec<Checkout>, Vec<Checkout>) =
        checkouts.into_iter().partition(|checkout| {
            let branches = taken.branches.get(&checkout.clone);
            branches.is_some_and(|branches| branches.contains(branch))
        });
    if having.is_empty() || !(asked.repositories.is_empty() || lacking.is_empty()) {
        return Err(StartWorkspaceError::NoBranch {
            branch: branch.clone(),
        });
    }
    Ok(having)
}

/// `checkouts`, each with a base that its clone has.
///
/// A base that I named may be in some of the repositories alone, and the others start from their default branch. The
/// branch of a parent is in each repository for which that one lists it.
fn with_bases(
    mut checkouts: Vec<Checkout>,
    asked: &StartWorkspace,
    taken: &Taken,
) -> Result<Vec<Checkout>, StartWorkspaceError> {
    let has = |checkout: &Checkout, base: &BranchName| {
        taken
            .branches
            .get(&checkout.clone)
            .is_some_and(|branches| branches.contains(base))
    };
    let missing = match &asked.base {
        Some(base) => (!checkouts.iter().any(|it| has(it, base))).then_some(base),
        None => checkouts
            .iter()
            .find_map(|it| it.base.as_ref().filter(|base| !has(it, base))),
    };
    if let Some(branch) = missing {
        return Err(StartWorkspaceError::NoBase {
            branch: branch.clone(),
        });
    }
    for checkout in &mut checkouts {
        if checkout
            .base
            .as_ref()
            .is_some_and(|base| !has(checkout, base))
        {
            checkout.base = None;
        }
    }
    Ok(checkouts)
}

/// Whether git may keep `one` and `other` in one file: the file system need not tell them apart by case.
pub(super) fn is_same(one: &BranchName, other: &BranchName) -> bool {
    one.as_str().eq_ignore_ascii_case(other.as_str())
}

/// Whether `branch` is below `other`, as `feat/login` is below `feat`: git cannot have both.
pub(super) fn is_below(branch: &BranchName, other: &BranchName) -> bool {
    let (branch, other) = (branch.as_str(), other.as_str());
    branch
        .split_at_checked(other.len())
        .is_some_and(|(above, rest)| rest.starts_with('/') && above.eq_ignore_ascii_case(other))
}

fn numbered_branch(branch: &BranchName, number: usize) -> Option<BranchName> {
    match number {
        1 => Some(branch.clone()),
        _ => BranchName::new(&format!("{branch}-{number}")).ok(),
    }
}

/// `name` with `number` after it, cut so that it is no longer than a name may be.
fn numbered_name(name: &WorkspaceName, number: usize) -> Option<WorkspaceName> {
    if number == 1 {
        return Some(name.clone());
    }
    let suffix = format!("-{number}");
    let mut text = name.as_str().to_owned();
    text.truncate(WorkspaceName::LONGEST - suffix.len());
    WorkspaceName::new(&format!("{}{suffix}", text.trim_end_matches('-'))).ok()
}

/// Why no workspace starts on its repositories.
fn does_not_fit(error: WorkspaceError) -> StartWorkspaceError {
    match error {
        WorkspaceError::SameDirectory { name } => StartWorkspaceError::SameDirectory { name },
        // One that is there twice has one directory too.
        WorkspaceError::RepositoryTwice { repository } => StartWorkspaceError::SameDirectory {
            name: repository.name().to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_a_number_is_no_longer_than_a_name_may_be() {
        let long = WorkspaceName::new(&"a".repeat(WorkspaceName::LONGEST)).expect("a name");

        let second = numbered_name(&long, 12).expect("a name");

        assert_eq!(second.as_str().len(), WorkspaceName::LONGEST);
        assert!(second.as_str().ends_with("a-12"));
    }

    #[test]
    fn a_branch_is_below_another_only_after_a_slash() {
        let branch = |text: &str| BranchName::new(text).expect("a branch");

        assert!(is_below(&branch("feat/login"), &branch("Feat")));
        assert!(!is_below(&branch("feature"), &branch("feat")));
        assert!(!is_below(&branch("feat"), &branch("feat")));
        assert!(!is_below(&branch("é/x"), &branch("a")));
    }
}
