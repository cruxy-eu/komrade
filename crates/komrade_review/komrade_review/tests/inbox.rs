//! Scenarios that hand review the rows of a source and the deliveries of forges,
//! and compare the inbox and the events that come out.

mod common;

use common::{DEFAULT_BRANCH, NEXT_HEAD, Outline, Scene};
use komrade_kernel::{Repository, SessionId};
use komrade_review::{
    Answer, Attachment, BranchName, CommitId, Concern, Delivery, FeedError, ForgeHost, ForgeStack,
    GroupId, Input, Output, PullRequestNumber, PullRequestSummary, RefreshError, Request,
    RequestId, Review, ReviewConfig, ReviewEvent, RowId, SourceId, StatedGroup, StatedRow,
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
    let review = Review::new(Scene::config());

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: waiting
Example: waiting
"
    );
}

#[test]
fn a_row_needs_a_name_and_a_title_and_nothing_else() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let in_a_group = StatedRow {
        group: Some(StatedGroup {
            id: GroupId::new("notes"),
            title: Some("Notes".to_owned()),
        }),
        badges: vec!["new".to_owned()],
        ..StatedRow::new(RowId::new("note:2"), "call the plumber")
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![StatedRow::new(RowId::new("note:1"), "read me"), in_a_group],
            ),
        },
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: waiting
no title ()
  read me
Notes (notes)
  call the plumber [new]
"
    );
}

#[test]
fn a_row_that_names_a_branch_gets_its_pull_request_and_a_pull_request_makes_no_row_of_a_group() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(Scene::config());
    let asks_my_review = PullRequestSummary {
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&gadgets, 7, "feature/theirs", DEFAULT_BRANCH)
    };
    let a_draft = PullRequestSummary {
        draft: true,
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, DEFAULT_BRANCH),
                    scene.worktree(&widgets, "feature/one"),
                ],
            ),
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![
            a_draft,
            scene.pull_request(&widgets, 2, "feature/elsewhere", DEFAULT_BRANCH),
            asks_my_review,
        ])),
        scene.at(1),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/widgets (project:widgets)
  main | worktree /work/widgets/main | branch main
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 draft
"
    );
}

#[test]
fn a_pull_request_is_attached_to_its_row_whichever_of_the_two_is_said_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let stated = Input::RowsStated {
        source: Scene::sessions(),
        stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
    };
    let delivered = Input::Delivered(scene.delivery(vec![scene.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]));

    let mut row_first = Review::new(Scene::config());
    row_first.handle(stated.clone(), scene.at(1));
    row_first.handle(delivered.clone(), scene.at(1));
    let mut pull_request_first = Review::new(Scene::config());
    pull_request_first.handle(delivered, scene.at(1));
    assert_eq!(pull_request_first.inbox().groups, []);
    pull_request_first.handle(stated, scene.at(1));

    assert_eq!(row_first.inbox(), pull_request_first.inbox());
    assert_eq!(
        Outline(row_first.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
"
    );
}

#[test]
fn the_same_rows_twice_change_nothing_and_an_older_set_is_left_out() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    let stated = Input::RowsStated {
        source: Scene::sessions(),
        stated: scene.rows(5, vec![scene.worktree(&widgets, "feature/one")]),
    };

    let first = review.handle(stated.clone(), scene.at(5));
    assert_eq!(
        emitted(first),
        [ReviewEvent::ChangeAppeared {
            change: one.clone()
        }]
    );
    assert_eq!(review.handle(stated, scene.at(6)), []);

    let older = Input::RowsStated {
        source: Scene::sessions(),
        stated: scene.rows(4, Vec::new()),
    };
    assert_eq!(review.handle(older, scene.at(7)), []);

    let newer = Input::RowsStated {
        source: Scene::sessions(),
        stated: scene.rows(8, Vec::new()),
    };
    assert_eq!(
        emitted(review.handle(newer, scene.at(9))),
        [ReviewEvent::ChangeLeft { change: one }]
    );
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:08:00Z
Example: waiting
"
    );
}

