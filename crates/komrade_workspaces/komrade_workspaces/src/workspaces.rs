//! The workspaces of a hub as a state machine: what a request does to them, and what follows from it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use komrade_kernel::{BranchName, FactoryName, MachineName, WorkspaceAddress, WorkspaceName};

use crate::contracts::{KeptWorkspaces, WorkspaceStoreError};
use crate::discovered::{self, Discovered, FoundWorktree};
use crate::workspace::{Workspace, WorkspaceDir, WorkspaceRepository};

/// The workspaces of the factories that this daemon is the hub of, and the worktrees that its machine found.
///
/// It hears of each factory ([`Input::FactoryStated`]), asks for what was kept of it ([`Output::Load`]), and hands out
/// no name in it before it knows that.
///
/// It carries out one request at a time, and the others wait: a workspace is there once it was kept
/// ([`Output::Save`], [`Input::Saved`]), and when it could not be, the request is refused and nothing changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspaces {
    this_machine: MachineName,
    factories: BTreeMap<FactoryName, Factory>,
    /// Every worktree of the last search.
    found: Vec<FoundWorktree>,
    pending: Option<(RequestId, Workspace)>,
    waiting: VecDeque<(RequestId, Request)>,
}

/// What is known of one factory.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Factory {
    directory: Option<PathBuf>,
    kept: Kept,
}

/// What was kept of the workspaces of a factory.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kept {
    /// It was asked for, and is on its way.
    Loading,
    /// It could not be read, so no name is handed out.
    Unavailable { error: WorkspaceStoreError },
    Loaded {
        workspaces: BTreeMap<WorkspaceAddress, Workspace>,
        retired: BTreeSet<WorkspaceAddress>,
    },
}

/// A factory whose hub this daemon is, with its directory on this machine, when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubFactory {
    pub name: FactoryName,
    pub directory: Option<PathBuf>,
}

/// What names a request, so the edge knows which answer is whose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn number(self) -> u64 {
        self.0
    }
}

/// What a client asks of the workspaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Make the discovered worktree at `path` a workspace of the factory it is below, called `name`, or by the name
    /// that komrade proposes from its directory.
    Adopt {
        path: PathBuf,
        name: Option<WorkspaceName>,
    },
}

/// What a [`Request`] is answered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Adopted(Result<Workspace, AdoptError>),
}

/// Why a worktree was not adopted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdoptError {
    #[error("no worktree was found at `{}`", path.display())]
    NoWorktree { path: PathBuf },
    #[error("`{}` is below the directory of no factory", path.display())]
    NoFactory { path: PathBuf },
    #[error("`{}` is the workspace `{workspace}` already", path.display())]
    Adopted {
        path: PathBuf,
        workspace: WorkspaceAddress,
    },
    #[error("the workspaces of the factory `{factory}` are still being read")]
    NotLoaded { factory: FactoryName },
    #[error("the workspaces of the factory `{factory}` are not known: {error}")]
    Unavailable {
        factory: FactoryName,
        error: WorkspaceStoreError,
    },
    #[error("the directory `{directory}` gives no name of a folder")]
    NoFolderName { directory: String },
    #[error("`{}` gives no name of a workspace: choose one", path.display())]
    NoName { path: PathBuf },
    #[error("the name `{workspace}` is taken, or was once: choose another")]
    NameTaken { workspace: WorkspaceAddress },
    #[error("the branch `{branch}` is the workspace `{workspace}`'s")]
    BranchTaken {
        branch: BranchName,
        workspace: WorkspaceAddress,
    },
    #[error("the workspace was not kept: {error}")]
    NotKept { error: WorkspaceStoreError },
}

/// What the workspaces are handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// This daemon is the hub of `factory`: it was declared, or it changed, or the daemon starts.
    FactoryStated { factory: HubFactory },
    /// The factory was removed, or has another hub.
    FactoryGone { name: FactoryName },
    /// What was kept of `factory`, or why it could not be read.
    Loaded {
        factory: FactoryName,
        loaded: Result<KeptWorkspaces, WorkspaceStoreError>,
    },
    /// A search of this machine found `worktrees`: every one, in place of those found before.
    Found { worktrees: Vec<FoundWorktree> },
    /// A client asks something, under `id`.
    Asked { id: RequestId, request: Request },
    /// The workspace of the request `id` was kept, or was not.
    Saved {
        id: RequestId,
        saved: Result<(), WorkspaceStoreError>,
    },
}

