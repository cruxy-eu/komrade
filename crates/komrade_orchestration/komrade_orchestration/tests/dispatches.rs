//! What becomes of a task that is handed to a worker.

mod common;

use common::{coordinator, id, mission_id, session, with_two};
use komrade_kernel::{DispatchId, SessionId};
use komrade_orchestration::{
    Actor, CloseMissionError, DispatchError, DispatchState, GiveUpError, Mission, MissionError,
    MissionState, NotOpenError, Place, Pursuit, StartedError, StopError, TaskStatus, Worker,
};

fn dispatch(letter: char) -> DispatchId {
    DispatchId::new(&format!("dis-{}", letter.to_string().repeat(16))).unwrap()
}

fn worker(workspace: &str) -> Worker {
    Worker {
        session: SessionId::from("c0c0c0c0"),
        workspace: workspace.parse().unwrap(),
    }
}

/// `mission`, whose task `a` was handed out as the dispatch `letter`.
fn handed_out(mut mission: Mission, letter: char) -> Mission {
    let dispatched = mission.dispatch(&id('a'), dispatch(letter), None, &coordinator());
    dispatched.unwrap();
    mission
}

fn status(mission: &Mission) -> TaskStatus {
    mission.status_of(&id('a')).unwrap()
}

/// `mission`, whose task `a` was handed out as the dispatch `letter`, which was stopped before an agent ran.
fn stopped(mission: Mission, letter: char) -> Mission {
    let mut mission = handed_out(mission, letter);
    mission.stop(&dispatch(letter), &coordinator()).unwrap();
    mission
}

#[test]
fn a_task_is_worked_on_from_its_dispatch_until_that_is_over() {
    let mut mission = handed_out(with_two(), 'a');
    assert_eq!(status(&mission), TaskStatus::Working);
    mission
        .started(&dispatch('a'), worker("komrade/search"))
        .unwrap();
    assert_eq!(status(&mission), TaskStatus::Working);
    let again = mission.started(&dispatch('a'), worker("komrade/search"));
    assert_eq!(again, Ok(()));
    let another = Worker {
        session: SessionId::from("d1d1d1d1"),
        ..worker("komrade/search")
    };
    let error = StartedError::AnotherWorks {
        dispatch: dispatch('a'),
        session: SessionId::from("c0c0c0c0"),
    };
    assert_eq!(mission.started(&dispatch('a'), another), Err(error));
    let at = mission.task(&id('a')).unwrap().dispatches[0].worker();
    assert_eq!(at, Some(&worker("komrade/search")));

    let ended = mission.stop(&dispatch('a'), &coordinator());
    ended.unwrap();
    assert_eq!(status(&mission), TaskStatus::Ready);
    let error = NotOpenError::Over {
        dispatch: dispatch('a'),
    };
    let late = mission.started(&dispatch('a'), worker("komrade/search"));
    let over = StartedError::NotOpen {
        error: error.clone(),
    };
    assert_eq!(late, Err(over));
    let again = mission.stop(&dispatch('a'), &Actor::Me);
    assert_eq!(again, Err(StopError::NotOpen { error }));
}

#[test]
fn only_a_ready_task_is_handed_out_and_only_by_who_runs_its_mission() {
    let mut mission = handed_out(with_two(), 'a');
    for (task, status) in [('a', TaskStatus::Working), ('b', TaskStatus::Pending)] {
        let refused = mission.dispatch(&id(task), dispatch('b'), None, &Actor::Me);
        let error = DispatchError::NotReady {
            task: id(task),
            status,
        };
        assert_eq!(refused, Err(error));
    }
    let another = session("e5f6a7b8");
    let refused = mission.dispatch(&id('a'), dispatch('b'), None, &another);
    assert_eq!(
        refused,
        Err(DispatchError::NotYours {
            mission: mission_id()
        })
    );
    let refused = mission.stop(&dispatch('a'), &another);
    assert_eq!(
        refused,
        Err(StopError::NotYours {
            mission: mission_id()
        })
    );

    let mut mission = stopped(with_two(), 'a');
    let refused = mission.dispatch(&id('a'), dispatch('a'), None, &Actor::Me);
    let error = DispatchError::DispatchTwice {
        dispatch: dispatch('a'),
    };
    assert_eq!(refused, Err(error));
    mission.close(&Actor::Me).unwrap();
    let refused = mission.dispatch(&id('a'), dispatch('b'), None, &Actor::Me);
    assert_eq!(
        refused,
        Err(DispatchError::Closed {
            mission: mission_id()
        })
    );
}

