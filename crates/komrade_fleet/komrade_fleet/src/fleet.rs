//! The fleet as a state machine: what a request does to the directory, and what follows from it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use komrade_kernel::{
    FactoryName, KomradeName, MachineName, ProjectName, Repository, RepositoryCode,
    WorkspaceAddress,
};

use crate::contracts::{
    DirectoryStoreError, FoundClone, LoadedDirectory, ProjectDirsError, ProjectWorkspacesError,
    ReadBack,
};
use crate::directory::{
    ChangeProjectError, DeclareProjectError, FleetDirectory, Project, ProjectChange,
    RemoveProjectError,
};
use crate::factory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, RemoveFactoryError,
};
use crate::named_repositories::NamedRepositories;
use crate::project_dir::ProjectDir;

/// The fleet of one daemon: its copy of the directory, which it changes as it is asked.
///
/// It is made from the directory that was kept, or, on a daemon's first start, with this machine, no factory and no project.
///
/// It carries out one request at a time, in steps that the edge answers, and the others wait:
///
/// | Step | The edge is asked | And answers |
/// |---|---|---|
/// | The request names a directory, or declares a project | [`Output::MakeDirectory`] | [`Input::DirectoryMade`] |
/// | The request removes a project | [`Output::AskWorkspaces`] | [`Input::WorkspacesTold`] |
/// | Something changes | [`Output::Save`] | [`Input::Saved`] |
///
/// Only a change that was kept is there: until then [`directory`](Self::directory) is as it was, and when the
/// directory could not be kept, the request is refused and nothing changed.
///
/// What the clones in the directories of the projects are is found, and never kept: the fleet asks for a search of
/// each directory as it starts, and of a new one when a project gets it ([`Output::Search`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fleet {
    directory: FleetDirectory,
    /// Where the directory of a project is made that is declared with none.
    workspaces_root: ProjectDir,
    /// The clones that the last search of each directory found.
    clones: BTreeMap<ProjectDir, BTreeSet<FoundClone>>,
    pending: Option<Pending>,
    waiting: VecDeque<(RequestId, Request)>,
}

/// The request that is being carried out, and what it waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    MakingDirectory {
        id: RequestId,
        request: Request,
        directory: ProjectDir,
        gives: Gives,
    },
    /// Which workspaces are left in `project` is asked.
    Removing {
        id: RequestId,
        project: ProjectName,
    },
    Saving {
        id: RequestId,
        change: Box<Change>,
    },
}

/// Which request gives a project a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gives {
    Declaring,
    Changing,
}

/// A change of the directory that is there once it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    directory: FleetDirectory,
    event: FleetEvent,
    answer: Answer,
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

/// What a client asks of the fleet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Declare the factory `name`, with its state and that of its projects at `hub`, or at this machine when none is
    /// named.
    DeclareFactory {
        name: FactoryName,
        aliases: BTreeSet<FactoryName>,
        hub: Option<MachineName>,
    },
    /// Change the factory that `factory` finds, by its name or an alias.
    ChangeFactory {
        factory: FactoryName,
        change: FactoryChange,
    },
    /// Remove the factory that `factory` finds, by its name or an alias. It is refused while projects belong to it.
    RemoveFactory { factory: FactoryName },
    /// Declare the project `name`, on `repositories` and those of the clones in its directory. It belongs to the
    /// factory that `factory` finds, by its name or an alias, or to the only one there is when none is named. A new
    /// workspace takes its `default_repositories`, which are its repositories too, or all of its repositories when
    /// there are none. With no `directory`, it gets one of its name below the root of the workspaces. Each repository in `codes` has its code from this project.
    DeclareProject {
        name: ProjectName,
        factory: Option<FactoryName>,
        aliases: BTreeSet<ProjectName>,
        repositories: NamedRepositories,
        default_repositories: NamedRepositories,
        codes: BTreeMap<Repository, RepositoryCode>,
        directory: Option<ProjectDir>,
    },
    /// Change the project that `project` finds, by its name or an alias.
    ChangeProject {
        project: ProjectName,
        change: ProjectChange,
    },
    /// Remove the project that `project` finds, by its name or an alias. It is refused while workspaces are left in it.
    RemoveProject { project: ProjectName },
}

