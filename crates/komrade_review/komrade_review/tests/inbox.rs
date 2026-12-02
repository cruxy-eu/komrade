//! Scenarios that hand review my checkouts and the deliveries of forges, and compare the inbox and the events
//! that come out.

mod common;

use common::{DEFAULT_BRANCH, NEXT_HEAD, Outline, Scene};
use komrade_kernel::{Repository, SessionId};
use komrade_review::{
    Answer, BranchName, Checkout, CommitId, Concern, Delivery, FeedError, ForgeHost, Input, Output,
    ProjectLabel, PullRequestNumber, PullRequestSummary, RefreshError, Request, RequestId, Review,
    ReviewConfig, ReviewEvent,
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

#[test]
fn before_anything_is_said_the_inbox_is_empty_and_names_its_sources() {
    let review = Review::new(ReviewConfig::new([Scene::host()]));

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: waiting
forge example.com: waiting
"
    );
}

#[test]
fn a_worktree_of_mine_makes_a_row_and_a_pull_request_without_one_makes_none() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let asks_my_review = PullRequestSummary {
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&gadgets, 7, "feature/theirs", DEFAULT_BRANCH)
    };

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, DEFAULT_BRANCH),
                scene.checkout(&widgets, "feature/one"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/elsewhere", DEFAULT_BRANCH),
            asks_my_review,
        ])),
        scene.at(1),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:01:00Z
example.com/acme/widgets
  feature/one #1 onto main
  main
"
    );
}

#[test]
fn a_pull_request_is_attached_to_its_row_whichever_of_the_two_is_said_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let checkouts = Input::CheckoutsChanged {
        as_of: scene.at(0),
        checkouts: vec![scene.checkout(&widgets, "feature/one")],
    };
    let delivered = Input::Delivered(scene.delivery(vec![scene.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]));

    let mut row_first = Review::new(ReviewConfig::new([Scene::host()]));
    row_first.handle(checkouts.clone(), scene.at(1));
    row_first.handle(delivered.clone(), scene.at(1));
    let mut pull_request_first = Review::new(ReviewConfig::new([Scene::host()]));
    pull_request_first.handle(delivered, scene.at(1));
    assert_eq!(pull_request_first.inbox().groups, []);
    pull_request_first.handle(checkouts, scene.at(1));

    assert_eq!(row_first.inbox(), pull_request_first.inbox());
    assert_eq!(
        Outline(row_first.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:01:00Z
example.com/acme/widgets
  feature/one #1 onto main
"
    );
}

#[test]
fn the_same_checkouts_twice_change_nothing_and_an_older_set_is_left_out() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let stated = Input::CheckoutsChanged {
        as_of: scene.at(5),
        checkouts: vec![scene.checkout(&widgets, "feature/one")],
    };

    let first = review.handle(stated.clone(), scene.at(5));
    assert_eq!(
        emitted(first),
        [ReviewEvent::ChangeAppeared {
            change: one.clone()
        }]
    );
    assert_eq!(review.handle(stated, scene.at(6)), []);

    let older = Input::CheckoutsChanged {
        as_of: scene.at(4),
        checkouts: Vec::new(),
    };
    assert_eq!(review.handle(older, scene.at(7)), []);

    let newer = Input::CheckoutsChanged {
        as_of: scene.at(8),
        checkouts: Vec::new(),
    };
    assert_eq!(
        emitted(review.handle(newer, scene.at(9))),
        [ReviewEvent::ChangeLeft { change: one }]
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:08:00Z
forge example.com: waiting
"
    );
}

#[test]
fn a_stack_follows_the_bases_of_the_pull_requests_and_the_branch_a_session_started_from() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let of_a_session = Checkout {
        sessions: vec![SessionId::from("a1b2c3d4")],
        started_from: Some(BranchName::new("feature/two").unwrap()),
        ..scene.checkout(&widgets, "feature/three")
    };

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/alone"),
                scene.checkout(&widgets, "feature/one"),
                of_a_session,
                scene.checkout(&widgets, "feature/two"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/one #1 onto main
    feature/two #2 onto feature/one
      feature/three onto feature/two
  feature/alone
"
    );
}

#[test]
fn nothing_is_stacked_on_a_row_whose_base_is_not_known() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let started_from_scratch = Checkout {
        started_from: Some(BranchName::new("scratch").unwrap()),
        ..scene.checkout(&widgets, "feature/on-scratch")
    };

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, DEFAULT_BRANCH),
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&widgets, "scratch"),
                started_from_scratch,
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/one #1 onto main
  feature/on-scratch onto scratch
  main
  scratch
"
    );
}

#[test]
fn a_pull_request_of_a_stack_without_a_worktree_has_no_row_and_the_row_above_it_is_a_root() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&widgets, "feature/three"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/two"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/one #1 onto main
  feature/three #3 onto feature/two
"
    );
}

