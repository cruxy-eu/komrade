//! Scenarios that hand review deliveries, and compare the inbox and the events that come out.

mod common;

use common::{DEFAULT_BRANCH, Forge, NEXT_HEAD, Outline};
use komrade_kernel::Repository;
use komrade_review::{
    Answer, CommitId, Concern, Delivery, FeedError, ForgeHost, Input, Output, PullRequestNumber,
    PullRequestSummary, RefreshError, Request, RequestId, Review, ReviewConfig, ReviewEvent,
};

#[test]
fn the_inbox_lists_what_i_opened_and_what_asks_for_my_review() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let gadgets = forge.gadgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let a_draft_of_mine = PullRequestSummary {
        draft: true,
        ..forge.pull_request(&widgets, 2, "feature/draft", DEFAULT_BRANCH)
    };
    let asks_my_review = PullRequestSummary {
        concern: Some(Concern::AsksMyReview),
        ..forge.pull_request(&gadgets, 7, "feature/theirs", DEFAULT_BRANCH)
    };
    let concerns_nobody = PullRequestSummary {
        concern: None,
        ..forge.pull_request(&gadgets, 8, "feature/unrelated", DEFAULT_BRANCH)
    };

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            a_draft_of_mine,
            asks_my_review,
            concerns_nobody,
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/gadgets: current at 2026-11-30T09:00:00Z
  feature/theirs: asked #7
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/one: mine #1
  feature/draft: mine #2 draft
"
    );
}

#[test]
fn a_stack_lists_what_is_below_and_stacked_on_mine_where_a_feed_brings_it() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let of_another = |number, head, base| PullRequestSummary {
        concern: None,
        ..forge.pull_request(&widgets, number, head, base)
    };

    review.handle(
        Input::Delivered(forge.delivery(vec![
            of_another(1, "feature/one", DEFAULT_BRANCH),
            of_another(2, "feature/two", "feature/one"),
            forge.pull_request(&widgets, 3, "feature/three", "feature/two"),
            of_another(4, "feature/four", "feature/three"),
            of_another(5, "feature/beside", "feature/one"),
            of_another(6, "elsewhere", DEFAULT_BRANCH),
        ])),
        forge.at(2),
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
fn a_pull_request_that_asks_for_my_review_keeps_that_reason_in_a_stack_of_mine() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let asks_my_review = |number, head, base| PullRequestSummary {
        concern: Some(Concern::AsksMyReview),
        ..forge.pull_request(&widgets, number, head, base)
    };

    review.handle(
        Input::Delivered(forge.delivery(vec![
            asks_my_review(1, "feature/below", DEFAULT_BRANCH),
            forge.pull_request(&widgets, 2, "feature/mine", "feature/below"),
            asks_my_review(3, "feature/above", "feature/mine"),
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/below: asked #1
    feature/mine: mine #2
      feature/above: asked #3
"
    );
}

#[test]
fn two_children_on_one_parent_are_listed_by_number() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 9, "feature/parent", DEFAULT_BRANCH),
            forge.pull_request(&widgets, 7, "feature/later", "feature/parent"),
            forge.pull_request(&widgets, 5, "feature/earlier", "feature/parent"),
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/parent: mine #9
    feature/earlier: mine #5
    feature/later: mine #7
"
    );
}

#[test]
fn a_pull_request_from_a_fork_is_no_change_and_no_parent() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        concern: Some(Concern::AsksMyReview),
        ..forge.pull_request(&widgets, 2, "feature/one", DEFAULT_BRANCH)
    };
    let onto_mine_from_a_fork = PullRequestSummary {
        from_fork: true,
        concern: Some(Concern::AsksMyReview),
        ..forge.pull_request(&widgets, 3, "feature/onto-one", "feature/one")
    };

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 9, "feature/one", DEFAULT_BRANCH),
            same_branch_in_a_fork,
            onto_mine_from_a_fork,
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/one: mine #9
"
    );
}