/// What the fleet answers a [`Request`] with: the factory or the project as it is now, or as it was when it was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    FactoryDeclared(Result<Factory, DeclareFactoryError>),
    FactoryChanged(Result<Factory, ChangeFactoryError>),
    FactoryRemoved(Result<Factory, RemoveFactoryError>),
    ProjectDeclared(Result<Project, DeclareProjectError>),
    ProjectChanged(Result<Project, ChangeProjectError>),
    ProjectRemoved(Result<Project, RemoveProjectError>),
}

/// What the fleet is handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A client asks something, under `id`.
    Asked { id: RequestId, request: Request },
    /// The directory that the request `id` asked for is there, and is the one that this machine knows by the path
    /// in `made`, or it could not be made.
    DirectoryMade {
        id: RequestId,
        made: Result<ProjectDir, ProjectDirsError>,
    },
    /// The workspaces that are left in the project that the request `id` removes, or why they are not known.
    WorkspacesTold {
        id: RequestId,
        left: Result<BTreeSet<WorkspaceAddress>, ProjectWorkspacesError>,
    },
    /// The directory that the request `id` changed was kept, or was not.
    Saved {
        id: RequestId,
        saved: Result<(), DirectoryStoreError>,
    },
    /// A search of `directory` found `clones`: every one in it, in place of those found before.
    Searched {
        directory: ProjectDir,
        clones: BTreeSet<FoundClone>,
    },
}

/// What the edge does after the fleet was handed an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Make `directory` when it is not there, and answer with [`Input::DirectoryMade`].
    MakeDirectory {
        id: RequestId,
        directory: ProjectDir,
    },
    /// Ask which workspaces are left in `project`, and answer with [`Input::WorkspacesTold`].
    AskWorkspaces { id: RequestId, project: ProjectName },
    /// Keep `directory` in place of the one that was kept, and answer with [`Input::Saved`] under the request it is
    /// for. The directory of a first start is for none, and nothing waits for it.
    Save {
        id: Option<RequestId>,
        directory: FleetDirectory,
    },
    /// Look for the clones in `directory`, and answer with [`Input::Searched`], whenever that is done.
    Search { directory: ProjectDir },
    /// Hand on an event: something happened to the directory.
    Emit(FleetEvent),
    /// Answer the request `id`.
    Answer { id: RequestId, answer: Answer },
}

/// What happened to the fleet directory. A moment is not in it: an entry is the same whenever it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FleetEvent {
    /// A factory was declared.
    FactoryDeclared { factory: Factory },
    /// A factory changed, and is now `factory`.
    FactoryChanged { factory: Factory },
    /// The factory `name` was removed.
    FactoryRemoved { name: FactoryName },
    /// A project was declared.
    ProjectDeclared { project: Project },
    /// A project changed, and is now `project`. Its directory on this machine may be what changed.
    ProjectChanged { project: Project },
    /// The project `name` was removed.
    ProjectRemoved { name: ProjectName },
    /// The directory is `directory` now, after one of the others. It is whole, so one that is missed is made up for
    /// by the next.
    DirectoryStated { directory: FleetDirectory },
}

impl Fleet {
    /// The fleet over the directory that was kept, with the directories of new projects below `workspaces_root`.
    ///
    /// A name that was kept for me stays. In a directory without one I am called `me` from now on, and the first output
    /// saves that, unless the directory was read in part: nobody asked for a change that loses the rest. The others ask for a search of the directory of each project.
    pub fn kept(
        loaded: LoadedDirectory,
        me: KomradeName,
        workspaces_root: ProjectDir,
    ) -> (Self, Vec<Output>) {
        let LoadedDirectory { directory, read } = loaded;
        let (directory, save) = if directory.me().is_some() {
            (directory, None)
        } else {
            let directory = directory.with_me(me);
            let save = match read {
                ReadBack::Whole => Some(Output::Save {
                    id: None,
                    directory: directory.clone(),
                }),
                ReadBack::InPart => None,
            };
            (directory, save)
        };
        let fleet = Self {
            directory,
            workspaces_root,
            clones: BTreeMap::new(),
            pending: None,
            waiting: VecDeque::new(),
        };
        let searches = fleet
            .directories()
            .into_iter()
            .map(|directory| Output::Search { directory });
        let outputs = save.into_iter().chain(searches).collect();
        (fleet, outputs)
    }

