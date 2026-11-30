//! Scenarios that hand review checkouts, states and deliveries, and compare the inbox that comes out.

mod common;

use std::collections::BTreeSet;

use common::{
    DEFAULT_BRANCH, FORGE, GADGETS, WIDGETS, at, change, checkout, commit_id, pull_request, read,
    state, widgets, worktree,
};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, CheckoutState, Delivery, FeedError, Input, LocalChangesError, Output,
    PullRequestSummary, Review, ReviewConfig, ReviewEvent, WatchedCheckout,
};

#[test]
fn a_stack_of_four_without_pull_requests_is_built_from_the_bases_git_found() {
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![
            checkout(WIDGETS, "main", DEFAULT_BRANCH),
            checkout(WIDGETS, "one", "feature/one"),
            checkout(WIDGETS, "two", "feature/two"),
            checkout(WIDGETS, "three", "feature/three"),
            checkout(WIDGETS, "four", "feature/four"),
        ]),
        at(0),
    );
    review.handle(
        read(
            "main",
            CheckoutState {
                ahead: 0,
                ..state(DEFAULT_BRANCH, 1)
            },
        ),
        at(1),
    );
    review.handle(read("one", state(DEFAULT_BRANCH, 2)), at(1));
    review.handle(read("two", state("feature/one", 3)), at(1));
    review.handle(
        read(
            "three",
            CheckoutState {
                unpushed: 1,
                ..state("feature/two", 4)
            },
        ),
        at(1),
    );
    review.handle(
        read(
            "four",
            CheckoutState {
                uncommitted: true,
                ..state("feature/three", 5)
            },
        ),
        at(1),
    );

    assert_eq!(
        review.inbox().to_string(),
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
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "three", "feature/three")]),
        at(0),
    );
    review.handle(read("three", state("feature/two", 3)), at(1));
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![
                pull_request(1, "feature/one", DEFAULT_BRANCH),
                pull_request(2, "feature/two", "feature/one"),
                pull_request(3, "feature/three", "feature/two"),
                pull_request(4, "feature/four", "feature/three"),
                pull_request(5, "feature/beside", "feature/one"),
                pull_request(6, "elsewhere", DEFAULT_BRANCH),
            ],
        }),
        at(2),
    );

    assert_eq!(
        review.inbox().to_string(),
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
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            checkout(WIDGETS, "parent", "feature/parent"),
            checkout(WIDGETS, "local", "feature/local"),
        ]),
        at(0),
    );
    review.handle(read("parent", state(DEFAULT_BRANCH, 1)), at(1));
    review.handle(read("local", state("feature/parent", 2)), at(1));
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![
                pull_request(7, "feature/later", "feature/parent"),
                pull_request(5, "feature/earlier", "feature/parent"),
            ],
        }),
        at(2),
    );

    assert_eq!(
        review.inbox().to_string(),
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
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "one", "feature/one")]),
        at(0),
    );
    review.handle(read("one", state(DEFAULT_BRANCH, 1)), at(1));
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        ..pull_request(9, "feature/one", DEFAULT_BRANCH)
    };
    let onto_mine_from_a_fork = PullRequestSummary {
        from_fork: true,
        ..pull_request(10, "feature/onto-one", "feature/one")
    };
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![same_branch_in_a_fork, onto_mine_from_a_fork],
        }),
        at(2),
    );

    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/one: mine
"
    );
}

