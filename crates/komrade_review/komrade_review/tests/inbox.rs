//! Scenarios that hand review checkouts, states and deliveries, and compare the inbox that comes out.

mod common;

use std::collections::BTreeSet;

use common::{DEFAULT_BRANCH, Fleet, NEXT_HEAD, Outline};
use komrade_kernel::Repository;
use komrade_review::{
    Answer, BranchName, Checkout, CheckoutState, CommitId, Delivery, FeedError, Input,
    LocalChangesError, Output, PullRequestSummary, RefreshError, Request, RequestId, Review,
    ReviewConfig, ReviewEvent, WatchedCheckout,
};

#[test]
fn a_stack_of_four_without_pull_requests_is_built_from_the_bases_git_found() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "main", DEFAULT_BRANCH),
            fleet.checkout(&widgets, "one", "feature/one"),
            fleet.checkout(&widgets, "two", "feature/two"),
            fleet.checkout(&widgets, "three", "feature/three"),
            fleet.checkout(&widgets, "four", "feature/four"),
        ]),
        fleet.at(0),
    );
    let nothing_ahead = CheckoutState {
        ahead: 0,
        ..fleet.ahead_of(DEFAULT_BRANCH)
    };
    review.handle(fleet.read("main", nothing_ahead), fleet.at(1));
    review.handle(
        fleet.read("one", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    review.handle(
        fleet.read("two", fleet.ahead_of("feature/one")),
        fleet.at(1),
    );
    let unpushed = CheckoutState {
        unpushed: 1,
        ..fleet.ahead_of("feature/two")
    };
    review.handle(fleet.read("three", unpushed), fleet.at(1));
    let uncommitted = CheckoutState {
        uncommitted: true,
        ..fleet.ahead_of("feature/three")
    };
    review.handle(fleet.read("four", uncommitted), fleet.at(1));

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: no forge
  feature/one: mine
    feature/two: mine
      feature/three: mine ↑1
        feature/four: mine ✎
"
    );
}

#[test]
fn a_stack_of_four_with_pull_requests_lists_what_is_below_and_stacked_on_mine() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "three", "feature/three")]),
        fleet.at(0),
    );
    review.handle(
        fleet.read("three", fleet.ahead_of("feature/two")),
        fleet.at(1),
    );
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![
                fleet.pull_request(1, "feature/one", DEFAULT_BRANCH),
                fleet.pull_request(2, "feature/two", "feature/one"),
                fleet.pull_request(3, "feature/three", "feature/two"),
                fleet.pull_request(4, "feature/four", "feature/three"),
                fleet.pull_request(5, "feature/beside", "feature/one"),
                fleet.pull_request(6, "elsewhere", DEFAULT_BRANCH),
            ],
        }),
        fleet.at(2),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/one: below #1
    feature/two: below #2
      feature/three: mine #3
        feature/four: stacked #4
"
    );
}

#[test]
fn two_children_on_one_parent_are_listed_by_number_then_by_branch() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "parent", "feature/parent"),
            fleet.checkout(&widgets, "local", "feature/local"),
        ]),
        fleet.at(0),
    );
    review.handle(
        fleet.read("parent", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    review.handle(
        fleet.read("local", fleet.ahead_of("feature/parent")),
        fleet.at(1),
    );
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![
                fleet.pull_request(7, "feature/later", "feature/parent"),
                fleet.pull_request(5, "feature/earlier", "feature/parent"),
            ],
        }),
        fleet.at(2),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/parent: mine
    feature/earlier: stacked #5
    feature/later: stacked #7
    feature/local: mine
"
    );
}

#[test]
fn a_pull_request_from_a_fork_joins_no_change_and_is_no_parent() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "one", "feature/one")]),
        fleet.at(0),
    );
    review.handle(
        fleet.read("one", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        ..fleet.pull_request(9, "feature/one", DEFAULT_BRANCH)
    };
    let onto_mine_from_a_fork = PullRequestSummary {
        from_fork: true,
        ..fleet.pull_request(10, "feature/onto-one", "feature/one")
    };
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![same_branch_in_a_fork, onto_mine_from_a_fork],
        }),
        fleet.at(2),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/one: mine
"
    );
}

#[test]
fn a_cycle_is_cut_at_the_branch_that_sorts_first() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "b", "feature/b"),
            fleet.checkout(&widgets, "a", "feature/a"),
            fleet.checkout(&widgets, "c", "feature/c"),
        ]),
        fleet.at(0),
    );
    review.handle(fleet.read("a", fleet.ahead_of("feature/c")), fleet.at(1));
    review.handle(fleet.read("b", fleet.ahead_of("feature/a")), fleet.at(1));
    review.handle(fleet.read("c", fleet.ahead_of("feature/b")), fleet.at(1));

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: no forge
  feature/a: mine
    feature/b: mine
      feature/c: mine
"
    );
}