    /// The fleet of a daemon that starts for the first time: `this_machine` in the directory, in which I am called
    /// `me`, with no factory and no project.
    ///
    /// The output saves the directory.
    pub fn founded(
        this_machine: MachineName,
        me: KomradeName,
        workspaces_root: ProjectDir,
    ) -> (Self, Vec<Output>) {
        let made = LoadedDirectory {
            directory: FleetDirectory::new(this_machine),
            read: ReadBack::Whole,
        };
        Self::kept(made, me, workspaces_root)
    }

    /// The directory as it is now: as it was last kept.
    pub fn directory(&self) -> &FleetDirectory {
        &self.directory
    }

    /// The repositories of `project`: those that were named for it or for its default set, and those of the clones found so far in its
    /// directory on this machine. A clone in the directory of another project deeper down is that project's.
    pub fn repositories_of(&self, project: &Project) -> BTreeSet<Repository> {
        let mut repositories: BTreeSet<_> = project
            .repositories()
            .iter()
            .chain(project.default_repositories().iter())
            .map(|named| named.repository().clone())
            .collect();
        if let Some(here) = self.directory.here() {
            repositories.extend(
                self.clones
                    .values()
                    .flatten()
                    .filter(|clone| here.project_at(&clone.path) == Some(project.name()))
                    .map(|clone| clone.repository.clone()),
            );
        }
        repositories
    }

