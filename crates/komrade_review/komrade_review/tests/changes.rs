//! Scenarios about the changes that someone follows: what review says became of each,
//! and which pull requests it tells each forge that someone looks at.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{NEXT_HEAD, Scene};
use komrade_review::{
    ChangeHead, ChangeId, ChangeUpdate, CheckCounts, Checks, CommitId, FeedError, Input, Output,
    PullRequestId, PullRequestNumber, PullRequestSummary, Review, SourceStatus, StackPlace,
    StatedBranch,
};

/// What review said became of followed changes, among what it returned, in order: what the inbox says of each,
/// and that one left. How their files stand is another set of scenarios.
fn updates(outputs: &[Output]) -> Vec<(ChangeId, ChangeUpdate)> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::PublishChange {
                update:
                    ChangeUpdate::Files { .. }
                    | ChangeUpdate::FilesMarked { .. }
                    | ChangeUpdate::Heads { .. }
                    | ChangeUpdate::OnForge { .. },
                ..
            } => None,
            Output::PublishChange { change, update, .. } => Some((change.clone(), update.clone())),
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
        unread: ChangeHead::Pushed,
        followers,
    }
}

/// Review with a checkout on `feature/one` and one on `feature/two` of widgets, and no pull request yet.
fn review_with_two_checkouts(scene: &Scene) -> Review {
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(
            0,
            vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&widgets, "feature/two"),
            ],
        ),
        scene.at(0),
    );
    review
}

#[test]
fn a_change_is_known_while_a_checkout_has_its_branch_or_a_forge_has_its_pull_request() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/two")]),
        scene.at(0),
    );
    let two = scene.change(&widgets, "feature/two");
    let one = scene.change(&widgets, "feature/one");

    let before = review
        .content(&two, ChangeHead::Pushed)
        .expect("a checkout has its branch")
        .clone();
    assert_eq!(before.summary.pull_request, None);
    assert_eq!(before.summary.base, None);
    assert_eq!(
        before.summary.forge.as_ref().map(|forge| &forge.status),
        Some(&SourceStatus::Waiting)
    );
    assert_eq!(review.content(&one, ChangeHead::Pushed), None);

    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", "main"),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(1),
    );

    let stacked = &review
        .content(&two, ChangeHead::Pushed)
        .expect("a checkout has its branch")
        .summary;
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
    // The change below it has no checkout, and its forge has its pull request.
    let below = &review
        .content(&one, ChangeHead::Pushed)
        .expect("a forge has its pull request")
        .summary;
    assert_eq!(
        below.pull_request.as_ref().map(|pr| pr.number.get()),
        Some(1)
    );
    assert_eq!(
        review.content(&scene.change(&widgets, "main"), ChangeHead::Pushed),
        None
    );
}

/// The stack of the change of `branch`, each by its branch and with its number.
fn stack_of(review: &Review, scene: &Scene, branch: &str) -> Vec<(String, Option<u64>)> {
    let change = scene.change(&scene.widgets(), branch);
    let content = review.content(&change, ChangeHead::Pushed).expect("known");
    let changes = content.summary.stack_changes.into_iter();
    let named = changes.map(|it| {
        let number = it.pull_request.map(|it| it.number.get());
        (it.branch.to_string(), number)
    });
    named.collect()
}

#[test]
fn a_change_says_its_whole_stack_from_the_trunk_up_and_one_in_no_stack_says_none() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let stacked = StatedBranch {
        base: Some("feature/two".parse().unwrap()),
        ..scene.checkout(&widgets, "feature/top")
    };
    review.handle(scene.stated(0, vec![stacked]), scene.at(0));
    let below = scene.pull_request(&widgets, 1, "feature/one", "main");
    let delivery = |below: &PullRequestSummary| {
        Input::Delivered(scene.delivery(vec![
            below.clone(),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/other", "feature/one"),
            scene.pull_request(&widgets, 4, "feature/alone", "main"),
        ]))
    };
    review.handle(delivery(&below), scene.at(1));

    let whole = [
        ("feature/one", Some(1)),
        ("feature/two", Some(2)),
        ("feature/top", None),
        ("feature/other", Some(3)),
    ];
    let whole = whole.map(|(branch, number)| (branch.to_owned(), number));
    for branch in ["feature/one", "feature/two", "feature/top", "feature/other"] {
        assert_eq!(stack_of(&review, &scene, branch), whole, "{branch}");
    }
    assert_eq!(stack_of(&review, &scene, "feature/alone"), []);

    // Who looks at one of them hears how another one stands now.
    let two = scene.change(&widgets, "feature/two");
    review.handle(follow(&two, 1), scene.at(2));
    let mut failed = below;
    let one_failed = Checks::Counted(CheckCounts {
        failed: 1,
        ..CheckCounts::default()
    });
    failed.checks = one_failed;
    let said = review.handle(delivery(&failed), scene.at(2));
    let updates = updates(&said);
    let Some((_, ChangeUpdate::Summary(summary))) = updates.first() else {
        panic!("a summary: {updates:?}");
    };
    let first = summary.stack_changes[0].pull_request.as_ref();
    assert_eq!(first.map(|it| it.checks), Some(one_failed));
}