#[test]
fn a_pull_request_that_merges_leaves_and_its_child_becomes_a_root() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "one", "feature/one"),
            fleet.checkout(&widgets, "two", "feature/two"),
        ]),
        fleet.at(0),
    );
    review.handle(
        fleet.read("one", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    review.handle(
        fleet.read("two", fleet.ahead_of("feature/one")),
        fleet.at(1),
    );
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![
                fleet.pull_request(1, "feature/one", DEFAULT_BRANCH),
                fleet.pull_request(2, "feature/two", "feature/one"),
            ],
        }),
        fleet.at(2),
    );

    let merged = review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![fleet.pull_request(2, "feature/two", DEFAULT_BRANCH)],
        }),
        fleet.at(3),
    );
    assert!(merged.contains(&Output::WatchCheckouts(vec![
        WatchedCheckout {
            checkout: fleet.worktree("one"),
            base: None,
        },
        WatchedCheckout {
            checkout: fleet.worktree("two"),
            base: Some(BranchName::new(DEFAULT_BRANCH).unwrap()),
        },
    ])));
    assert!(
        merged.contains(&Output::Emit(ReviewEvent::PullRequestChanged {
            change: fleet.change(&widgets, "feature/one"),
            pull_request: None,
        }))
    );

    let merged_into_its_base = CheckoutState {
        ahead: 0,
        ..fleet.ahead_of(DEFAULT_BRANCH)
    };
    let read_after_the_merge = review.handle(fleet.read("one", merged_into_its_base), fleet.at(4));
    assert!(
        read_after_the_merge.contains(&Output::Emit(ReviewEvent::ChangeLeft {
            change: fleet.change(&widgets, "feature/one"),
        }))
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:03:00Z
  feature/two: mine #2
"
    );
}

#[test]
fn a_forge_that_stops_answering_keeps_what_it_said_last() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "one", "feature/one")]),
        fleet.at(0),
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "",
        "a checkout that git has not read yet is no change"
    );
    review.handle(
        fleet.read("one", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: asking
  feature/one: mine
"
    );
    let delivery = Delivery {
        repository: widgets.clone(),
        pull_requests: vec![fleet.pull_request(1, "feature/one", DEFAULT_BRANCH)],
    };
    review.handle(Input::Delivered(delivery.clone()), fleet.at(2));

    let unreachable = FeedError::Unreachable {
        repository: widgets.clone(),
        reason: "connection refused".into(),
    };
    review.handle(Input::FeedFailed(unreachable.clone()), fleet.at(3));
    review.handle(Input::FeedFailed(unreachable), fleet.at(4));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: old since 2026-11-30T09:03:00Z: the forge of `example.com/acme/widgets` cannot be reached: connection refused
  feature/one: mine #1
"
    );

    review.handle(Input::Delivered(delivery), fleet.at(5));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:05:00Z
  feature/one: mine #1
"
    );
}

#[test]
fn a_repository_that_loses_its_last_checkout_is_no_longer_watched() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let gadgets = fleet.gadgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    let started = review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "widget", "feature/widget"),
            fleet.checkout(&gadgets, "gadget", "feature/gadget"),
        ]),
        fleet.at(0),
    );
    assert!(started.contains(&Output::Watch(BTreeSet::from([
        widgets.clone(),
        gadgets.clone()
    ]))));
    review.handle(
        fleet.read("widget", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    review.handle(
        fleet.read("gadget", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    let delivery = Delivery {
        repository: gadgets.clone(),
        pull_requests: vec![
            fleet.pull_request(1, "feature/gadget", DEFAULT_BRANCH),
            fleet.pull_request(2, "feature/on-gadget", "feature/gadget"),
        ],
    };
    review.handle(Input::Delivered(delivery.clone()), fleet.at(2));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/gadgets: current at 2026-11-30T09:02:00Z
  feature/gadget: mine #1
    feature/on-gadget: stacked #2
example.com/acme/widgets: asking
  feature/widget: mine
"
    );

    let lost = review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "widget", "feature/widget")]),
        fleet.at(3),
    );

    assert!(lost.contains(&Output::Watch(BTreeSet::from([widgets.clone()]))));
    assert!(lost.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: fleet.change(&gadgets, "feature/gadget"),
    })));
    assert!(lost.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: fleet.change(&gadgets, "feature/on-gadget"),
    })));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: asking
  feature/widget: mine
"
    );
    assert_eq!(
        review.handle(Input::Delivered(delivery), fleet.at(4)),
        [],
        "a delivery of a repository that is not watched changes nothing"
    );
}

#[test]
fn a_main_worktree_is_no_change_whatever_it_holds() {
    let fleet = Fleet::new();
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(
            &fleet.widgets(),
            "main",
            DEFAULT_BRANCH,
        )]),
        fleet.at(0),
    );
    let uncommitted = CheckoutState {
        uncommitted: true,
        ..fleet.ahead_of(DEFAULT_BRANCH)
    };

    assert_eq!(
        review.handle(fleet.read("main", uncommitted), fleet.at(1)),
        []
    );
    assert_eq!(Outline(review.inbox()).to_string(), "");
}