    /// Takes one input, and returns everything that follows from it.
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        let mut outputs = match input {
            Input::Asked { id, request } => {
                self.waiting.push_back((id, request));
                Vec::new()
            }
            Input::DirectoryMade { id, made } => self.directory_made(id, made),
            Input::WorkspacesTold { id, left } => self.workspaces_told(id, left),
            Input::Saved { id, saved } => self.saved(id, saved),
            Input::Searched { directory, clones } => {
                // A search of a directory that is no project's any more says nothing.
                if self.directories().contains(&directory) {
                    self.clones.insert(directory, clones);
                }
                Vec::new()
            }
        };
        while self.pending.is_none() {
            let Some((id, request)) = self.waiting.pop_front() else {
                break;
            };
            outputs.extend(self.begin(id, request));
        }
        outputs
    }

    /// The first step of `request`: its directory when it needs one, what is left in a project that goes, or its
    /// change.
    fn begin(&mut self, id: RequestId, request: Request) -> Vec<Output> {
        if let Request::RemoveProject { project } = request {
            return self.remove(id, project);
        }
        let request = self.with_directory(request);
        let Some((directory, gives)) = directory_in(&request) else {
            return self.save(id, request);
        };
        // A request that is refused makes no directory.
        if let Err(refused) = self.changed_by(request.clone()) {
            return vec![Output::Answer {
                id,
                answer: *refused,
            }];
        }
        self.pending = Some(Pending::MakingDirectory {
            id,
            request,
            directory: directory.clone(),
            gives,
        });
        vec![Output::MakeDirectory { id, directory }]
    }

    fn directory_made(
        &mut self,
        id: RequestId,
        made: Result<ProjectDir, ProjectDirsError>,
    ) -> Vec<Output> {
        let (request, directory, gives) = match self.pending.take() {
            Some(Pending::MakingDirectory {
                id: asked,
                request,
                directory,
                gives,
            }) if asked == id => (request, directory, gives),
            other => {
                self.pending = other;
                return Vec::new();
            }
        };
        match made {
            Ok(made) => self.save(id, at(request, made)),
            Err(error) => vec![Output::Answer {
                id,
                answer: unusable(gives, directory, error.reason),
            }],
        }
    }

    /// Asks what is left in the project that `called` finds, before it goes.
    fn remove(&mut self, id: RequestId, called: ProjectName) -> Vec<Output> {
        let Some(project) = self.directory.project(&called) else {
            let error = RemoveProjectError::UnknownProject { name: called };
            return vec![not_removed(id, error)];
        };
        let project = project.name().clone();
        self.pending = Some(Pending::Removing {
            id,
            project: project.clone(),
        });
        vec![Output::AskWorkspaces { id, project }]
    }

    fn workspaces_told(
        &mut self,
        id: RequestId,
        left: Result<BTreeSet<WorkspaceAddress>, ProjectWorkspacesError>,
    ) -> Vec<Output> {
        let project = match self.pending.take() {
            Some(Pending::Removing { id: asked, project }) if asked == id => project,
            other => {
                self.pending = other;
                return Vec::new();
            }
        };
        match left {
            Ok(workspaces) if workspaces.is_empty() => {
                self.save(id, Request::RemoveProject { project })
            }
            Ok(workspaces) => {
                let error = RemoveProjectError::HasWorkspaces {
                    project,
                    workspaces,
                };
                vec![not_removed(id, error)]
            }
            Err(error) => {
                let error = RemoveProjectError::WorkspacesNotKnown { project, error };
                vec![not_removed(id, error)]
            }
        }
    }

    /// Asks for the change of `request` to be kept, or answers why there is none.
    fn save(&mut self, id: RequestId, request: Request) -> Vec<Output> {
        match self.changed_by(request) {
            Ok(change) => {
                let directory = change.directory.clone();
                self.pending = Some(Pending::Saving {
                    id,
                    change: Box::new(change),
                });
                vec![Output::Save {
                    id: Some(id),
                    directory,
                }]
            }
            Err(refused) => vec![Output::Answer {
                id,
                answer: *refused,
            }],
        }
    }

    fn saved(&mut self, id: RequestId, saved: Result<(), DirectoryStoreError>) -> Vec<Output> {
        let change = match self.pending.take() {
            Some(Pending::Saving { id: asked, change }) if asked == id => *change,
            other => {
                self.pending = other;
                return Vec::new();
            }
        };
        if let Err(error) = saved {
            return vec![Output::Answer {
                id,
                answer: not_kept(change.answer, error),
            }];
        }
        let before = self.directories();
        self.directory = change.directory;
        let now = self.directories();
        self.clones.retain(|directory, _| now.contains(directory));
        let mut outputs = vec![
            Output::Emit(change.event),
            Output::Emit(FleetEvent::DirectoryStated {
                directory: self.directory.clone(),
            }),
            Output::Answer {
                id,
                answer: change.answer,
            },
        ];
        outputs.extend(
            now.difference(&before)
                .cloned()
                .map(|directory| Output::Search { directory }),
        );
        outputs
    }

    /// What the directory is after `request`, or the answer that refuses it.
    fn changed_by(&self, request: Request) -> Result<Change, Box<Answer>> {
        let mut directory = self.directory.clone();
        let (event, answer) = match request {
            Request::DeclareFactory { name, aliases, hub } => {
                let hub = hub.unwrap_or_else(|| directory.this_machine().clone());
                let factory = Factory::new(name, aliases, hub)
                    .map_err(|error| DeclareFactoryError::Invalid { error })
                    .and_then(|factory| {
                        directory.declare_factory(factory.clone())?;
                        Ok(factory)
                    })
                    .map_err(|error| Box::new(Answer::FactoryDeclared(Err(error))))?;
                (
                    FleetEvent::FactoryDeclared {
                        factory: factory.clone(),
                    },
                    Answer::FactoryDeclared(Ok(factory)),
                )
            }
            Request::ChangeFactory { factory, change } => {
                let factory = directory
                    .change_factory(&factory, change)
                    .map_err(|error| Box::new(Answer::FactoryChanged(Err(error))))?;
                (
                    FleetEvent::FactoryChanged {
                        factory: factory.clone(),
                    },
                    Answer::FactoryChanged(Ok(factory)),
                )
            }
            Request::RemoveFactory { factory } => {
                let factory = directory
                    .remove_factory(&factory)
                    .map_err(|error| Box::new(Answer::FactoryRemoved(Err(error))))?;
                (
                    FleetEvent::FactoryRemoved {
                        name: factory.name().clone(),
                    },
                    Answer::FactoryRemoved(Ok(factory)),
                )
            }
            Request::DeclareProject {
                name,
                factory,
                aliases,
                repositories,
                default_repositories,
                codes,
                directory: held,
            } => {
                let project = directory
                    .factory_for_new(factory)
                    .and_then(|factory| {
                        Project::new(name, aliases, repositories, factory)
                            .map_err(|error| DeclareProjectError::Invalid { error })
                    })
                    .and_then(|project| {
                        let project = project
                            .with_default_repositories(default_repositories)
                            .with_codes(codes);
                        directory.declare(project.clone(), held)?;
                        Ok(project)
                    })
                    .map_err(|error| Box::new(Answer::ProjectDeclared(Err(error))))?;
                (
                    FleetEvent::ProjectDeclared {
                        project: project.clone(),
                    },
                    Answer::ProjectDeclared(Ok(project)),
                )
            }
            Request::ChangeProject { project, change } => {
                let project = directory
                    .change(&project, change)
                    .cloned()
                    .map_err(|error| Box::new(Answer::ProjectChanged(Err(error))))?;
                (
                    FleetEvent::ProjectChanged {
                        project: project.clone(),
                    },
                    Answer::ProjectChanged(Ok(project)),
                )
            }
            Request::RemoveProject { project } => {
                let project = directory
                    .remove(&project)
                    .map_err(|error| Box::new(Answer::ProjectRemoved(Err(error))))?;
                (
                    FleetEvent::ProjectRemoved {
                        name: project.name().clone(),
                    },
                    Answer::ProjectRemoved(Ok(project)),
                )
            }
        };
        Ok(Change {
            directory,
            event,
            answer,
        })
    }

    /// `request`, where a project that is declared with no directory gets one of its name below the root.
    fn with_directory(&self, request: Request) -> Request {
        match request {
            Request::DeclareProject {
                name,
                factory,
                aliases,
                repositories,
                default_repositories,
                codes,
                directory: None,
            } => Request::DeclareProject {
                directory: Some(self.workspaces_root.of(&name)),
                name,
                factory,
                aliases,
                repositories,
                default_repositories,
                codes,
            },
            request => request,
        }
    }

    /// The directory of every project that has one on this machine.
    fn directories(&self) -> BTreeSet<ProjectDir> {
        self.directory
            .here()
            .into_iter()
            .flat_map(|here| here.directories().values().cloned())
            .collect()
    }
}