#[test]
fn each_source_states_its_own_rows_and_one_that_review_does_not_have_states_none() {
    let scene = Scene::new();
    let notes = SourceId::new("notes");
    let mut review = Review::new(ReviewConfig::new(
        [
            (Scene::sessions(), "Sessions".to_owned()),
            (notes.clone(), "Notes".to_owned()),
        ],
        [],
    ));
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![StatedRow::new(RowId::new("session:1"), "a session")],
            ),
        },
        scene.at(0),
    );
    review.handle(
        Input::RowsStated {
            source: notes.clone(),
            stated: scene.rows(1, vec![StatedRow::new(RowId::new("note:1"), "a note")]),
        },
        scene.at(1),
    );

    let from_nobody = review.handle(
        Input::RowsStated {
            source: SourceId::new("nobody"),
            stated: scene.rows(2, vec![StatedRow::new(RowId::new("stray"), "a stray")]),
        },
        scene.at(2),
    );
    review.handle(
        Input::RowsStated {
            source: notes,
            stated: scene.rows(3, Vec::new()),
        },
        scene.at(3),
    );

    assert_eq!(from_nobody, []);
    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Notes: current at 2026-11-30T09:03:00Z
Sessions: current at 2026-11-30T09:00:00Z
no title ()
  a session
"
    );
}

#[test]
fn the_stack_of_a_row_s_branch_hangs_under_it_also_where_no_row_names_a_branch_of_it() {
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
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
            scene.pull_request(&widgets, 3, "feature/three", "feature/two"),
            scene.pull_request(&widgets, 4, "feature/four", "feature/three"),
            scene.pull_request(&widgets, 5, "feature/beside", "feature/two"),
            scene.pull_request(&widgets, 6, "feature/elsewhere", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/two | worktree /work/widgets/feature/two | branch feature/two onto feature/one | pr #2 | stack 2/5
    change 1 | branch feature/one onto main | pr #1 | stack 1/5
    change 3 | branch feature/three onto feature/two | pr #3 | stack 3/5
      change 4 | branch feature/four onto feature/three | pr #4 | stack 4/5
    change 5 | branch feature/beside onto feature/two | pr #5 | stack 5/5
"
    );
}

#[test]
fn a_row_under_another_is_listed_under_the_branch_of_the_stack_that_it_names() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let of_a_session = StatedRow {
        attachments: [
            vec![Attachment::Session {
                id: SessionId::from("a1b2c3d4"),
            }],
            scene.worktree(&widgets, "feature/one").attachments,
        ]
        .concat(),
        ..scene.worktree(&widgets, "feature/one")
    };
    let started_by_it = StatedRow {
        parent: Some(of_a_session.id.clone()),
        attachments: vec![Attachment::Branch {
            change: scene.change(&widgets, "feature/two"),
            base: Some(BranchName::new("feature/one").unwrap()),
        }],
        ..StatedRow::new(RowId::new("worktree:agent"), "an agent")
    };
    let a_note = StatedRow {
        parent: Some(of_a_session.id.clone()),
        ..StatedRow::new(RowId::new("note:1"), "a note")
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![a_note, started_by_it, of_a_session]),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | session a1b2c3d4 | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 | stack 1/2
    feature/two | branch feature/two onto feature/one | stack 2/2
      an agent | branch feature/two onto feature/one | stack 2/2
    a note
"
    );
}

#[test]
fn the_place_in_a_stack_is_the_forge_s_where_the_forge_keeps_the_stack() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let kept = |position| {
        Some(ForgeStack {
            id: "stack-7".to_owned(),
            position,
            size: 3,
        })
    };
    let first_of_three = PullRequestSummary {
        stack: kept(1),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    let second_of_three = PullRequestSummary {
        stack: kept(2),
        ..scene.pull_request(&widgets, 2, "feature/two", "feature/one")
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        },
        scene.at(0),
    );
    review.handle(
        Input::Delivered(scene.delivery(vec![first_of_three, second_of_three])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 | stack 1/3 of stack-7
    change 2 | branch feature/two onto feature/one | pr #2 | stack 2/3 of stack-7
",
        "the third of the stack concerns nobody here, and the forge still counts it"
    );
}

