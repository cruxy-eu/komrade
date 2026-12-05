//! Scenarios about the changes that someone follows: what review says became of each,
//! and which pull requests it tells each forge that someone looks at.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{NEXT_HEAD, Scene};
use komrade_review::{
    ChangeId, ChangeUpdate, CommitId, FeedError, Input, Output, PullRequestId, PullRequestNumber,
    Review, SourceStatus, StackPlace,
};

/// What review said became of followed changes, among what it returned, in order: what the inbox says of each,
/// and that one left. How their files stand is another set of scenarios.
fn updates(outputs: &[Output]) -> Vec<(ChangeId, ChangeUpdate)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::PublishChange {
                update: ChangeUpdate::Files(_),
                ..
            } => None,
            Output::PublishChange { change, update } => Some((change.clone(), update.clone())),
            _ => None,
        })
        .collect()
}

/// The numbers of the pull requests that review told the forge someone looks at, for each time it said so.
fn looks(outputs: &[Output]) -> Vec<Vec<u64>> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::LookAt {
                host,
                pull_requests,
            } => {
                assert_eq!(*host, Scene::host());
                Some(pull_requests.iter().map(|id| id.number.get()).collect())
            }
            _ => None,
        })
        .collect()
}

fn follow(change: &ChangeId, followers: u32) -> Input {
    Input::ChangeFollowersChanged {
        change: change.clone(),
        followers,
    }
}

/// Review with a worktree on `feature/one` and one on `feature/two` of widgets, and no pull request yet.
fn review_with_two_worktrees(scene: &Scene) -> Review {
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, "feature/one"),
                    scene.worktree(&widgets, "feature/two"),
                ],
            ),
        },
        scene.at(0),
    );
    review
}

#[test]
fn a_change_is_known_while_a_row_names_its_branch_and_a_row_of_a_stack_is_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/two")]),
        },
        scene.at(0),
    );
    let two = scene.change(&widgets, "feature/two");
    let one = scene.change(&widgets, "feature/one");

    let before = review.content(&two).expect("a row names it").clone();
    assert_eq!(before.summary.pull_request, None);
    assert_eq!(before.summary.base, None);
    assert_eq!(
        before.summary.forge.as_ref().map(|forge| &forge.status),
        Some(&SourceStatus::Waiting)
    );
    assert_eq!(review.content(&one), None);

    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", "main"),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(1),
    );

    let stacked = &review.content(&two).expect("a row names it").summary;
    assert_eq!(
        stacked.pull_request,
        Some(scene.pull_request(&widgets, 2, "feature/two", "feature/one"))
    );
    assert_eq!(
        stacked.base.as_ref().map(|base| base.as_str()),
        Some("feature/one")
    );
    assert_eq!(
        stacked.stack,
        Some(StackPlace {
            position: 2,
            size: 2,
            id: None
        })
    );
    let forge = stacked.forge.as_ref().expect("its host has a forge");
    assert_eq!(
        (forge.id.as_str(), forge.title.as_str()),
        ("example.com", "Example")
    );
    assert_eq!(forge.status, SourceStatus::Current { at: scene.at(1) });
    // The branch below it has no row that a source states, and the row of the stack names it.
    let below = &review
        .content(&one)
        .expect("a row of the stack names it")
        .summary;
    assert_eq!(
        below.pull_request.as_ref().map(|pr| pr.number.get()),
        Some(1)
    );
    assert_eq!(review.content(&scene.change(&widgets, "main")), None);
}

#[test]
fn a_change_on_a_host_with_no_forge_has_none() {
    let scene = Scene::new();
    let elsewhere = "elsewhere.example/acme/widgets".parse().unwrap();
    let mut review = Review::new(Scene::config());

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&elsewhere, "feature/one")]),
        },
        scene.at(0),
    );

    let content = review
        .content(&scene.change(&elsewhere, "feature/one"))
        .expect("a row names it");
    assert_eq!(content.summary.forge, None);
}

#[test]
fn a_followed_change_says_what_became_of_it_and_one_that_nobody_follows_says_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    let one = scene.change(&widgets, "feature/one");

    // Following says nothing by itself: the follower gets what the change is with its snapshot.
    let followed = review.handle(follow(&one, 1), scene.at(1));
    assert_eq!(updates(&followed), []);

    let delivery = scene.delivery(vec![
        scene.pull_request(&widgets, 1, "feature/one", "main"),
        scene.pull_request(&widgets, 2, "feature/two", "main"),
    ]);
    let delivered = review.handle(Input::Delivered(delivery.clone()), scene.at(2));

    let said = updates(&delivered);
    let [(change, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary, of the followed change: {said:?}");
    };
    assert_eq!(*change, one);
    assert_eq!(
        summary.pull_request,
        Some(scene.pull_request(&widgets, 1, "feature/one", "main"))
    );
    assert_eq!(
        summary.forge.as_ref().map(|forge| &forge.status),
        Some(&SourceStatus::Current { at: scene.at(2) })
    );
    assert_eq!(
        review.content(&one).map(|content| &content.summary),
        Some(&**summary)
    );
}