#[test]
fn of_two_pull_requests_from_one_branch_the_lowest_number_is_the_change_s() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 8, "feature/one", "release"),
            forge.pull_request(&widgets, 4, "feature/one", DEFAULT_BRANCH),
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/one: mine #4
"
    );
}

#[test]
fn a_cycle_is_cut_at_the_branch_that_sorts_first() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 2, "feature/b", "feature/a"),
            forge.pull_request(&widgets, 1, "feature/a", "feature/c"),
            forge.pull_request(&widgets, 3, "feature/c", "feature/b"),
        ])),
        forge.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:00:00Z
  feature/a: mine #1
    feature/b: mine #2
      feature/c: mine #3
"
    );
}

#[test]
fn a_pull_request_that_merges_leaves_and_its_child_becomes_a_root() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let appeared = review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            forge.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        forge.at(0),
    );
    assert!(
        appeared.contains(&Output::Emit(ReviewEvent::ChangeAppeared {
            change: forge.change(&widgets, "feature/two"),
        }))
    );

    let merged = review.handle(
        Input::Delivered(forge.delivery(vec![forge.pull_request(
            &widgets,
            2,
            "feature/two",
            DEFAULT_BRANCH,
        )])),
        forge.at(1),
    );

    assert!(merged.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: forge.change(&widgets, "feature/one"),
    })));
    assert!(
        merged.contains(&Output::Emit(ReviewEvent::PullRequestChanged {
            change: forge.change(&widgets, "feature/two"),
            pull_request: PullRequestNumber::new(2).unwrap(),
        }))
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:01:00Z
  feature/two: mine #2
"
    );
}

#[test]
fn a_push_moves_the_change_and_a_delivery_that_says_the_same_tells_nothing() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        ..forge.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::Delivered(forge.delivery(vec![forge.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        forge.at(0),
    );

    let moved = review.handle(
        Input::Delivered(forge.delivery(vec![pushed.clone()])),
        forge.at(1),
    );
    let events = |outputs: Vec<Output>| -> Vec<ReviewEvent> {
        outputs
            .into_iter()
            .filter_map(|output| match output {
                Output::Emit(event) => Some(event),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        events(moved),
        [
            ReviewEvent::ChangeMoved {
                change: forge.change(&widgets, "feature/one"),
                head_commit: CommitId::new(NEXT_HEAD).unwrap(),
            },
            ReviewEvent::PullRequestChanged {
                change: forge.change(&widgets, "feature/one"),
                pull_request: PullRequestNumber::new(1).unwrap(),
            },
        ]
    );

    let again = review.handle(Input::Delivered(forge.delivery(vec![pushed])), forge.at(2));
    assert_eq!(
        events(again),
        [],
        "the forge is current as of a later moment, and no change moved"
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/one: mine #1
"
    );
}

#[test]
fn a_forge_that_stops_answering_keeps_what_it_said_last() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    let delivery = forge.delivery(vec![forge.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]);
    review.handle(Input::Delivered(delivery.clone()), forge.at(2));

    let unreachable = Input::FeedFailed {
        host: Forge::host(),
        error: FeedError::Unreachable {
            reason: "connection refused".into(),
        },
    };
    review.handle(unreachable.clone(), forge.at(3));
    review.handle(unreachable, forge.at(4));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: old since 2026-11-30T09:03:00Z: the forge cannot be reached: connection refused
  feature/one: mine #1
"
    );

    review.handle(Input::Delivered(delivery), forge.at(5));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:05:00Z
  feature/one: mine #1
"
    );
}