#[test]
fn a_branch_that_is_in_no_stack_has_no_place_in_one() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, DEFAULT_BRANCH),
                    scene.worktree(&widgets, "feature/one"),
                ],
            ),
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

    let places = review
        .inbox()
        .rows()
        .flat_map(|row| &row.attachments)
        .filter(|attachment| matches!(attachment, Attachment::Stack(_)))
        .count();
    assert_eq!(places, 0);
}

#[test]
fn nothing_is_stacked_on_a_branch_whose_base_is_not_known() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let mut started_from_scratch = scene.worktree(&widgets, "feature/on-scratch");
    started_from_scratch.attachments[1] = Attachment::Branch {
        change: scene.change(&widgets, "feature/on-scratch"),
        base: Some(BranchName::new("scratch").unwrap()),
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, DEFAULT_BRANCH),
                    scene.worktree(&widgets, "feature/one"),
                    scene.worktree(&widgets, "scratch"),
                    started_from_scratch,
                ],
            ),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  main | worktree /work/widgets/main | branch main
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
  scratch | worktree /work/widgets/scratch | branch scratch
  feature/on-scratch | worktree /work/widgets/feature/on-scratch | branch feature/on-scratch onto scratch
"
    );
}

#[test]
fn a_row_whose_parent_nobody_states_or_leads_back_to_it_is_listed_in_its_group() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());
    let under = |id: &str, parent: &str| StatedRow {
        parent: Some(RowId::new(parent)),
        ..StatedRow::new(RowId::new(id), id)
    };

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    under("one", "two"),
                    under("two", "one"),
                    under("orphan", "nobody"),
                    under("child", "orphan"),
                ],
            ),
        },
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: waiting
no title ()
  one
  two
  orphan
    child
"
    );
}

#[test]
fn of_two_rows_with_one_name_the_one_stated_first_is_the_row() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    StatedRow::new(RowId::new("note:1"), "the first"),
                    StatedRow::new(RowId::new("note:1"), "the second"),
                ],
            ),
        },
        scene.at(0),
    );

    let titles: Vec<&str> = review
        .inbox()
        .rows()
        .map(|row| row.title.as_str())
        .collect();
    assert_eq!(titles, ["the first"]);
}

#[test]
fn a_pull_request_from_a_fork_is_not_attached_and_of_two_from_one_branch_the_lowest_number_is() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let same_branch_in_a_fork = PullRequestSummary {
        from_fork: true,
        concern: Some(Concern::AsksMyReview),
        ..scene.pull_request(&widgets, 2, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
        },
        scene.at(0),
    );

    review.handle(
        Input::Delivered(scene.delivery(vec![
            same_branch_in_a_fork,
            scene.pull_request(&widgets, 8, "feature/one", "release"),
            scene.pull_request(&widgets, 4, "feature/one", DEFAULT_BRANCH),
        ])),
        scene.at(0),
    );

    assert_eq!(
        Outline(review.inbox()).to_string(),
        "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #4
"
    );
}

#[test]
fn a_cycle_of_branches_is_cut_at_the_one_that_sorts_first() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/a")]),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/a | worktree /work/widgets/feature/a | branch feature/a onto feature/c | pr #1 | stack 1/3
    change 2 | branch feature/b onto feature/a | pr #2 | stack 2/3
      change 3 | branch feature/c onto feature/b | pr #3 | stack 3/3
"
    );
}

#[test]
fn a_row_that_is_gone_takes_its_change_and_its_branch_stays_in_the_stack_of_another() {
    let scene = Scene::new();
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
    review.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(0),
    );

    let removed = review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(1, vec![scene.worktree(&widgets, "feature/two")]),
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
Sessions: current at 2026-11-30T09:01:00Z
Example: current at 2026-11-30T09:00:00Z
acme/widgets (project:widgets)
  feature/two | worktree /work/widgets/feature/two | branch feature/two onto feature/one | pr #2 | stack 2/2
    change 1 | branch feature/one onto main | pr #1 | stack 1/2