/// What the edge does after the workspaces were handed an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Read what was kept of `factory`, and answer with [`Input::Loaded`].
    Load { factory: FactoryName },
    /// Keep `workspace`, and answer with [`Input::Saved`].
    Save { id: RequestId, workspace: Workspace },
    /// Hand on an event.
    Emit(WorkspacesEvent),
    /// Answer the request `id`.
    Answer { id: RequestId, answer: Answer },
}

/// What happened to a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspacesEvent {
    /// A workspace has its name and its machine, for good.
    WorkspacePlaced { workspace: Workspace },
}

impl Workspaces {
    /// The workspaces of a daemon on `this_machine`, which has heard of no factory yet.
    pub fn new(this_machine: MachineName) -> Self {
        Self {
            this_machine,
            factories: BTreeMap::new(),
            found: Vec::new(),
            pending: None,
            waiting: VecDeque::new(),
        }
    }

    /// The workspaces of `factory`, by their addresses. None are known until they were read.
    pub fn of_factory(&self, factory: &FactoryName) -> impl Iterator<Item = &Workspace> {
        self.factories
            .get(factory)
            .and_then(Factory::loaded)
            .into_iter()
            .flat_map(BTreeMap::values)
    }

    /// The worktrees below the directory of a factory that no workspace has, in the order they were found.
    /// Those of a factory whose workspaces are not known are not listed: one of them may be a workspace.
    pub fn discovered(&self) -> impl Iterator<Item = Discovered> {
        self.found.iter().filter_map(|worktree| {
            let (name, factory, directory) = self.factory_at(&worktree.path)?;
            factory.loaded()?;
            if self.workspace_at(&worktree.path).is_some() {
                return None;
            }
            Some(Discovered {
                worktree: worktree.clone(),
                factory: name.clone(),
                proposed: address(name, &worktree.path, &directory, None).ok(),
            })
        })
    }

    /// The worktrees below the directory of no factory: they cannot be adopted.
    pub fn outside(&self) -> impl Iterator<Item = &FoundWorktree> {
        self.found
            .iter()
            .filter(|worktree| self.factory_at(&worktree.path).is_none())
    }

