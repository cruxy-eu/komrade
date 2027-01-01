//! Handing a task to a worker, and what becomes of the attempt.

use komrade_kernel::{DispatchId, MissionId, SessionId, TaskId};

use super::{Mission, MissionState};
use crate::actor::Actor;
use crate::dispatch::{Dispatch, DispatchState, Place, Worker};
use crate::task::{Task, TaskStatus};

/// Why a task was not handed to a worker.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DispatchError {
    #[error("only its coordinator and the user hand out a task of the mission `{mission}`")]
    NotYours { mission: MissionId },
    #[error("the mission `{mission}` is closed")]
    Closed { mission: MissionId },
    #[error("the mission `{mission}` has no task `{task}`")]
    NoSuchTask { mission: MissionId, task: TaskId },
    #[error("the task `{task}` is not ready: it is {status}")]
    NotReady { task: TaskId, status: TaskStatus },
    #[error("there is a dispatch `{dispatch}` already")]
    DispatchTwice { dispatch: DispatchId },
}

/// Why nothing became of what was said about a dispatch.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotOpenError {
    #[error("the mission `{mission}` has no dispatch `{dispatch}`")]
    NoSuchDispatch {
        mission: MissionId,
        dispatch: DispatchId,
    },
    #[error("the dispatch `{dispatch}` is over")]
    Over { dispatch: DispatchId },
}

/// Why an agent that runs is not the worker of a dispatch.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartedError {
    #[error("the session `{session}` works on the dispatch `{dispatch}` already")]
    AnotherWorks {
        dispatch: DispatchId,
        session: SessionId,
    },
    #[error("{error}")]
    NotOpen { error: NotOpenError },
}

/// Why a dispatch was not stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StopError {
    #[error("only its coordinator and the user stop a dispatch of the mission `{mission}`")]
    NotYours { mission: MissionId },
    #[error("{error}")]
    NotOpen { error: NotOpenError },
}

impl Mission {
    /// Hands the task `id` out as `dispatch`. A workspace that somebody `named` is where it is worked on, and else the one
    /// of the attempt before, so that the next worker goes on with what is there.
    pub fn dispatch(
        &mut self,
        id: &TaskId,
        dispatch: DispatchId,
        named: Option<Place>,
        by: &Actor,
    ) -> Result<(), DispatchError> {
        let mission = self.parts.id.clone();
        if !self.is_run_by(by) {
            return Err(DispatchError::NotYours { mission });
        }
        match self.parts.state {
            MissionState::Open => {}
            MissionState::Closed => return Err(DispatchError::Closed { mission }),
        }
        let task = id.clone();
        match self.status_of(id) {
            None => return Err(DispatchError::NoSuchTask { mission, task }),
            Some(TaskStatus::Ready) => {}
            Some(status @ (TaskStatus::Pending | TaskStatus::Working | TaskStatus::Failed)) => {
                return Err(DispatchError::NotReady { task, status });
            }
        }
        if self.dispatches().any(|it| it.id == dispatch) {
            return Err(DispatchError::DispatchTwice { dispatch });
        }
        if let Some(task) = self.task_mut(id) {
            let place = named.unwrap_or_else(|| task.last_place());
            task.dispatches.push(Dispatch {
                id: dispatch,
                place,
                state: DispatchState::Starting,
            });
        }
        Ok(())
    }

    /// The agent of `dispatch` runs, as `worker`. Said again of the same one, it changes nothing.
    ///
    /// # Errors
    ///
    /// [`StartedError`] when no dispatch has this worker, as when it was stopped meanwhile. The caller then ends that agent,
    /// because nothing here names it.
    pub fn started(&mut self, dispatch: &DispatchId, worker: Worker) -> Result<(), StartedError> {
        let (at_work, at) = self
            .open_dispatch(dispatch)
            .map_err(|error| StartedError::NotOpen { error })?;
        match at_work {
            None => *at = DispatchState::Working { worker },
            Some(at_work) if at_work == worker => {}
            Some(at_work) => {
                return Err(StartedError::AnotherWorks {
                    dispatch: dispatch.clone(),
                    session: at_work.session,
                });
            }
        }
        Ok(())
    }

    /// Ends `dispatch` before it was reported. Its task can then be handed out again.
    pub fn stop(&mut self, dispatch: &DispatchId, by: &Actor) -> Result<(), StopError> {
        if !self.is_run_by(by) {
            let mission = self.parts.id.clone();
            return Err(StopError::NotYours { mission });
        }
        let (worker, at) = self
            .open_dispatch(dispatch)
            .map_err(|error| StopError::NotOpen { error })?;
        *at = DispatchState::Stopped { worker };
        Ok(())
    }

    /// The state of `dispatch`, which is not over, and who works on it.
    fn open_dispatch(
        &mut self,
        dispatch: &DispatchId,
    ) -> Result<(Option<Worker>, &mut DispatchState), NotOpenError> {
        let mission = self.parts.id.clone();
        let mut all = self
            .parts
            .tasks
            .iter_mut()
            .flat_map(|it| &mut it.dispatches);
        let Some(found) = all.find(|it| it.id == *dispatch) else {
            let dispatch = dispatch.clone();
            return Err(NotOpenError::NoSuchDispatch { mission, dispatch });
        };
        if !found.is_open() {
            let dispatch = dispatch.clone();
            return Err(NotOpenError::Over { dispatch });
        }
        Ok((found.worker().cloned(), &mut found.state))
    }

    fn dispatches(&self) -> impl Iterator<Item = &Dispatch> {
        self.parts.tasks.iter().flat_map(|task| &task.dispatches)
    }
}

impl Task {
    /// Whether it waits for another task. Nothing makes one done yet, so whatever depends on one does.
    pub(super) fn waits(&self) -> bool {
        !self.after.is_empty()
    }

    pub(super) fn is_worked_on(&self) -> bool {
        self.dispatches.last().is_some_and(Dispatch::is_open)
    }

    /// Where the last attempt was, or was to be, as far as that is known, and else a new workspace.
    fn last_place(&self) -> Place {
        let mut before = self.dispatches.iter().rev();
        let known = before.find_map(|it| match (it.worker(), &it.place) {
            (Some(worker), _) => Some(&worker.workspace),
            (None, Place::In { workspace }) => Some(workspace),
            (None, Place::New) => None,
        });
        known.map_or(Place::New, |workspace| Place::In {
            workspace: workspace.clone(),
        })
    }
}