#[test]
fn a_delivery_replaces_the_whole_of_its_forge_and_leaves_another_forge_alone() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let gadgets = forge.gadgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let elsewhere = ForgeHost::of(&tools);
    let mut review = Review::new(ReviewConfig::new([Forge::host(), elsewhere.clone()]));
    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            forge.pull_request(&gadgets, 1, "feature/gadget", DEFAULT_BRANCH),
        ])),
        forge.at(0),
    );
    review.handle(
        Input::Delivered(Delivery {
            host: elsewhere,
            pull_requests: vec![forge.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        forge.at(1),
    );

    let replaced = review.handle(
        Input::Delivered(forge.delivery(vec![forge.pull_request(
            &widgets,
            1,
            "feature/widget",
            DEFAULT_BRANCH,
        )])),
        forge.at(2),
    );

    assert!(replaced.contains(&Output::Emit(ReviewEvent::ChangeLeft {
        change: forge.change(&gadgets, "feature/gadget"),
    })));
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
elsewhere.org/acme/tools: current at 2026-11-30T09:01:00Z
  feature/tool: mine #1
example.com/acme/widgets: current at 2026-11-30T09:02:00Z
  feature/widget: mine #1
"
    );
}

#[test]
fn a_forge_delivers_its_own_repositories_and_a_host_without_a_forge_delivers_nothing() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));

    let from_no_forge = review.handle(
        Input::Delivered(Delivery {
            host: ForgeHost::of(&tools),
            pull_requests: vec![forge.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH)],
        }),
        forge.at(0),
    );
    assert_eq!(from_no_forge, []);

    review.handle(
        Input::Delivered(forge.delivery(vec![
            forge.pull_request(&widgets, 1, "feature/widget", DEFAULT_BRANCH),
            forge.pull_request(&tools, 1, "feature/tool", DEFAULT_BRANCH),
        ])),
        forge.at(1),
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
example.com/acme/widgets: current at 2026-11-30T09:01:00Z
  feature/widget: mine #1
"
    );
}

#[test]
fn feeds_work_while_someone_follows() {
    let forge = Forge::new();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));

    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 1 }, forge.at(0)),
        [Output::FeedsWork]
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 2 }, forge.at(1)),
        []
    );
    assert_eq!(
        review.handle(Input::FollowersChanged { followers: 0 }, forge.at(2)),
        [Output::FeedsRest]
    );
}

#[test]
fn a_refresh_of_a_repository_asks_its_forge_now() {
    let forge = Forge::new();
    let widgets = forge.widgets();
    let elsewhere = ForgeHost::new("elsewhere.org").unwrap();
    let mut review = Review::new(ReviewConfig::new([Forge::host(), elsewhere]));
    review.handle(
        Input::Delivered(forge.delivery(vec![forge.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        forge.at(0),
    );
    let id = RequestId::new(7);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh {
                repository: Some(widgets),
            },
        },
        forge.at(1),
    );

    assert_eq!(
        outputs,
        [
            Output::AskNow {
                host: Forge::host()
            },
            Output::Answer {
                id,
                answer: Answer::Refreshed(Ok(())),
            },
        ]
    );
}

#[test]
fn a_refresh_of_everything_asks_every_forge_also_before_one_answered() {
    let forge = Forge::new();
    let elsewhere = ForgeHost::new("elsewhere.org").unwrap();
    let mut review = Review::new(ReviewConfig::new([Forge::host(), elsewhere.clone()]));
    let id = RequestId::new(1);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh { repository: None },
        },
        forge.at(0),
    );

    assert_eq!(
        outputs,
        [
            Output::AskNow { host: elsewhere },
            Output::AskNow {
                host: Forge::host()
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
    let forge = Forge::new();
    let widgets = forge.widgets();
    let gadgets = forge.gadgets();
    let mut review = Review::new(ReviewConfig::new([Forge::host()]));
    review.handle(
        Input::Delivered(forge.delivery(vec![forge.pull_request(
            &widgets,
            1,
            "feature/one",
            DEFAULT_BRANCH,
        )])),
        forge.at(0),
    );
    let id = RequestId::new(3);

    let outputs = review.handle(
        Input::Requested {
            id,
            request: Request::Refresh {
                repository: Some(gadgets.clone()),
            },
        },
        forge.at(1),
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