#[test]
fn what_changes_nothing_of_a_followed_change_says_nothing_and_a_push_and_a_failure_do() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    let one = scene.change(&widgets, "feature/one");
    let two = scene.change(&widgets, "feature/two");
    review.handle(follow(&one, 1), scene.at(1));
    let first = scene.pull_request(&widgets, 1, "feature/one", "main");
    let second = scene.pull_request(&widgets, 2, "feature/two", "main");
    review.handle(
        Input::Delivered(scene.delivery(vec![first.clone(), second.clone()])),
        scene.at(2),
    );

    // The other change moves, and the followed one does not: only the moment of its forge does.
    let mut moved = second.clone();
    moved.head_commit = CommitId::new(NEXT_HEAD).unwrap();
    let other = review.handle(
        Input::Delivered(scene.delivery(vec![first.clone(), moved.clone()])),
        scene.at(3),
    );
    let said = updates(&other);
    let [(change, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(
        (change, &summary.pull_request),
        (&one, &Some(first.clone()))
    );

    let mut pushed = first.clone();
    pushed.head_commit = CommitId::new(NEXT_HEAD).unwrap();
    let push = review.handle(
        Input::Delivered(scene.delivery(vec![pushed.clone(), moved])),
        scene.at(3),
    );
    let said = updates(&push);
    let [(_, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(summary.pull_request, Some(pushed));
    assert!(review.content(&two).is_some());

    let unreachable = FeedError::Unreachable {
        reason: "the network is down".to_owned(),
    };
    let failure = Input::FeedFailed {
        host: Scene::host(),
        error: unreachable.clone(),
    };
    let failed = review.handle(failure.clone(), scene.at(4));
    let said = updates(&failed);
    let [(_, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(
        summary.forge.as_ref().map(|forge| &forge.status),
        Some(&SourceStatus::Old {
            since: scene.at(4),
            error: unreachable
        })
    );
    // The same failure again leaves the forge old since the same moment.
    assert_eq!(updates(&review.handle(failure, scene.at(5))), []);
}

#[test]
fn a_change_that_no_row_names_any_more_says_that_it_left_and_comes_back_whole() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    let one = scene.change(&widgets, "feature/one");
    review.handle(follow(&one, 1), scene.at(1));
    let only_two = Input::RowsStated {
        source: Scene::sessions(),
        stated: scene.rows(2, vec![scene.worktree(&widgets, "feature/two")]),
    };

    let gone = review.handle(only_two, scene.at(2));

    assert_eq!(updates(&gone), [(one.clone(), ChangeUpdate::Left)]);
    assert_eq!(review.content(&one), None);

    let back = review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(3, vec![scene.worktree(&widgets, "feature/one")]),
        },
        scene.at(3),
    );
    let said = updates(&back);
    let [(change, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(*change, one);
    assert_eq!(**summary, review.content(&one).unwrap().summary);
}

#[test]
fn following_a_change_that_review_does_not_know_does_nothing_also_when_its_branch_has_a_pull_request()
 {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    // A forge delivers a pull request of a branch that no row names: it makes no row, and no change.
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            3,
            "feature/none",
            "main",
        )])),
        scene.at(1),
    );
    let unknown = scene.change(&widgets, "feature/none");

    // Its stream ends before a snapshot, so review hears of one follower, and that it is gone again.
    let followed = review.handle(follow(&unknown, 1), scene.at(2));
    let left = review.handle(follow(&unknown, 0), scene.at(2));

    // Nothing at all follows: no forge is told to look, so none is asked, no head is fetched, and nothing is
    // published.
    assert_eq!(followed, []);
    assert_eq!(left, []);
    assert_eq!(review.content(&unknown), None);
}

#[test]
fn a_forge_is_handed_the_pull_requests_that_someone_follows_each_time_that_set_changes() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    let one = scene.change(&widgets, "feature/one");
    let two = scene.change(&widgets, "feature/two");
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", "main"),
            scene.pull_request(&widgets, 2, "feature/two", "main"),
        ])),
        scene.at(1),
    );

    let first = review.handle(follow(&one, 1), scene.at(2));
    assert!(first.contains(&Output::LookAt {
        host: Scene::host(),
        pull_requests: vec![PullRequestId {
            repository: widgets.clone(),
            number: PullRequestNumber::new(1).unwrap(),
        }],
    }));
    assert_eq!(looks(&first), [vec![1]]);
    // A second follower of the same change looks at nothing new.
    assert_eq!(
        looks(&review.handle(follow(&one, 2), scene.at(2))),
        [] as [Vec<u64>; 0]
    );
    assert_eq!(
        looks(&review.handle(follow(&two, 1), scene.at(3))),
        [vec![1, 2]]
    );
    assert_eq!(
        looks(&review.handle(follow(&one, 1), scene.at(3))),
        [] as [Vec<u64>; 0]
    );
    assert_eq!(
        looks(&review.handle(follow(&one, 0), scene.at(4))),
        [vec![2]]
    );
    assert_eq!(
        looks(&review.handle(follow(&two, 0), scene.at(5))),
        [vec![]]
    );
}

#[test]
fn a_followed_change_joins_the_set_when_its_pull_request_comes_and_leaves_it_when_it_goes() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_worktrees(&scene);
    let one = scene.change(&widgets, "feature/one");

    // It has no pull request yet, so there is none to look at.
    assert_eq!(review.handle(follow(&one, 1), scene.at(1)), []);

    let opened = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            "main",
        )])),
        scene.at(2),
    );
    assert_eq!(looks(&opened), [vec![1]]);

    let merged = review.handle(Input::Delivered(scene.delivery(vec![])), scene.at(3));
    assert_eq!(looks(&merged), [vec![]]);
    let said = updates(&merged);
    let [(_, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(summary.pull_request, None);
}
