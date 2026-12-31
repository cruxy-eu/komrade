//! A mission with its tasks: what holds between them, and who may change them.

use std::collections::BTreeSet;

use komrade_kernel::{FactoryName, MissionId, TaskId, WorkspaceAddress};

use crate::actor::Actor;
use crate::task::{NewTask, Pursuit, Task, TaskStatus};
use crate::text::Objective;

/// An objective with the tasks that lead to it.
///
/// Only its own methods change it, and each says who may. What it is made of is read through [`parts`](Self::parts).
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mission {
    parts: MissionParts,
}

/// Everything of a [`Mission`], for whoever reads one or [makes one again](Mission::from_parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionParts {
    pub id: MissionId,
    pub factory: FactoryName,
    pub objective: Objective,
    /// Who hands out its tasks, and hears of them.
    pub coordinator: Actor,
    /// Where its workers are shown: the workspace of its coordinator, when it has one.
    pub workspace: Option<WorkspaceAddress>,
    pub state: MissionState,
    /// In the order in which they were added, so each comes after those that it depends on.
    pub tasks: Vec<Task>,
}

/// What a mission is [opened](Mission::opened) with. Each field is the one of that name in [`MissionParts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMission {
    pub id: MissionId,
    pub factory: FactoryName,
    pub objective: Objective,
    pub coordinator: Actor,
    pub workspace: Option<WorkspaceAddress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissionState {
    Open,
    /// None of its tasks is handed out again. They stay as they were.
    Closed,
}

/// Why some parts are no mission.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MissionError {
    #[error("the task `{task}` is in it twice")]
    TaskTwice { task: TaskId },
    /// So it is of another mission, or the two depend on each other.
    #[error("the task `{task}` depends on `{dependency}`, which does not come before it")]
    NotBefore { task: TaskId, dependency: TaskId },
}

/// Why a task was not added.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddTaskError {
    #[error("only its coordinator and the user add a task to the mission `{mission}`")]
    NotYours { mission: MissionId },
    #[error("the mission `{mission}` is closed")]
    Closed { mission: MissionId },
    #[error("{error}")]
    DoesNotFit { error: MissionError },
}

/// Why a task was not given up.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GiveUpError {
    #[error("only its coordinator and the user give up a task of the mission `{mission}`")]
    NotYours { mission: MissionId },
    #[error("the mission `{mission}` is closed")]
    Closed { mission: MissionId },
    #[error("the mission `{mission}` has no task `{task}`")]
    NoSuchTask { mission: MissionId, task: TaskId },
}

/// Why a task was not opened again.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReopenError {
    /// Whoever coordinates the task cannot get around what stopped it.
    #[error("only the user opens the task `{task}` again")]
    NotYours { task: TaskId },
    #[error("the mission `{mission}` is closed")]
    Closed { mission: MissionId },
    #[error("the mission `{mission}` has no task `{task}`")]
    NoSuchTask { mission: MissionId, task: TaskId },
}

/// Why a mission was not closed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloseMissionError {
    #[error("only its coordinator and the user close the mission `{mission}`")]
    NotYours { mission: MissionId },
}

/// Why a mission was not handed over.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HandOverError {
    #[error("only its coordinator and the user hand over the mission `{mission}`")]
    NotYours { mission: MissionId },
    #[error("the mission `{mission}` is closed")]
    Closed { mission: MissionId },
}

impl Mission {
    pub fn opened(new: NewMission) -> Self {
        Self {
            parts: MissionParts {
                id: new.id,
                factory: new.factory,
                objective: new.objective,
                coordinator: new.coordinator,
                workspace: new.workspace,
                state: MissionState::Open,
                tasks: Vec::new(),
            },
        }
    }

    /// The mission that was kept as `parts`.
    ///
    /// # Errors
    ///
    /// [`MissionError`] when these are none that this ever was.
    pub fn from_parts(parts: MissionParts) -> Result<Self, MissionError> {
        for (at, task) in parts.tasks.iter().enumerate() {
            fits(&parts.tasks[..at], &task.id, &task.after)?;
        }
        Ok(Self { parts })
    }

    pub fn parts(&self) -> &MissionParts {
        &self.parts
    }

    pub fn id(&self) -> &MissionId {
        &self.parts.id
    }

    pub fn task(&self, id: &TaskId) -> Option<&Task> {
        self.parts.tasks.iter().find(|task| task.id == *id)
    }

