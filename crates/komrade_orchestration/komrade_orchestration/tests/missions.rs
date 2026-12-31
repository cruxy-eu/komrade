//! What holds within a mission.

mod common;

use common::{coordinator, id, mission_id, opened, session, task, with_two};
use komrade_kernel::SessionId;
use komrade_orchestration::{
    Actor, AddTaskError, CloseMissionError, Coordinator, GiveUpError, HandOverError, Mission,
    MissionError, MissionState, ReopenError, TaskStatus,
};

#[test]
fn a_task_that_depends_on_nothing_is_ready_and_another_one_waits() {
    let mission = with_two();
    assert_eq!(mission.status_of(&id('a')), Some(TaskStatus::Ready));
    assert_eq!(mission.status_of(&id('b')), Some(TaskStatus::Pending));
    assert_eq!(mission.status_of(&id('c')), None);
}

#[test]
fn a_task_depends_only_on_those_that_were_there_before_it() {
    let mut mission = with_two();
    let before = mission.clone();
    let (new, dependency) = (id('c'), id('c'));
    let itself = MissionError::NotBefore {
        task: new,
        dependency,
    };
    for (new, error) in [
        (task('a', &[]), MissionError::TaskTwice { task: id('a') }),
        (
            task('c', &['a', 'd']),
            MissionError::NotBefore {
                task: id('c'),
                dependency: id('d'),
            },
        ),
        (task('c', &['c']), itself),
    ] {
        let added = mission.add_task(new, &Actor::Me);
        assert_eq!(added, Err(AddTaskError::DoesNotFit { error }));
    }
    assert_eq!(mission, before);
}

#[test]
fn what_was_kept_is_a_mission_only_when_its_tasks_fit() {
    let mission = with_two();
    let kept = Mission::from_parts(mission.parts().clone());
    assert_eq!(kept, Ok(mission.clone()));

    let mut circle = mission.parts().clone();
    circle.tasks[0].after = [id('b')].into();
    let (task, dependency) = (id('a'), id('b'));
    let error = MissionError::NotBefore { task, dependency };
    assert_eq!(Mission::from_parts(circle), Err(error));

    let mut twice = mission.parts().clone();
    twice.tasks[1].id = id('a');
    let error = MissionError::TaskTwice { task: id('a') };
    assert_eq!(Mission::from_parts(twice), Err(error));
}

#[test]
fn its_coordinator_and_i_say_what_becomes_of_it_and_nobody_else() {
    let mission = mission_id;
    for by in [coordinator(), Actor::Me] {
        let mut it = opened();
        it.add_task(task('a', &[]), &by).unwrap();
        it.give_up(&id('a'), &by).unwrap();
        it.close(&by).unwrap();
        assert_eq!(it.parts().state, MissionState::Closed);
    }
    let mut it = with_two();
    let before = it.clone();
    let another = session("e5f6a7b8");
    let added = it.add_task(task('c', &[]), &another);
    assert_eq!(added, Err(AddTaskError::NotYours { mission: mission() }));
    let given_up = it.give_up(&id('a'), &another);
    assert_eq!(given_up, Err(GiveUpError::NotYours { mission: mission() }));
    let closed = it.close(&another);
    assert_eq!(
        closed,
        Err(CloseMissionError::NotYours { mission: mission() })
    );
    assert_eq!(it, before);
}

#[test]
fn a_task_that_was_given_up_failed_until_i_open_it_again() {
    let mut mission = with_two();
    // Also one that is not ready.
    for letter in ['a', 'b'] {
        mission.give_up(&id(letter), &coordinator()).unwrap();
        assert_eq!(mission.status_of(&id(letter)), Some(TaskStatus::Failed));
    }
    let reopened = mission.reopen(&id('a'), &coordinator());
    assert_eq!(reopened, Err(ReopenError::NotYours { task: id('a') }));
    assert_eq!(mission.status_of(&id('a')), Some(TaskStatus::Failed));

    mission.reopen(&id('a'), &Actor::Me).unwrap();
    mission.reopen(&id('b'), &Actor::Me).unwrap();
    assert_eq!(mission, with_two());

    let reopened = mission.reopen(&id('b'), &Actor::Me);
    let (task, status) = (id('b'), TaskStatus::Pending);
    assert_eq!(reopened, Err(ReopenError::NotFailed { task, status }));
}

#[test]
fn a_task_of_no_such_id_is_neither_given_up_nor_opened_again() {
    let mut it = with_two();
    let (mission, task) = (mission_id(), id('c'));
    let error = GiveUpError::NoSuchTask { mission, task };
    assert_eq!(it.give_up(&id('c'), &Actor::Me), Err(error));
    let (mission, task) = (mission_id(), id('c'));
    let error = ReopenError::NoSuchTask { mission, task };
    assert_eq!(it.reopen(&id('c'), &Actor::Me), Err(error));
}

#[test]
fn a_closed_mission_keeps_its_tasks_as_they_were() {
    let mission = mission_id;
    let mut it = with_two();
    it.close(&coordinator()).unwrap();
    let closed = it.clone();

    let added = it.add_task(task('c', &[]), &Actor::Me);
    assert_eq!(added, Err(AddTaskError::Closed { mission: mission() }));
    let given_up = it.give_up(&id('a'), &Actor::Me);
    assert_eq!(given_up, Err(GiveUpError::Closed { mission: mission() }));
    let reopened = it.reopen(&id('a'), &Actor::Me);
    assert_eq!(reopened, Err(ReopenError::Closed { mission: mission() }));
    it.close(&Actor::Me).unwrap();
    assert_eq!(it, closed);
}

#[test]
fn a_mission_goes_to_another_coordinator_who_then_runs_it_alone() {
    let (first, second) = (coordinator(), session("e5f6a7b8"));
    let to = || Coordinator::Session {
        id: SessionId::from("e5f6a7b8"),
        workspace: Some("komrade/hq-search".parse().unwrap()),
    };
    let mission = mission_id;
    for by in [first.clone(), Actor::Me] {
        let mut it = with_two();
        let taken = it.hand_over(to(), &second);
        assert_eq!(taken, Err(HandOverError::NotYours { mission: mission() }));

        it.hand_over(to(), &by).unwrap();
        assert_eq!(it.parts().coordinator, to());
        let added = it.add_task(task('c', &[]), &first);
        assert_eq!(added, Err(AddTaskError::NotYours { mission: mission() }));
        it.add_task(task('c', &[]), &second).unwrap();

        it.close(&second).unwrap();
        let handed = it.hand_over(Coordinator::Me, &Actor::Me);
        assert_eq!(handed, Err(HandOverError::Closed { mission: mission() }));
    }
}