#[test]
fn a_change_on_a_host_with_no_forge_has_none() {
    let scene = Scene::new();
    let elsewhere = "elsewhere.example/acme/widgets".parse().unwrap();
    let mut review = Review::new(Scene::config());

    review.handle(
        scene.stated(0, vec![scene.checkout(&elsewhere, "feature/one")]),
        scene.at(0),
    );

    let content = review
        .content(&scene.change(&elsewhere, "feature/one"), ChangeHead::Pushed)
        .expect("a checkout has its branch");
    assert_eq!(content.summary.forge, None);
}

#[test]
fn a_followed_change_says_what_became_of_it_and_one_that_nobody_follows_says_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_checkouts(&scene);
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
        review
            .content(&one, ChangeHead::Pushed)
            .map(|content| content.summary),
        Some((**summary).clone())
    );
}

#[test]
fn what_changes_nothing_of_a_followed_change_says_nothing_and_a_push_and_a_failure_do() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_checkouts(&scene);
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
    assert!(review.content(&two, ChangeHead::Pushed).is_some());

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
fn a_change_that_is_not_known_any_more_says_that_it_left_and_comes_back_whole() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_checkouts(&scene);
    let one = scene.change(&widgets, "feature/one");
    review.handle(follow(&one, 1), scene.at(1));
    let only_two = scene.stated(2, vec![scene.checkout(&widgets, "feature/two")]);

    let gone = review.handle(only_two, scene.at(2));

    assert_eq!(updates(&gone), [(one.clone(), ChangeUpdate::Left)]);
    assert_eq!(review.content(&one, ChangeHead::Pushed), None);

    let back = review.handle(
        scene.stated(3, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(3),
    );
    let said = updates(&back);
    let [(change, ChangeUpdate::Summary(summary))] = said.as_slice() else {
        panic!("one summary: {said:?}");
    };
    assert_eq!(*change, one);
    assert_eq!(
        **summary,
        review.content(&one, ChangeHead::Pushed).unwrap().summary
    );
}

#[test]
fn a_pull_request_with_no_checkout_is_a_change_that_can_be_followed() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let asks_my_review = scene.pull_request(&widgets, 3, "feature/theirs", "main");
    let theirs = scene.change(&widgets, "feature/theirs");

    review.handle(
        Input::Delivered(scene.delivery(vec![asks_my_review.clone()])),
        scene.at(1),
    );
    let followed = review.handle(follow(&theirs, 1), scene.at(2));

    let content = review
        .content(&theirs, ChangeHead::Pushed)
        .expect("its forge has it");
    assert_eq!(content.summary.pull_request, Some(asks_my_review));
    assert_eq!(looks(&followed), [vec![3]]);
    assert!(
        followed
            .iter()
            .any(|output| matches!(output, Output::Fetch { change, .. } if *change == theirs)),
        "its head is asked for, as the head of any followed change: {followed:?}"
    );
}

#[test]
fn following_a_change_that_review_does_not_know_does_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_checkouts(&scene);
    let unknown = scene.change(&widgets, "feature/none");

    // Its stream ends before a snapshot, so review hears of one follower, and that it is gone again.
    let followed = review.handle(follow(&unknown, 1), scene.at(2));
    let left = review.handle(follow(&unknown, 0), scene.at(2));

    // Nothing at all follows: no forge is told to look, so none is asked, no head is fetched, and nothing is
    // published.
    assert_eq!(followed, []);
    assert_eq!(left, []);
    assert_eq!(review.content(&unknown, ChangeHead::Pushed), None);
}

#[test]
fn a_forge_is_handed_the_pull_requests_that_someone_follows_each_time_that_set_changes() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = review_with_two_checkouts(&scene);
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
    let mut review = review_with_two_checkouts(&scene);
    let one = scene.change(&widgets, "feature/one");

    // It has no pull request yet, so there is none to look at.
    assert_eq!(
        looks(&review.handle(follow(&one, 1), scene.at(1))),
        [] as [Vec<u64>; 0]
    );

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