#[test]
fn a_task_that_somebody_works_on_is_not_given_up_and_its_mission_not_closed() {
    let mut mission = handed_out(with_two(), 'a');
    let refused = mission.give_up(&id('a'), &Actor::Me);
    assert_eq!(refused, Err(GiveUpError::Working { task: id('a') }));
    let refused = mission.close(&Actor::Me);
    let error = CloseMissionError::AtWork {
        tasks: vec![id('a')],
    };
    assert_eq!(refused, Err(error));
}

#[test]
fn the_next_attempt_is_where_the_last_worker_was_unless_somebody_names_a_place() {
    let place = |mission: &Mission| {
        let task = mission.task(&id('a')).unwrap();
        task.dispatches.last().unwrap().place.clone()
    };
    let within = |workspace: &str| Place::In {
        workspace: workspace.parse().unwrap(),
    };
    let mut mission = handed_out(with_two(), 'a');
    assert_eq!(place(&mission), Place::New);
    mission
        .started(&dispatch('a'), worker("komrade/search"))
        .unwrap();
    let ended = mission.stop(&dispatch('a'), &Actor::Me);
    ended.unwrap();

    // One that never started was nowhere.
    let mut mission = handed_out(stopped(mission, 'b'), 'c');
    assert_eq!(place(&mission), within("komrade/search"));
    let ended = mission.stop(&dispatch('c'), &Actor::Me);
    ended.unwrap();
    let named = Some(within("komrade/other"));
    let handed = mission.dispatch(&id('a'), dispatch('d'), named, &Actor::Me);
    handed.unwrap();
    assert_eq!(place(&mission), within("komrade/other"));
    // The place that somebody named is kept, although no agent ever ran there.
    mission.stop(&dispatch('d'), &Actor::Me).unwrap();
    let mut mission = handed_out(mission, 'e');
    assert_eq!(place(&mission), within("komrade/other"));

    mission
        .started(&dispatch('e'), worker("komrade/third"))
        .unwrap();
    mission.stop(&dispatch('e'), &Actor::Me).unwrap();
    let mission = handed_out(mission, 'f');
    assert_eq!(place(&mission), within("komrade/third"));
}

#[test]
fn what_was_kept_has_no_dispatch_twice_and_none_open_that_cannot_be() {
    let mission = handed_out(stopped(with_two(), 'a'), 'b');
    let kept = Mission::from_parts(mission.parts().clone());
    assert_eq!(kept, Ok(mission.clone()));
    let refused = |change: &dyn Fn(&mut komrade_orchestration::MissionParts)| {
        let mut parts = mission.parts().clone();
        change(&mut parts);
        Mission::from_parts(parts).unwrap_err()
    };

    let twice = refused(&|it| it.tasks[0].dispatches[0].id = dispatch('b'));
    assert_eq!(
        twice,
        MissionError::DispatchTwice {
            dispatch: dispatch('b')
        }
    );
    let open = |letter| MissionError::StillOpen {
        dispatch: dispatch(letter),
    };
    let first = refused(&|it| it.tasks[0].dispatches[0].state = DispatchState::Starting);
    assert_eq!(first, open('a'));
    let given_up = refused(&|it| it.tasks[0].pursuit = Pursuit::GivenUp);
    assert_eq!(given_up, open('b'));
    let waits = refused(&|it| {
        let last = it.tasks[0].dispatches.pop();
        it.tasks[1].dispatches.extend(last);
    });
    assert_eq!(waits, open('b'));
    let closed = refused(&|it| it.state = MissionState::Closed);
    assert_eq!(closed, open('b'));
}
