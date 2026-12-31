//! A mission with its tasks, for every test.
#![allow(dead_code)] // Each test names a part of it.

use komrade_kernel::{MissionId, SessionId, TaskId};
use komrade_orchestration::{Actor, Brief, Coordinator, Mission, NewMission, NewTask, Objective};

pub fn mission_id() -> MissionId {
    MissionId::new("mis-aaaaaaaaaaaaaaaa").unwrap()
}

/// The ID of the task that a test calls `letter`.
pub fn id(letter: char) -> TaskId {
    TaskId::new(&format!("task-{}", letter.to_string().repeat(16))).unwrap()
}

pub fn session(id: &str) -> Actor {
    let id = SessionId::from(id);
    Actor::Session { id }
}

pub fn coordinator() -> Actor {
    session("a1b2c3d4")
}

pub fn opened() -> Mission {
    Mission::opened(NewMission {
        id: mission_id(),
        factory: "komrade".parse().unwrap(),
        objective: Objective::new("Search in the inbox").unwrap(),
        coordinator: Coordinator::Session {
            id: SessionId::from("a1b2c3d4"),
            workspace: None,
        },
    })
}

pub fn task(letter: char, after: &[char]) -> NewTask {
    NewTask {
        id: id(letter),
        project: "komrade".parse().unwrap(),
        brief: Brief::new("Write the search.").unwrap(),
        after: after.iter().copied().map(id).collect(),
    }
}

/// A mission with the task `a`, and `b`, which depends on it.
pub fn with_two() -> Mission {
    let mut mission = opened();
    mission.add_task(task('a', &[]), &coordinator()).unwrap();
    mission.add_task(task('b', &['a']), &coordinator()).unwrap();
    mission
}
