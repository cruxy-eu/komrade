//! Scenarios about when an item last changed: the newest moment that counts of the item and everything under it.

#[expect(
    dead_code,
    reason = "the scene is shared, and these scenarios use a part of it"
)]
mod common;

use common::Scene;
use komrade_review::{CommitId, FetchSource, Input, LocalHead, PullRequestSummary};
use komrade_review_inbox::{RowId, StatedRow};

#[test]
fn an_item_changed_when_its_newest_moment_was_and_one_of_which_nothing_is_known_did_not() {
    let scene = Scene::new();
    let widgets = scene.widgets();
    let mut desk = Scene::desk();
    let started = StatedRow {
        started_at: Some(scene.at(1)),
        active_at: Some(scene.at(3)),
        ..scene.worktree(&widgets, "feature/one")
    };
    let committed_here = StatedRow {
        head: Some(LocalHead {
            commit: CommitId::new(&"2".repeat(40)).unwrap(),
            at: scene.at(7),
            source: FetchSource {
                address: "/work/widgets/.git".to_owned(),
                head_ref: "refs/heads/feature/two".to_owned(),
            },
        }),
        ..scene.worktree(&widgets, "feature/two")
    };
    let note = StatedRow::new(RowId::new("note:1"), "a note");
    desk.state(
        &Scene::sessions(),
        scene.rows(10, vec![started, committed_here, note]),
        scene.at(10),
    );
    let stacked = PullRequestSummary {
        updated_at: scene.at(5),
        ..scene.pull_request(&widgets, 3, "feature/three", "feature/one")
    };
    desk.handle(
        Input::Delivered(scene.delivery(vec![
            scene.pull_request(&widgets, 1, "feature/one", "main"),
            stacked,
        ])),
        scene.at(11),
    );

    let changed: Vec<(&str, Option<_>)> = desk
        .inbox()
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|item| (item.title.as_str(), item.changed_at))
        .collect();
    assert_eq!(
        changed,
        [
            ("a note", None),
            (
                "feature/one",
                Some(scene.at(5)),
                // its session did something at 3, and the pull request stacked on it changed at 5
            ),
            ("feature/two", Some(scene.at(7))),
        ]
    );
    let under: Vec<_> = desk
        .inbox()
        .rows()
        .filter(|row| row.title == "change 3")
        .map(|row| row.changed_at)
        .collect();
    assert_eq!(
        under,
        [None],
        "a row under another has no moment of its own"
    );
}
