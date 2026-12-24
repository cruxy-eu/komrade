//! Scenarios that hand review the branches of checkouts and the deliveries of forges,
//! and compare the events that come out, and what review asks of its forges.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{DEFAULT_BRANCH, NEXT_HEAD, Scene};
use komrade_kernel::Repository;
use komrade_review::{
    Answer, BranchName, ChangeHead, CommitId, FeedError, ForgeHost, Input, Output,
    PullRequestNumber, PullRequestSummary, RefreshError, Request, RequestId, Review, ReviewConfig,
    ReviewEvent, SourceStatus, StatedBranch,
};

/// The events among what review returned, in their order.
fn emitted(outputs: Vec<Output>) -> Vec<ReviewEvent> {
    outputs
        .into_iter()
        .filter_map(|output| match output {
            Output::Emit(event) => Some(event),
            _ => None,
        })
        .collect()
}

/// The event that says the forge of the scene is current as of `minutes`.
fn current_as_of(scene: &Scene, minutes: i64) -> ReviewEvent {
    ReviewEvent::ForgeStatusChanged {
        host: Scene::host(),
        status: SourceStatus::Current {
            at: scene.at(minutes),
        },
    }
}

#[test]
fn a_change_appears_when_a_checkout_has_its_branch_and_when_a_forge_delivers_its_pull_request() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());

    let stated = review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );
    let delivered = review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/theirs", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );

    assert_eq!(
        emitted(stated),
        [ReviewEvent::ChangeAppeared {
            change: scene.change(&widgets, "feature/one"),
        }]
    );
    assert_eq!(
        emitted(delivered),
        [
            ReviewEvent::PullRequestChanged {
                change: scene.change(&widgets, "feature/one"),
                pull_request: PullRequestNumber::new(1).ok(),
                at: Some(scene.at(0)),
            },
            ReviewEvent::BaseChanged {
                change: scene.change(&widgets, "feature/one"),
                base: BranchName::new(DEFAULT_BRANCH).ok(),
            },
            ReviewEvent::ChangeAppeared {
                change: scene.change(&widgets, "feature/theirs"),
            },
            current_as_of(&scene, 1),
        ],
        "a pull request with no checkout makes its change known by itself"
    );
}

#[test]
fn the_same_branches_twice_say_nothing_and_an_older_set_is_left_out() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    let stated = scene.stated(5, vec![scene.checkout(&widgets, "feature/one")]);

    review.handle(stated.clone(), scene.at(5));
    assert_eq!(review.handle(stated, scene.at(6)), []);
    assert_eq!(
        review.handle(scene.stated(4, Vec::new()), scene.at(7)),
        [],
        "it was stated for an earlier moment than what review holds"
    );

    let newer = review.handle(scene.stated(8, Vec::new()), scene.at(9));
    assert_eq!(emitted(newer), [ReviewEvent::ChangeLeft { change: one }]);
}

#[test]
fn a_checkout_that_goes_while_its_pull_request_stays_says_nothing_and_the_change_leaves_with_both()
{
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );

    let without_the_checkout = review.handle(scene.stated(2, Vec::new()), scene.at(2));
    assert_eq!(emitted(without_the_checkout), []);
    assert!(
        review.content(&one, ChangeHead::Pushed).is_some(),
        "its forge still has it"
    );

    let merged = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(3));
    assert_eq!(
        emitted(merged),
        [
            ReviewEvent::ChangeLeft {
                change: one.clone()
            },
            current_as_of(&scene, 3),
        ]
    );
    assert_eq!(review.content(&one, ChangeHead::Pushed), None);
}

#[test]
fn a_pull_request_that_is_opened_and_then_merged_comes_and_goes_and_its_change_stays() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(0, vec![scene.checkout(&widgets, "feature/one")]),
        scene.at(0),
    );

    let opened = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(1),
    );
    assert_eq!(
        emitted(opened),
        [
            ReviewEvent::PullRequestChanged {
                change: one.clone(),
                pull_request: PullRequestNumber::new(1).ok(),
                at: Some(scene.at(0)),
            },
            ReviewEvent::BaseChanged {
                change: one.clone(),
                base: BranchName::new(DEFAULT_BRANCH).ok(),
            },
            current_as_of(&scene, 1),
        ]
    );

    let merged = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(2));
    assert_eq!(
        emitted(merged),
        [
            ReviewEvent::PullRequestChanged {
                change: one.clone(),
                pull_request: None,
                at: None,
            },
            ReviewEvent::BaseChanged {
                change: one.clone(),
                base: None,
            },
            current_as_of(&scene, 2),
        ]
    );
    assert!(
        review.content(&one, ChangeHead::Pushed).is_some(),
        "a checkout still has its branch"
    );
}

#[test]
fn a_push_moves_the_pushed_head_at_the_moment_its_forge_says() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        updated_at: scene.at(7),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    let moved = review.handle(
        Input::Delivered(scene.delivery(vec![pushed.clone()])),
        scene.at(9),
    );
    assert_eq!(
        emitted(moved),
        [
            ReviewEvent::ChangeMoved {
                change: one.clone(),
                head: ChangeHead::Pushed,
                commit: CommitId::new(NEXT_HEAD).unwrap(),
                at: scene.at(7),
            },
            ReviewEvent::PullRequestChanged {
                change: one,
                pull_request: PullRequestNumber::new(1).ok(),
                at: Some(scene.at(7)),
            },
            current_as_of(&scene, 9),
        ],
        "when is what the forge says, and not when review heard of it"
    );

    let again = review.handle(Input::Delivered(scene.delivery(vec![pushed])), scene.at(10));
    assert_eq!(
        emitted(again),
        [current_as_of(&scene, 10)],
        "the forge is current as of a later moment, and no change moved"
    );
}