"
    );
}

#[test]
fn a_pull_request_that_is_opened_and_then_merged_comes_and_goes_and_its_row_stays() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let one = scene.change(&widgets, "feature/one");
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:02:00Z
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one
"
    );
}

#[test]
fn a_push_moves_the_change_and_a_delivery_that_says_the_same_tells_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let pushed = PullRequestSummary {
        head_commit: CommitId::new(NEXT_HEAD).unwrap(),
        ..scene.pull_request(&widgets, 1, "feature/one", DEFAULT_BRANCH)
    };
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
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
}

#[test]
fn a_forge_that_stops_answering_says_why_and_keeps_what_it_said_last() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut review = Review::new(Scene::config());
    let delivery = scene.delivery(vec![scene.pull_request(
        &widgets,
        1,
        "feature/one",
        DEFAULT_BRANCH,
    )]);
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: old since 2026-11-30T09:03:00Z: the forge cannot be reached: connection refused
acme/widgets (project:widgets)
  feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1
"
    );

    review.handle(Input::Delivered(delivery), scene.at(5));
    assert_eq!(
        review.inbox().sources[1].status,
        komrade_review::SourceStatus::Current { at: scene.at(5) }
    );
}

#[test]
fn a_forge_that_fails_before_it_ever_answered_says_why_on_an_empty_inbox() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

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
Sessions: waiting
Example: old since 2026-11-30T09:01:00Z: not signed in to the forge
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
    let mut review = Review::new(ReviewConfig::new(
        [(Scene::sessions(), "Sessions".to_owned())],
        [
            (Scene::host(), "Example".to_owned()),
            (elsewhere.clone(), "Elsewhere".to_owned()),
        ],
    ));
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, "feature/widget"),
                    scene.worktree(&gadgets, "feature/gadget"),
                    scene.worktree(&tools, "feature/tool"),
                ],
            ),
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
Sessions: current at 2026-11-30T09:00:00Z
Elsewhere: current at 2026-11-30T09:01:00Z
Example: current at 2026-11-30T09:02:00Z
acme/gadgets (project:gadgets)
  feature/gadget | worktree /work/gadgets/feature/gadget | branch feature/gadget
acme/tools (project:tools)
  feature/tool | worktree /work/tools/feature/tool | branch feature/tool onto main | pr #1
acme/widgets (project:widgets)
  feature/widget | worktree /work/widgets/feature/widget | branch feature/widget onto main | pr #1
"
    );
}

#[test]
fn a_forge_delivers_its_own_repositories_and_a_host_without_a_forge_delivers_nothing() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let tools: Repository = "elsewhere.org/acme/tools".parse().unwrap();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&tools, "feature/tool")]),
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
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
acme/tools (project:tools)
  feature/tool | worktree /work/tools/feature/tool | branch feature/tool
"
    );
}

#[test]
fn feeds_work_while_someone_follows() {
    let scene = Scene::new();
    let mut review = Review::new(Scene::config());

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
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(
                0,
                vec![
                    scene.worktree(&widgets, "feature/one"),
                    scene.worktree(&tools, "feature/tool"),
                ],
            ),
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
    let mut review = Review::new(ReviewConfig::new(
        [],
        [
            (Scene::host(), "Example".to_owned()),
            (elsewhere.clone(), "Elsewhere".to_owned()),
        ],
    ));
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
fn a_refresh_of_a_repository_that_no_row_names_is_refused_and_asks_nobody() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let gadgets = scene.gadgets();
    let mut review = Review::new(Scene::config());
    review.handle(
        Input::RowsStated {
            source: Scene::sessions(),
            stated: scene.rows(0, vec![scene.worktree(&widgets, "feature/one")]),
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