    /// How far the task `id` is, or none when it is not one of these.
    pub fn status_of(&self, id: &TaskId) -> Option<TaskStatus> {
        let task = self.task(id)?;
        Some(match task.pursuit {
            Pursuit::GivenUp => TaskStatus::Failed,
            // Nothing makes a task done yet, so whatever depends on one waits.
            Pursuit::Pursued if task.after.is_empty() => TaskStatus::Ready,
            Pursuit::Pursued => TaskStatus::Pending,
        })
    }

    pub fn add_task(&mut self, new: NewTask, by: &Actor) -> Result<(), AddTaskError> {
        let mission = || self.parts.id.clone();
        if !self.is_run_by(by) {
            return Err(AddTaskError::NotYours { mission: mission() });
        }
        match self.parts.state {
            MissionState::Open => {}
            MissionState::Closed => return Err(AddTaskError::Closed { mission: mission() }),
        }
        fits(&self.parts.tasks, &new.id, &new.after)
            .map_err(|error| AddTaskError::DoesNotFit { error })?;
        self.parts.tasks.push(Task {
            id: new.id,
            project: new.project,
            brief: new.brief,
            after: new.after,
            pursuit: Pursuit::Pursued,
        });
        Ok(())
    }

    /// `to` coordinates it from now on, in `workspace` when it has one. A session that ended coordinates nothing, so I can
    /// always take the mission from it.
    pub fn hand_over(
        &mut self,
        to: Actor,
        workspace: Option<WorkspaceAddress>,
        by: &Actor,
    ) -> Result<(), HandOverError> {
        let mission = || self.parts.id.clone();
        if !self.is_run_by(by) {
            return Err(HandOverError::NotYours { mission: mission() });
        }
        match self.parts.state {
            MissionState::Open => {}
            MissionState::Closed => return Err(HandOverError::Closed { mission: mission() }),
        }
        self.parts.coordinator = to;
        self.parts.workspace = workspace;
        Ok(())
    }

    /// The task `id` is not to be done any more. What depends on it waits until I [open it again](Self::reopen).
    pub fn give_up(&mut self, id: &TaskId, by: &Actor) -> Result<(), GiveUpError> {
        let mission = self.parts.id.clone();
        if !self.is_run_by(by) {
            return Err(GiveUpError::NotYours { mission });
        }
        match self.parts.state {
            MissionState::Open => {}
            MissionState::Closed => return Err(GiveUpError::Closed { mission }),
        }
        let task = self.task_mut(id).ok_or_else(|| GiveUpError::NoSuchTask {
            mission,
            task: id.clone(),
        })?;
        task.pursuit = Pursuit::GivenUp;
        Ok(())
    }

    /// The task `id`, which failed, is to be done after all. One that did not fail stays as it is.
    pub fn reopen(&mut self, id: &TaskId, by: &Actor) -> Result<(), ReopenError> {
        let mission = self.parts.id.clone();
        match by {
            Actor::Me => {}
            Actor::Session { .. } => return Err(ReopenError::NotYours { task: id.clone() }),
        }
        match self.parts.state {
            MissionState::Open => {}
            MissionState::Closed => return Err(ReopenError::Closed { mission }),
        }
        let task = self.task_mut(id).ok_or_else(|| ReopenError::NoSuchTask {
            mission,
            task: id.clone(),
        })?;
        task.pursuit = Pursuit::Pursued;
        Ok(())
    }

    /// Closes it for good. One that is closed stays so.
    pub fn close(&mut self, by: &Actor) -> Result<(), CloseMissionError> {
        if !self.is_run_by(by) {
            let mission = self.parts.id.clone();
            return Err(CloseMissionError::NotYours { mission });
        }
        self.parts.state = MissionState::Closed;
        Ok(())
    }

    /// Whether `by` may say what becomes of it: its coordinator, and I always.
    fn is_run_by(&self, by: &Actor) -> bool {
        match by {
            Actor::Me => true,
            Actor::Session { .. } => self.parts.coordinator == *by,
        }
    }

    fn task_mut(&mut self, id: &TaskId) -> Option<&mut Task> {
        self.parts.tasks.iter_mut().find(|task| task.id == *id)
    }
}

/// Whether a task `id` that depends on `after` can come after the tasks `before` it. Each depends on earlier ones alone, so
/// no two ever wait for each other.
fn fits(before: &[Task], id: &TaskId, after: &BTreeSet<TaskId>) -> Result<(), MissionError> {
    let is_before = |id: &TaskId| before.iter().any(|task| task.id == *id);
    if is_before(id) {
        return Err(MissionError::TaskTwice { task: id.clone() });
    }
    match after.iter().find(|dependency| !is_before(dependency)) {
        Some(dependency) => Err(MissionError::NotBefore {
            task: id.clone(),
            dependency: dependency.clone(),
        }),
        None => Ok(()),
    }
}
