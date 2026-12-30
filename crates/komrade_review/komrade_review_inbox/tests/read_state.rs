//! Scenarios about how I stand with each row: the inbox for the head that counts as unread,
//! as review's server works it out for whoever follows it with that head.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::{HEAD, Outline, Scene};
use komrade_review::{
    ChangeHead, CommitId, Input, KeptReviewLog, LastVerdict, ListedReviewLog, ListedReviewLogs,
    MarkMoves, Request, ReviewLogSummary, Ticket, Verdict,
};
use komrade_review_inbox::{RowId, StatedRow};

/// A worktree on `feature/one`, whose pull request, number 1, has `feature/two`, number 2, stacked on it,
/// and a row that names no branch, with both heads counted for.
fn desk_with_a_stack(scene: &Scene) -> common::Desk {
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    desk.count(ChangeHead::Pushed);
    desk.count(ChangeHead::Local);
    desk.state(
        &Scene::sessions(),
        scene.rows(
            0,
            vec![
                scene.worktree(&widgets, "feature/one"),
                StatedRow::new(RowId::new("note:1"), "a note"),
            ],
        ),
        scene.at(0),
    );
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", "main"),
            scene.pull_request(&widgets, 2, "feature/two", "feature/one"),
        ])),
        scene.at(1),
    );
    desk
}

#[test]
fn each_row_that_names_a_branch_says_how_i_stand_with_its_change_for_the_head_that_counts() {
    let scene = Scene::new();
    let mut desk = desk_with_a_stack(&scene);

    desk.handle(
        Input::Requested {
            id: Ticket::new(1),
            request: Request::MarkRead {
                change: scene.change(&scene.widgets(), "feature/one"),
                head: CommitId::new(HEAD).unwrap(),
                moves: MarkMoves::Anywhere,
            },
        },
        scene.at(2),
    );

    let counted = "\
Sessions: current at 2026-11-30T09:00:00Z
Example: current at 2026-11-30T09:01:00Z
no title ()
  a note
acme/widgets (project:widgets)
  feature/one (read) | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 | stack 1/2
    change 2 (unread) | branch feature/two onto feature/one | pr #2 | stack 2/2
";
    assert_eq!(
        Outline(desk.counted(ChangeHead::Pushed)).to_string(),
        counted
    );
    assert_eq!(
        Outline(desk.counted(ChangeHead::Local)).to_string(),
        counted,
        "a change with no local head counts its pushed one"
    );
    assert_eq!(
        Outline(desk.inbox()).to_string(),
        counted.replace(" (read)", "").replace(" (unread)", ""),
        "the inbox that nobody counts a head for says no read state"
    );
}

#[test]
fn marking_a_change_unread_again_makes_its_rows_unread() {
    let scene = Scene::new();
    let mut desk = desk_with_a_stack(&scene);
    let one = scene.change(&scene.widgets(), "feature/one");
    let mark = |id, request| Input::Requested {
        id: Ticket::new(id),
        request,
    };
    desk.handle(
        mark(
            1,
            Request::MarkRead {
                change: one.clone(),
                head: CommitId::new(HEAD).unwrap(),
                moves: MarkMoves::Anywhere,
            },
        ),
        scene.at(2),
    );

    desk.handle(
        mark(
            2,
            Request::MarkUnread {
                change: one,
                from: None,
            },
        ),
        scene.at(3),
    );

    let outline = Outline(desk.counted(ChangeHead::Pushed)).to_string();
    assert!(
        outline.contains("  feature/one (unread) |"),
        "the item is unread again:\n{outline}"
    );
}

#[test]
fn a_row_says_my_last_verdict_and_how_many_threads_wait_for_me_and_is_not_unread_for_that() {
    let scene = Scene::new();
    let mut desk = desk_with_a_stack(&scene);
    let one = scene.change(&scene.widgets(), "feature/one");
    let read = Request::MarkRead {
        change: one.clone(),
        head: CommitId::new(HEAD).unwrap(),
        moves: MarkMoves::Forward,
    };
    let read = Input::Requested {
        id: Ticket::new(1),
        request: read,
    };
    desk.handle(read, scene.at(2));

    let log = KeptReviewLog {
        change: one,
        gone_since: None,
    };
    let says = ReviewLogSummary {
        answered: 2,
        last_verdict: Some(LastVerdict {
            verdict: Verdict::Approve,
            head: CommitId::new(HEAD).unwrap(),
            at: scene.at(90),
        }),
        ..ReviewLogSummary::default()
    };
    let logs = ListedReviewLogs {
        logs: vec![ListedReviewLog {
            log,
            says: Some(says),
        }],
        nameless: 0,
    };
    desk.handle(Input::ReviewLogsListed(logs), scene.at(3));

    let outline = Outline(desk.counted(ChangeHead::Pushed)).to_string();
    assert!(
        outline.contains("  feature/one (read) (2 answered) (Approve, then Nothing) |"),
        "{outline}"
    );
    assert_eq!(outline.matches("answered").count(), 1, "{outline}");
    let uncounted = Outline(desk.inbox()).to_string();
    assert!(!uncounted.contains("answered") && !uncounted.contains("Approve"));
    // It is the last activity of its item, also where no head counts.
    let rows = desk.inbox().groups.iter().flat_map(|it| &it.rows);
    assert_eq!(
        rows.filter_map(|it| it.changed_at).max(),
        Some(scene.at(90))
    );
}