#[test]
fn the_children_of_one_parent_are_listed_by_number_and_the_ones_without_a_pull_request_after() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let started_from_the_parent = |branch| Checkout {
        started_from: Some(BranchName::new("feature/parent").unwrap()),
        ..scene.checkout(&widgets, branch)
    };

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/parent"),
                scene.checkout(&widgets, "feature/later"),
                scene.checkout(&widgets, "feature/earlier"),
                started_from_the_parent("feature/b-local"),
                started_from_the_parent("feature/a-local"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 9, "feature/parent", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 7, "feature/later", "feature/parent"),
            scene.pull_request(&widgets, 5, "feature/earlier", "feature/parent"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/parent #9 onto main
    feature/earlier #5 onto feature/parent
    feature/later #7 onto feature/parent
    feature/a-local onto feature/parent
    feature/b-local onto feature/parent
"
    );
}

#[test]
fn several_worktrees_of_one_branch_are_one_row_that_holds_each_of_them() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let by_hand = scene.checkout(&widgets, "feature/one");
    let of_a_session = Checkout {
        worktree: "/work/widgets/sessions/a1b2c3d4".into(),
        project: Some(ProjectLabel::new("acme/widgets/sessions/a1b2c3d4")),
        sessions: vec![SessionId::from("a1b2c3d4")],
        started_from: Some(BranchName::new(DEFAULT_BRANCH).unwrap()),
        ..scene.checkout(&widgets, "feature/one")
    };

    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![of_a_session.clone(), by_hand.clone()],
        },
        scene.at(0),
    );

    let rows: Vec<_> = review.inbox().entries().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].change.checkouts(), [by_hand, of_a_session]);
    assert_eq!(
        rows[0].change.base(),
        Some(&BranchName::new(DEFAULT_BRANCH).unwrap())
    );
}

#[test]
fn a_pull_request_from_a_fork_is_not_attached() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&widgets, 2, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
        scene.at(0),
    );

    review.handle(
        Input::Delivered(scene.delivery(vec![same_branch_in_a_fork.clone()])),
        scene.at(0),
    );
    assert_eq!(
        review
            .inbox()
            .entries()
            .next()
            .unwrap()
            .change
            .pull_request(),
        None
    );

    review.handle(
        Input::Delivered(scene.delivery(vec![
            same_branch_in_a_fork,
            scene.pull_request(&widgets, 9, "feature/one", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:01:00Z
example.com/acme/widgets
  feature/one #9 onto main
"
    );
}

#[test]
fn of_two_pull_requests_from_one_branch_the_lowest_number_is_the_change_s() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
        scene.at(0),
    );

    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 8, "feature/one", "release"),
            scene.pull_request(&widgets, 4, "feature/one", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/one #4 onto main
"
    );
}

#[test]
fn a_cycle_is_cut_at_the_branch_that_sorts_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/a"),
                scene.checkout(&widgets, "feature/b"),
                scene.checkout(&widgets, "feature/c"),
            ],
        },
        scene.at(0),
    );

    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 2, "feature/b", "feature/a"),
            scene.pull_request(&widgets, 1, "feature/a", "feature/c"),
            scene.pull_request(&widgets, 3, "feature/c", "feature/b"),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/a #1 onto feature/c
    feature/b #2 onto feature/a
      feature/c #3 onto feature/b
"
    );
}

#[test]
fn a_worktree_that_is_gone_takes_its_row_and_what_was_stacked_on_it_becomes_a_root() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&widgets, "feature/two"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(0),
    );

    let removed = review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(1),
            checkouts: vec![scene.checkout(&widgets, "feature/two")],
        },
        scene.at(1),
    );

    assert_eq!(
        emitted(removed),
        [ReviewEvent::ChangeLeft {
            change: scene.change(&widgets, "feature/one"),
        }]
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:01:00Z
forge example.com: current at 2026-11-30T09:00:00Z
example.com/acme/widgets
  feature/two #2 onto feature/one
"
    );
}

#[test]
fn a_pull_request_that_is_opened_and_then_merged_comes_and_goes_and_its_row_stays() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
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
        [ReviewEvent::PullRequestChanged {
            change: one.clone(),
            pull_request: Some(PullRequestNumber::new(1).unwrap()),
        }]
    );

    let merged = review.handle(Input::Delivered(scene.delivery(Vec::new())), scene.at(2));
    assert_eq!(
        emitted(merged),
        [ReviewEvent::PullRequestChanged {
            change: one,
            pull_request: None,
        }]
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:02:00Z
example.com/acme/widgets
  feature/one
"
    );
}

#[test]
fn a_push_moves_the_change_and_a_delivery_that_says_the_same_tells_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
        scene.at(0),
    );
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
        scene.at(1),
    );
    assert_eq!(
        emitted(moved),
        [
            ReviewEvent::ChangeMoved {
                change: scene.change(&widgets, "feature/one"),
                head_commit: CommitId::new(NEXT_HEAD).unwrap(),
            },
            ReviewEvent::PullRequestChanged {
                change: scene.change(&widgets, "feature/one"),
                pull_request: Some(PullRequestNumber::new(1).unwrap()),
            },
        ]
    );

    let again = review.handle(Input::Delivered(scene.delivery(vec![pushed])), scene.at(2));
    assert_eq!(
        emitted(again),
        [],
        "the forge is current as of a later moment, and no change moved"
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:02:00Z
example.com/acme/widgets
  feature/one #1 onto main
"
    );
}

