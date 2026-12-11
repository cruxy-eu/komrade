//! The fleet as a state machine: what a request does to the directory, and what follows from it.

use std::collections::BTreeSet;

use komrade_kernel::{FactoryName, MachineName, Repository};

use crate::directory::{
    ChangeFactoryError, DeclareFactoryError, Factory, FactoryChange, FleetDirectory,
    RemoveFactoryError,
};
use crate::projects::{self, LeftOut, ProjectFound};

/// The fleet of one daemon: its copy of the directory, which it changes as it is asked.
///
/// It is made from the directory that was kept, or, on a daemon's first start, from this machine and the projects
/// of its configuration, which then become factories once.
/// Each change is answered, saved whole, and said as an event, in the same step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fleet {
    directory: FleetDirectory,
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
    /// Declare the factory `name`, on `repositories`, with its state at `hub`, or at this machine when none is named.
    DeclareFactory {
        name: FactoryName,
        aliases: BTreeSet<FactoryName>,
        repositories: BTreeSet<Repository>,
        hub: Option<MachineName>,
    },
    /// Change the factory that `factory` finds, by its name or an alias.
    ChangeFactory {
        factory: FactoryName,
        change: FactoryChange,
    },
    /// Remove the factory that `factory` finds, by its name or an alias.
    RemoveFactory { factory: FactoryName },
}

/// What the fleet answers a [`Request`] with: the factory as it is now, or as it was when it was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    FactoryDeclared(Result<Factory, DeclareFactoryError>),
    FactoryChanged(Result<Factory, ChangeFactoryError>),
    FactoryRemoved(Result<Factory, RemoveFactoryError>),
}

/// What the fleet is handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A client asks something, under `id`.
    Asked { id: RequestId, request: Request },
}

/// What the edge does after the fleet was handed an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// Keep `directory` in place of the one that was kept.
    Save { directory: FleetDirectory },
    /// Hand on an event: something happened to the directory.
    Emit(FleetEvent),
    /// Answer the request `id`.
    Answer { id: RequestId, answer: Answer },
    /// A project of the configuration, or a name of one, did not become a factory: say so where I read it.
    LeftOut(LeftOut),
}

/// What happened to the fleet directory. A moment is not in it: an entry is the same whenever it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FleetEvent {
    /// A factory was declared: by a client, or from a project of the configuration on the first start.
    FactoryDeclared { factory: Factory },
    /// A factory changed, and is now `factory`.
    FactoryChanged { factory: Factory },
    /// The factory `name` was removed.
    FactoryRemoved { name: FactoryName },
}

impl Fleet {
    /// The fleet over the directory that was kept.
    pub fn kept(directory: FleetDirectory) -> Self {
        Self { directory }
    }

    /// The fleet of a daemon that starts for the first time: `this_machine` in the directory, and a factory of each
    /// of `projects` that can be one, with this machine as its hub.
    ///
    /// The outputs save the directory, say each factory that was declared, and say what was left out.
    pub fn founded(this_machine: MachineName, projects: &[ProjectFound]) -> (Self, Vec<Output>) {
        let mut directory = FleetDirectory::new(this_machine.clone());
        let from = projects::factories_of(projects);
        let mut outputs: Vec<Output> = from.left_out.into_iter().map(Output::LeftOut).collect();
        for of_project in from.factories {
            let project = of_project.name.to_string();
            let declared = Factory::new(
                of_project.name,
                of_project.aliases,
                of_project.repositories,
                this_machine.clone(),
            )
            .map_err(|error| DeclareFactoryError::Invalid { error })
            .and_then(|factory| {
                directory.declare(factory.clone())?;
                Ok(factory)
            });
            match declared {
                Ok(factory) => outputs.push(Output::Emit(FleetEvent::FactoryDeclared { factory })),
                Err(error) => {
                    outputs.push(Output::LeftOut(LeftOut::NotDeclared { project, error }))
                }
            }
        }
        outputs.insert(
            0,
            Output::Save {
                directory: directory.clone(),
            },
        );
        (Self { directory }, outputs)
    }

    /// The directory as it is now.
    pub fn directory(&self) -> &FleetDirectory {
        &self.directory
    }

    /// Takes one input, and returns everything that follows from it.
    pub fn handle(&mut self, input: Input) -> Vec<Output> {
        match input {
            Input::Asked { id, request } => self.asked(id, request),
        }
    }

    fn asked(&mut self, id: RequestId, request: Request) -> Vec<Output> {
        let (answer, event) = match request {
            Request::DeclareFactory {
                name,
                aliases,
                repositories,
                hub,
            } => {
                let hub = hub.unwrap_or_else(|| self.directory.this_machine().clone());
                let declared = Factory::new(name, aliases, repositories, hub)
                    .map_err(|error| DeclareFactoryError::Invalid { error })
                    .and_then(|factory| {
                        self.directory.declare(factory.clone())?;
                        Ok(factory)
                    });
                let event = declared
                    .as_ref()
                    .ok()
                    .map(|factory| FleetEvent::FactoryDeclared {
                        factory: factory.clone(),
                    });
                (Answer::FactoryDeclared(declared), event)
            }
            Request::ChangeFactory { factory, change } => {
                let changed = self.directory.change(&factory, change).cloned();
                let event = changed
                    .as_ref()
                    .ok()
                    .map(|factory| FleetEvent::FactoryChanged {
                        factory: factory.clone(),
                    });
                (Answer::FactoryChanged(changed), event)
            }
            Request::RemoveFactory { factory } => {
                let removed = self.directory.remove(&factory);
                let event = removed
                    .as_ref()
                    .ok()
                    .map(|factory| FleetEvent::FactoryRemoved {
                        name: factory.name().clone(),
                    });
                (Answer::FactoryRemoved(removed), event)
            }
        };
        let mut outputs = Vec::new();
        if let Some(event) = event {
            outputs.push(Output::Save {
                directory: self.directory.clone(),
            });
            outputs.push(Output::Emit(event));
        }
        outputs.push(Output::Answer { id, answer });
        outputs
    }
}