#[test]
fn git_alone_is_enough_and_a_gone_worktree_takes_its_state_along() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::default());
    let started = review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "one", "feature/one")]),
        fleet.at(0),
    );
    assert_eq!(
        started,
        [Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: fleet.worktree("one"),
            base: None,
        }])],
        "no forge is set up, so nothing is watched"
    );

    let appeared = review.handle(
        fleet.read("one", fleet.ahead_of(DEFAULT_BRANCH)),
        fleet.at(1),
    );
    assert!(
        appeared.contains(&Output::Emit(ReviewEvent::ChangeAppeared {
            change: fleet.change(&widgets, "feature/one"),
        }))
    );
    let next_head = CommitId::new(NEXT_HEAD).unwrap();
    let moved_on = CheckoutState {
        head_commit: next_head.clone(),
        ..fleet.ahead_of(DEFAULT_BRANCH)
    };
    let moved = review.handle(fleet.read("one", moved_on), fleet.at(2));
    assert!(moved.contains(&Output::Emit(ReviewEvent::ChangeMoved {
        change: fleet.change(&widgets, "feature/one"),
        head_commit: next_head,
    })));

    let unreadable = review.handle(
        Input::LocalChangesFailed(LocalChangesError::Unreadable {
            checkout: fleet.worktree("one"),
        }),
        fleet.at(3),
    );
    assert_eq!(unreadable, [], "what git said last stays");
    review.handle(
        Input::LocalChangesFailed(LocalChangesError::WorktreeGone {
            checkout: fleet.worktree("one"),
        }),
        fleet.at(4),
    );
    assert_eq!(Outline(review.inbox()).to_string(), "");
}

#[test]
fn feeds_work_while_someone_follows() {
    let fleet = Fleet::new();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, fleet.at(0)),
        [Output::FeedsWork]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, fleet.at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, fleet.at(2)),
        [Output::FeedsRest]
    );
}

#[test]
fn git_compares_a_checkout_with_where_its_session_started_until_a_pull_request_says_otherwise() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    let started_from = BranchName::new("feature/zero").unwrap();
    let started_elsewhere = Checkout {
        started_from: Some(started_from.clone()),
        ..fleet.checkout(&widgets, "one", "feature/one")
    };
    let started = review.handle(
        Input::CheckoutsChanged(vec![started_elsewhere]),
        fleet.at(0),
    );
    assert!(
        started.contains(&Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: fleet.worktree("one"),
            base: Some(started_from),
        }]))
    );

    let delivered = review.handle(
        Input::Delivered(Delivery {
            repository: widgets.clone(),
            pull_requests: vec![fleet.pull_request(1, "feature/one", DEFAULT_BRANCH)],
        }),
        fleet.at(1),
    );

    assert!(
        delivered.contains(&Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: fleet.worktree("one"),
            base: Some(BranchName::new(DEFAULT_BRANCH).unwrap()),
        }]))
    );
}

#[test]
fn a_refresh_looks_at_every_checkout_again_and_asks_the_forge_of_the_repository_now() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let gadgets = fleet.gadgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "one", "feature/one"),
            fleet.checkout(&gadgets, "two", "feature/two"),
        ]),
        fleet.at(0),
    );
    let id = RequestId::new(7);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh {
                repository: Some(widgets.clone()),
            },
        },
        fleet.at(1),
    );

    assert_eq!(
        outputs,
        vec![
            Output::WatchCheckouts(vec![
                WatchedCheckout {
                    checkout: fleet.worktree("one"),
                    base: None,
                },
                WatchedCheckout {
                    checkout: fleet.worktree("two"),
                    base: None,
                },
            ]),
            Output::AskNow(widgets),
            Output::Answer {
                id,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
}

#[test]
fn a_refresh_of_every_repository_asks_every_watched_one_and_none_without_a_forge() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let elsewhere: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            fleet.checkout(&widgets, "one", "feature/one"),
            fleet.checkout(&elsewhere, "two", "feature/two"),
        ]),
        fleet.at(0),
    );

    let outputs = review.handle(
        Input::Requested {
            id: RequestId::new(1),
            request: Request::Refresh { repository: None },
        },
        fleet.at(1),
    );

    let asked: Vec<&Output> = outputs
        .iter()
        .filter(|output| matches!(output, Output::AskNow(_)))
        .collect();
    assert_eq!(asked, vec![&Output::AskNow(widgets)]);
}

#[test]
fn a_refresh_of_a_repository_that_no_checkout_names_is_refused_and_does_nothing() {
    let fleet = Fleet::new();
    let widgets = fleet.widgets();
    let gadgets = fleet.gadgets();
    let mut review = Review::new(ReviewConfig::new([Fleet::FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![fleet.checkout(&widgets, "one", "feature/one")]),
        fleet.at(0),
    );
    let id = RequestId::new(3);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh {
                repository: Some(gadgets.clone()),
            },
        },
        fleet.at(1),
    );

    assert_eq!(
        outputs,
        vec![Output::Answer {
            id,
            answer: Answer::Refreshed(Err(RefreshError::UnknownRepository {
                repository: gadgets
            })),
        }]
    );
}