#[test]
fn a_forge_that_stops_answering_says_why_and_keeps_what_it_said_last() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    let delivery = scene.delivery(vec![scene.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]);
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
        scene.at(0),
    );
    review.handle(Input::Delivered(delivery.clone()), scene.at(2));

    let unreachable = Input::FeedFailed {
        host: Scene::host(),
        error: FeedError::Unreachable {
            reason: "connection refused".into(),
        },
    };
    review.handle(unreachable.clone(), scene.at(3));
    review.handle(unreachable, scene.at(4));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: old since 2026-11-30T09:03:00Z: the forge cannot be reached: connection refused
example.com/acme/widgets
  feature/one #1 onto main
"
    );

    review.handle(Input::Delivered(delivery), scene.at(5));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:05:00Z
example.com/acme/widgets
  feature/one #1 onto main
"
    );
}

#[test]
fn a_forge_that_fails_before_it_ever_answered_says_why_on_an_empty_inbox() {
    let scene = Scene::new();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));

    review.handle(
        Input::FeedFailed {
            host: Scene::host(),
            error: FeedError::NotSignedIn,
        },
        scene.at(1),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: waiting
forge example.com: old since 2026-11-30T09:01:00Z: not signed in to the forge
"
    );
}

#[test]
fn a_delivery_replaces_the_whole_of_its_forge_and_leaves_another_forge_alone() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let elsewhere = ForgeHost::of(&tools);
    let mut review = Review::new(ReviewConfig::new([Scene::host(), elsewhere.clone()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/widget"),
                scene.checkout(&gadgets, "feature/gadget"),
                scene.checkout(&tools, "feature/tool"),
            ],
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            scene.pull_request(&gadgets, 1, "feature/gadget", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );
    review.handle(
        Input::Delivered(Delivery {
            host: elsewhere,
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(1),
    );

    let replaced = review.handle(
        Input::Delivered(scene.delivery(vec![scene.pull_request(
            &widgets,
            1,
            "feature/widget",
            DEFAULT_BRANCH,
        )])),
        scene.at(2),
    );

    assert_eq!(
        emitted(replaced),
        [ReviewEvent::PullRequestChanged {
            change: scene.change(&gadgets, "feature/gadget"),
            pull_request: None,
        }]
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge elsewhere.org: current at 2026-11-30T09:01:00Z
forge example.com: current at 2026-11-30T09:02:00Z
elsewhere.org/acme/tools
  feature/tool #1 onto main
example.com/acme/gadgets
  feature/gadget
example.com/acme/widgets
  feature/widget #1 onto main
"
    );
}

#[test]
fn a_forge_delivers_its_own_repositories_and_a_host_without_a_forge_delivers_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/widget"),
                scene.checkout(&tools, "feature/tool"),
            ],
        },
        scene.at(0),
    );

    let from_no_forge = review.handle(
        Input::Delivered(Delivery {
            host: ForgeHost::of(&tools),
            pull_requests: vec![scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        scene.at(0),
    );
    assert_eq!(from_no_forge, []);

    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            scene.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH),
        ])),
        scene.at(1),
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
sessions: current at 2026-11-30T09:00:00Z
forge example.com: current at 2026-11-30T09:01:00Z
elsewhere.org/acme/tools
  feature/tool
example.com/acme/widgets
  feature/widget #1 onto main
"
    );
}

#[test]
fn feeds_work_while_someone_follows() {
    let scene = Scene::new();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, scene.at(0)),
        [Output::FeedsWork]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, scene.at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, scene.at(2)),
        [Output::FeedsRest]
    );
}

#[test]
fn a_refresh_of_a_repository_asks_its_forge_now_when_its_host_has_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![
                scene.checkout(&widgets, "feature/one"),
                scene.checkout(&tools, "feature/tool"),
            ],
        },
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
    let mut review = Review::new(ReviewConfig::new([Scene::host(), elsewhere.clone()]));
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
fn a_refresh_of_a_repository_without_a_change_is_refused_and_asks_nobody() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(ReviewConfig::new([Scene::host()]));
    review.handle(
        Input::CheckoutsChanged {
            as_of: scene.at(0),
            checkouts: vec![scene.checkout(&widgets, "feature/one")],
        },
        scene.at(0),
    );
    let id = RequestId::new(3);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh {
                repository: Some(gadgets.clone()),
            },
        },
        scene.at(1),
    );

    assert_eq!(
        outputs,
        [Output::Answer {
            id,
            answer: Answer::Refreshed(Err(RefreshError::UnknownRepository {
                repository: gadgets
            })),
        }]
    );
}
