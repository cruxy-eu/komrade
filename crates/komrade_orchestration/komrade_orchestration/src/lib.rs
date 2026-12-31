//! How work is broken into tasks, handed to workers, followed and closed.
//!
//! | Type | Is |
//! |---|---|
//! | [`Mission`] | The aggregate root: an objective with its tasks, and whoever coordinates it. |
//! | [`Task`], [`TaskStatus`] | A brief with what it depends on, and how far it is. |
//! | [`Dispatch`], [`Worker`] | One attempt at a task, and the session that works on it. |
//! | [`Objective`], [`Brief`] | What is wanted, in one line, and what a worker is to do. |
//! | [`Actor`], [`Coordinator`] | Who asks, and who coordinates: me, or a session. |
//!
//! No `Debug` and no error says an objective or a brief.

mod actor;
mod dispatch;
mod mission;
mod task;
mod text;

pub use actor::{Actor, Coordinator};
pub use dispatch::{Dispatch, DispatchState, Place, Worker};
pub use mission::{
    AddTaskError, CloseMissionError, DispatchError, GiveUpError, HandOverError, Mission,
    MissionError, MissionParts, MissionState, NewMission, NotOpenError, ReopenError, StartedError,
    StopError,
};
pub use task::{NewTask, Pursuit, Task, TaskStatus};
pub use text::{Brief, BriefError, Objective, ObjectiveError};