/// The directory that `request` gives a project, when it gives one.
fn directory_in(request: &Request) -> Option<(ProjectDir, Gives)> {
    match request {
        Request::DeclareProject { directory, .. } => Some((directory.clone()?, Gives::Declaring)),
        Request::ChangeProject { change, .. } => Some((change.directory.clone()?, Gives::Changing)),
        Request::DeclareFactory { .. }
        | Request::ChangeFactory { .. }
        | Request::RemoveFactory { .. }
        | Request::RemoveProject { .. } => None,
    }
}

fn not_removed(id: RequestId, error: RemoveProjectError) -> Output {
    Output::Answer {
        id,
        answer: Answer::ProjectRemoved(Err(error)),
    }
}

/// The answer to a request whose `directory` could not be made, for `reason`.
fn unusable(gives: Gives, directory: ProjectDir, reason: String) -> Answer {
    match gives {
        Gives::Declaring => Answer::ProjectDeclared(Err(DeclareProjectError::DirectoryUnusable {
            directory,
            reason,
        })),
        Gives::Changing => Answer::ProjectChanged(Err(ChangeProjectError::DirectoryUnusable {
            directory,
            reason,
        })),
    }
}

/// `request` with `made` as the directory it gives a project.
fn at(mut request: Request, made: ProjectDir) -> Request {
    match &mut request {
        Request::DeclareProject { directory, .. } => *directory = Some(made),
        Request::ChangeProject { change, .. } => change.directory = Some(made),
        Request::DeclareFactory { .. }
        | Request::ChangeFactory { .. }
        | Request::RemoveFactory { .. }
        | Request::RemoveProject { .. } => {}
    }
    request
}

/// The answer in place of `answer` when its change could not be kept.
fn not_kept(answer: Answer, error: DirectoryStoreError) -> Answer {
    match answer {
        Answer::FactoryDeclared(_) => {
            Answer::FactoryDeclared(Err(DeclareFactoryError::NotKept { error }))
        }
        Answer::FactoryChanged(_) => {
            Answer::FactoryChanged(Err(ChangeFactoryError::NotKept { error }))
        }
        Answer::FactoryRemoved(_) => {
            Answer::FactoryRemoved(Err(RemoveFactoryError::NotKept { error }))
        }
        Answer::ProjectDeclared(_) => {
            Answer::ProjectDeclared(Err(DeclareProjectError::NotKept { error }))
        }
        Answer::ProjectChanged(_) => {
            Answer::ProjectChanged(Err(ChangeProjectError::NotKept { error }))
        }
        Answer::ProjectRemoved(_) => {
            Answer::ProjectRemoved(Err(RemoveProjectError::NotKept { error }))
        }
    }
}