    /// Takes one input, and returns everything that follows from it.
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        let mut outputs = match input {
            Input::FactoryStated { factory } => self.factory_stated(factory),
            Input::FactoryGone { name } => {
                self.factories.remove(&name);
                Vec::new()
            }
            Input::Loaded { factory, loaded } => {
                self.loaded(&factory, loaded);
                Vec::new()
            }
            Input::Found { worktrees } => {
                self.found = worktrees;
                Vec::new()
            }
            Input::Asked { id, request } => {
                self.waiting.push_back((id, request));
                Vec::new()
            }
            Input::Saved { id, saved } => self.saved(id, saved),
        };
        while self.pending.is_none() {
            let Some((id, Request::Adopt { path, name })) = self.waiting.pop_front() else {
                break;
            };
            outputs.push(match self.adopt(&path, name) {
                Ok(workspace) => {
                    self.pending = Some((id, workspace.clone()));
                    Output::Save { id, workspace }
                }
                Err(error) => Output::Answer {
                    id,
                    answer: Answer::Adopted(Err(error)),
                },
            });
        }
        outputs
    }

    fn factory_stated(&mut self, stated: HubFactory) -> Vec<Output> {
        if let Some(known) = self.factories.get_mut(&stated.name) {
            known.directory = stated.directory;
            return Vec::new();
        }
        self.factories.insert(
            stated.name.clone(),
            Factory {
                directory: stated.directory,
                kept: Kept::Loading,
            },
        );
        vec![Output::Load {
            factory: stated.name,
        }]
    }

    fn loaded(
        &mut self,
        factory: &FactoryName,
        loaded: Result<KeptWorkspaces, WorkspaceStoreError>,
    ) {
        let Some(factory) = self.factories.get_mut(factory) else {
            return;
        };
        // What came before is what this daemon has kept since: a second answer says nothing new.
        if factory.loaded().is_some() {
            return;
        }
        factory.kept = match loaded {
            Ok(kept) => Kept::Loaded {
                workspaces: kept
                    .workspaces
                    .into_iter()
                    .map(|workspace| (workspace.address.clone(), workspace))
                    .collect(),
                retired: kept.retired,
            },
            Err(error) => Kept::Unavailable { error },
        };
    }

    fn saved(&mut self, id: RequestId, saved: Result<(), WorkspaceStoreError>) -> Vec<Output> {
        let workspace = match self.pending.take() {
            Some((asked, workspace)) if asked == id => workspace,
            other => {
                self.pending = other;
                return Vec::new();
            }
        };
        if let Err(error) = saved {
            return vec![Output::Answer {
                id,
                answer: Answer::Adopted(Err(AdoptError::NotKept { error })),
            }];
        }
        if let Some(Factory {
            kept: Kept::Loaded { workspaces, .. },
            ..
        }) = self.factories.get_mut(&workspace.address.factory)
        {
            workspaces.insert(workspace.address.clone(), workspace.clone());
        }
        vec![
            Output::Emit(WorkspacesEvent::WorkspacePlaced {
                workspace: workspace.clone(),
            }),
            Output::Answer {
                id,
                answer: Answer::Adopted(Ok(workspace)),
            },
        ]
    }

    /// The workspace that the worktree at `path` becomes, called `name` when one is set.
    fn adopt(&self, path: &Path, name: Option<WorkspaceName>) -> Result<Workspace, AdoptError> {
        let worktree = self
            .found
            .iter()
            .find(|worktree| worktree.path == path)
            .ok_or_else(|| AdoptError::NoWorktree { path: path.into() })?;
        let (factory_name, factory, directory) = self
            .factory_at(path)
            .ok_or_else(|| AdoptError::NoFactory { path: path.into() })?;
        let (workspaces, retired) = match &factory.kept {
            Kept::Loading => {
                return Err(AdoptError::NotLoaded {
                    factory: factory_name.clone(),
                });
            }
            Kept::Unavailable { error } => {
                return Err(AdoptError::Unavailable {
                    factory: factory_name.clone(),
                    error: error.clone(),
                });
            }
            Kept::Loaded {
                workspaces,
                retired,
            } => (workspaces, retired),
        };
        if let Some(workspace) = self.workspace_at(path) {
            return Err(AdoptError::Adopted {
                path: path.into(),
                workspace: workspace.address.clone(),
            });
        }
        let address = address(factory_name, path, &directory, name)?;
        if workspaces.contains_key(&address) || retired.contains(&address) {
            return Err(AdoptError::NameTaken { workspace: address });
        }
        let repositories: Vec<_> = worktree
            .repository
            .iter()
            .map(|repository| WorkspaceRepository {
                repository: repository.clone(),
                branches: worktree.branch.iter().cloned().collect(),
            })
            .collect();
        for wanted in &repositories {
            for branch in &wanted.branches {
                let owner = workspaces.values().find(|workspace| {
                    workspace.repositories.iter().any(|held| {
                        held.repository == wanted.repository && held.branches.contains(branch)
                    })
                });
                if let Some(owner) = owner {
                    return Err(AdoptError::BranchTaken {
                        branch: branch.clone(),
                        workspace: owner.address.clone(),
                    });
                }
            }
        }
        Ok(Workspace {
            address,
            machine: self.this_machine.clone(),
            directory,
            repositories,
        })
    }

    /// The factory with the deepest directory around `path`, and where `path` is below it.
    fn factory_at(&self, path: &Path) -> Option<(&FactoryName, &Factory, WorkspaceDir)> {
        self.factories
            .iter()
            .filter_map(|(name, factory)| {
                let directory = factory.directory.as_deref()?;
                let below = WorkspaceDir::new(path.strip_prefix(directory).ok()?).ok()?;
                Some((name, factory, below))
            })
            .min_by_key(|(_, _, below)| below.as_path().components().count())
    }

    /// The workspace of this machine whose directory is `path`.
    fn workspace_at(&self, path: &Path) -> Option<&Workspace> {
        self.factories.values().find_map(|factory| {
            let directory = factory.directory.as_deref()?;
            let workspaces = factory.loaded()?;
            workspaces.values().find(|workspace| {
                workspace.machine == self.this_machine
                    && workspace.directory.below(directory) == path
            })
        })
    }
}

impl Factory {
    /// Its workspaces, once they were read.
    fn loaded(&self) -> Option<&BTreeMap<WorkspaceAddress, Workspace>> {
        match &self.kept {
            Kept::Loaded { workspaces, .. } => Some(workspaces),
            Kept::Loading | Kept::Unavailable { .. } => None,
        }
    }
}

/// The address of a workspace of `factory` at `path`, which is `directory` below the factory's: its folders from
/// the directories in between, and `name`, or the one its own directory gives.
fn address(
    factory: &FactoryName,
    path: &Path,
    directory: &WorkspaceDir,
    name: Option<WorkspaceName>,
) -> Result<WorkspaceAddress, AdoptError> {
    let folders = discovered::folders_of(directory.as_path())
        .map_err(|directory| AdoptError::NoFolderName { directory })?;
    let name = name
        .or_else(|| discovered::proposed_name(&path.file_name()?.to_string_lossy()))
        .ok_or_else(|| AdoptError::NoName { path: path.into() })?;
    Ok(WorkspaceAddress {
        factory: factory.clone(),
        folders,
        name,
    })
}