#[test]
fn a_checkout_that_states_another_base_changes_the_base_of_a_change_with_no_pull_request() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let two = scene.change(&widgets, "feature/two");
    let mut review = Review::new(Scene::config());
    let started_from = |base: &str| StatedBranch {
        base: BranchName::new(base).ok(),
        ..scene.checkout(&widgets, "feature/two")
    };
    review.handle(
        scene.stated(0, vec![started_from(DEFAULT_BRANCH)]),
        scene.at(0),
    );

    let another_base = review.handle(
        scene.stated(1, vec![started_from("feature/one")]),
        scene.at(1),
    );
    assert_eq!(
        emitted(another_base),
        [ReviewEvent::BaseChanged {
            change: two.clone(),
            base: BranchName::new("feature/one").ok(),
        }]
    );

    // The base of a pull request counts before the one a checkout states.
    let opened = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            2,
            "feature/two",
            DEFAULT_BRANCH,
        )])),
        scene.at(2),
    );
    assert!(emitted(opened).contains(&ReviewEvent::BaseChanged {
        change: two,
        base: BranchName::new(DEFAULT_BRANCH).ok(),
    }));
}

#[test]
fn a_forge_that_stops_answering_says_so_once_and_says_when_it_answers_again() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let unreachable = FeedError::Unreachable {
        reason: "connection refused".into(),
    };
    let failed = Input::FeedFailed {
        host: Scene::host(),
        error: unreachable.clone(),
    };

    let first = review.handle(failed.clone(), scene.at(3));
    let same = review.handle(failed, scene.at(4));
    let answered = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(5));

    assert_eq!(
        emitted(first),
        [ReviewEvent::ForgeStatusChanged {
            host: Scene::host(),
            status: SourceStatus::Old {
                since: scene.at(3),
                error: unreachable,
            },
        }]
    );
    assert_eq!(emitted(same), [], "it is old since the same moment");
    assert_eq!(emitted(answered), [current_as_of(&scene, 5)]);
}

#[test]
fn a_host_without_a_forge_delivers_nothing() {
    let scene = Scene::new();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(Scene::config());

    let from_no_forge = review.handle(
        Input::Delivered(komrade_review::Delivery {
            host: ForgeHost::of(&tools),
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(0),
    );

    assert_eq!(from_no_forge, []);
    assert_eq!(
        review.content(&scene.change(&tools, "feature/tool"), ChangeHead::Pushed),
        None
    );
}

#[test]
fn feeds_work_while_someone_follows() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, scene.at(0)),
        [Output::FeedWorks {
            host: Scene::host()
        }]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, scene.at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, scene.at(2)),
        [Output::FeedRests {
            host: Scene::host()
        }]
    );
}

#[test]
fn a_refresh_of_a_repository_asks_its_forge_now_when_its_host_has_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(Scene::config());
    review.handle(
        scene.stated(
            0,
            vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&tools, "feature/tool"),
            ],
        ),
        scene.at(0),
    );
    let of_widgets = RequestId::new(7);
    let of_tools = RequestId::new(8);

    let asked = review.handle(
        Input::Requested {
            id: of_widgets,
            request: Request::Refresh {
                repository: Some(widgets),
            },
        },
        scene.at(1),
    );
    let without_a_forge = review.handle(
        Input::Requested {
            id: of_tools,
            request: Request::Refresh {
                repository: Some(tools),
            },
        },
        scene.at(1),
    );

    assert_eq!(
        asked,
        [
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id: of_widgets,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
    assert_eq!(
        without_a_forge,
        [Output::Answer {
            id: of_tools,
            answer: Answer::Refreshed(Ok(())),
        }]
    );
}

#[test]
fn a_refresh_of_everything_asks_every_forge_also_before_one_answered() {
    let scene = Scene::new();
    let elsewhere = ForgeHost::new("elsewhere.org").unwrap();
    let mut review = Review::new(ReviewConfig::new([
        (Scene::host(), "Example".to_owned()),
        (elsewhere.clone(), "Elsewhere".to_owned()),
    ]));
    let id = RequestId::new(1);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh { repository: None },
        },
        scene.at(0),
    );

    assert_eq!(
        outputs,
        [
            Output::AskNow { host: elsewhere },
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
}

#[test]
fn a_repository_is_known_by_a_change_with_no_checkout_too_and_another_one_is_refused() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/theirs",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );
    let of_widgets = RequestId::new(2);
    let of_gadgets = RequestId::new(3);
    let refresh = |id, repository: &Repository| Input::Requested {
        id,
        request: Request::Refresh {
            repository: Some(repository.clone()),
        },
    };

    let known = review.handle(refresh(of_widgets, &widgets), scene.at(1));
    let unknown = review.handle(refresh(of_gadgets, &gadgets), scene.at(1));

    assert_eq!(
        known,
        [
            Output::AskNow {
                host: Scene::host()
            },
            Output::Answer {
                id: of_widgets,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
    assert_eq!(
        unknown,
        [Output::Answer {
            id: of_gadgets,
            answer: Answer::Refreshed(Err(RefreshError::UnknownRepository {
                repository: gadgets
            })),
        }]
    );
}