#[test]
fn a_cycle_is_cut_at_the_branch_that_sorts_first() {
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![
            checkout(WIDGETS, "b", "feature/b"),
            checkout(WIDGETS, "a", "feature/a"),
            checkout(WIDGETS, "c", "feature/c"),
        ]),
        at(0),
    );
    review.handle(read("a", state("feature/c", 1)), at(1));
    review.handle(read("b", state("feature/a", 2)), at(1));
    review.handle(read("c", state("feature/b", 3)), at(1));

    assert_eq!(
        review.inbox().to_string(),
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
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![
            checkout(WIDGETS, "one", "feature/one"),
            checkout(WIDGETS, "two", "feature/two"),
        ]),
        at(0),
    );
    review.handle(read("one", state(DEFAULT_BRANCH, 1)), at(1));
    review.handle(read("two", state("feature/one", 2)), at(1));
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![
                pull_request(1, "feature/one", DEFAULT_BRANCH),
                pull_request(2, "feature/two", "feature/one"),
            ],
        }),
        at(2),
    );

    let merged = review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![pull_request(2, "feature/two", DEFAULT_BRANCH)],
        }),
        at(3),
    );
    assert!(merged.contains(&Output::WatchCheckouts(vec![
        WatchedCheckout {
            checkout: worktree("one"),
            base: None,
        },
        WatchedCheckout {
            checkout: worktree("two"),
            base: Some(BranchName::new(DEFAULT_BRANCH).unwrap()),
        },
    ])));
    assert!(
        merged.contains(&Output::Emit(ReviewEvent::PullRequestChanged {
            change: change(WIDGETS, "feature/one"),
            pull_request: None,
        }))
    );

    let read_after_the_merge = review.handle(
        read(
            "one",
            CheckoutState {
                ahead: 0,
                ..state(DEFAULT_BRANCH, 1)
            },
        ),
        at(4),
    );
    assert!(
        read_after_the_merge.contains(&Output::Emit(ReviewEvent::ChangeLeft {
            change: change(WIDGETS, "feature/one"),
        }))
    );
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:03:00Z
  feature/two: mine #2
"
    );
}

#[test]
fn a_forge_that_stops_answering_keeps_what_it_said_last() {
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "one", "feature/one")]),
        at(0),
    );
    assert_eq!(
        review.inbox().to_string(),
        "",
        "a checkout that git has not read yet is no change"
    );
    review.handle(read("one", state(DEFAULT_BRANCH, 1)), at(1));
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: asking
  feature/one: mine
"
    );
    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![pull_request(1, "feature/one", DEFAULT_BRANCH)],
        }),
        at(2),
    );

    let unreachable = FeedError::Unreachable {
        repository: widgets(),
        reason: "connection refused".into(),
    };
    review.handle(Input::FeedFailed(unreachable.clone()), at(3));
    review.handle(Input::FeedFailed(unreachable), at(4));
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: old since 2026-11-30T09:03:00Z: the forge of `example.com/acme/widgets` cannot be reached: connection refused
  feature/one: mine #1
"
    );

    review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![pull_request(1, "feature/one", DEFAULT_BRANCH)],
        }),
        at(5),
    );
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:05:00Z
  feature/one: mine #1
"
    );
}

#[test]
fn a_repository_that_loses_its_last_checkout_is_no_longer_watched() {
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    let gadgets: Repository = GADGETS.parse().unwrap();
    let started = review.handle(
        Input::CheckoutsChanged(vec![
            checkout(WIDGETS, "widget", "feature/widget"),
            checkout(GADGETS, "gadget", "feature/gadget"),
        ]),
        at(0),
    );
    assert!(started.contains(&Output::Watch(BTreeSet::from([widgets(), gadgets.clone()]))));
    review.handle(read("widget", state(DEFAULT_BRANCH, 1)), at(1));
    review.handle(read("gadget", state(DEFAULT_BRANCH, 2)), at(1));
    review.handle(
        Input::Delivered(Delivery {
            repository: gadgets.clone(),
            pull_requests: vec![
                pull_request(1, "feature/gadget", DEFAULT_BRANCH),
                pull_request(2, "feature/on-gadget", "feature/gadget"),
            ],
        }),
        at(2),
    );
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/gadgets: current at 2026-11-30T09:02:00Z
  feature/gadget: mine #1
    feature/on-gadget: stacked #2
example.com/acme/widgets: asking
  feature/widget: mine
"
    );

    let lost = review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "widget", "feature/widget")]),
        at(3),
    );

    assert!(lost.contains(&Output::Watch(BTreeSet::from([widgets()]))));
    assert!(lost.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: change(GADGETS, "feature/gadget"),
    })));
    assert!(lost.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: change(GADGETS, "feature/on-gadget"),
    })));
    assert_eq!(
        review.inbox().to_string(),
        "\
example.com/acme/widgets: asking
  feature/widget: mine
"
    );

    let late = review.handle(
        Input::Delivered(Delivery {
            repository: gadgets,
            pull_requests: vec![pull_request(1, "feature/gadget", DEFAULT_BRANCH)],
        }),
        at(4),
    );
    assert_eq!(
        late,
        [],
        "a delivery of a repository that is not watched changes nothing"
    );
}

