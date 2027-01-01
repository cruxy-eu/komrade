use std::collections::BTreeSet;
use std::fmt;

use komrade_kernel::{ProjectName, TaskId};

use crate::dispatch::Dispatch;
use crate::text::Brief;

/// A task to add to a mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTask {
    pub id: TaskId,
    /// The project its work is in. That it is one of the factory is checked before a mission is asked, against the projects
    /// that the factory is said to have.
    pub project: ProjectName,
    pub brief: Brief,
    /// The tasks that must be done before it.
    pub after: BTreeSet<TaskId>,
}

/// A brief with what it depends on. It is a part of its [`Mission`](crate::Mission), which alone changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub project: ProjectName,
    pub brief: Brief,
    /// Tasks of the same mission, each of which was there before this one.
    pub after: BTreeSet<TaskId>,
    pub pursuit: Pursuit,
    /// Every attempt at it, the last one at the end. That one alone may be open.
    pub dispatches: Vec<Dispatch>,
}

/// Whether a task is still to be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pursuit {
    Pursued,
    /// Its coordinator or I gave it up.
    GivenUp,
}

/// How far a task is. It is worked out and kept nowhere, so it cannot say something else than the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    /// A task that it depends on is not done.
    Pending,
    /// It can be handed to a worker.
    Ready,
    /// A dispatch is open.
    Working,
    Failed,
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Working => "working",
            Self::Failed => "failed",
        })
    }
}