#[test]
fn a_main_worktree_is_no_change_whatever_it_holds() {
    let mut review = Review::new(ReviewConfig::default());
    review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "main", DEFAULT_BRANCH)]),
        at(0),
    );
    let read = review.handle(
        read(
            "main",
            CheckoutState {
                uncommitted: true,
                ..state(DEFAULT_BRANCH, 1)
            },
        ),
        at(1),
    );

    assert_eq!(read, []);
    assert_eq!(review.inbox().to_string(), "");
}

#[test]
fn git_alone_is_enough_and_a_gone_worktree_takes_its_state_along() {
    let mut review = Review::new(ReviewConfig::default());
    let started = review.handle(
        Input::CheckoutsChanged(vec![checkout(WIDGETS, "one", "feature/one")]),
        at(0),
    );
    assert_eq!(
        started,
        [Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: worktree("one"),
            base: None,
        }])],
        "no forge is set up, so nothing is watched"
    );

    let appeared = review.handle(read("one", state(DEFAULT_BRANCH, 1)), at(1));
    assert!(
        appeared.contains(&Output::Emit(ReviewEvent::ChangeAppeared {
            change: change(WIDGETS, "feature/one"),
        }))
    );
    let moved = review.handle(read("one", state(DEFAULT_BRANCH, 2)), at(2));
    assert!(moved.contains(&Output::Emit(ReviewEvent::ChangeMoved {
        change: change(WIDGETS, "feature/one"),
        head_commit: commit_id(2),
    })));

    let unreadable = review.handle(
        Input::LocalChangesFailed(LocalChangesError::Unreadable {
            checkout: worktree("one"),
        }),
        at(3),
    );
    assert_eq!(unreadable, [], "what git said last stays");
    review.handle(
        Input::LocalChangesFailed(LocalChangesError::WorktreeGone {
            checkout: worktree("one"),
        }),
        at(4),
    );
    assert_eq!(review.inbox().to_string(), "");
}

#[test]
fn feeds_work_while_someone_follows() {
    let mut review = Review::new(ReviewConfig::new([FORGE]));

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, at(0)),
        [Output::FeedsWork]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, at(2)),
        [Output::FeedsRest]
    );
}

#[test]
fn git_compares_a_checkout_with_where_its_session_started_until_a_pull_request_says_otherwise() {
    let mut review = Review::new(ReviewConfig::new([FORGE]));
    let mut started_elsewhere = checkout(WIDGETS, "one", "feature/one");
    started_elsewhere.started_from = Some(BranchName::new("feature/zero").unwrap());
    let started = review.handle(Input::CheckoutsChanged(vec![started_elsewhere]), at(0));
    assert!(
        started.contains(&Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: worktree("one"),
            base: Some(BranchName::new("feature/zero").unwrap()),
        }]))
    );

    let delivered = review.handle(
        Input::Delivered(Delivery {
            repository: widgets(),
            pull_requests: vec![pull_request(1, "feature/one", DEFAULT_BRANCH)],
        }),
        at(1),
    );

    assert!(
        delivered.contains(&Output::WatchCheckouts(vec![WatchedCheckout {
            checkout: worktree("one"),
            base: Some(BranchName::new(DEFAULT_BRANCH).unwrap()),
        }]))
    );
}
