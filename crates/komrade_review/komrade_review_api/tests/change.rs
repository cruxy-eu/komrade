//! The JSON of the stream of a change, and the query that names one.

use chrono::TimeZone;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage, Subject};
use komrade_review_api::{
    Change, ChangeContent, ChangeName, ChangeSummary, Checks, Concern, ContentChange, PullRequest,
    Review, Source, SourceStatus, StackPlace, Timestamp,
};
use serde_json::{Value, json};

const WIDGETS: &str = "example.com/acme/widgets";
const BRANCH: &str = "feature/one";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NINE_O_CLOCK: &str = "2026-11-30T09:00:00Z";
const RUN: &str = "9f86d081884c7d65";

type ChangeMessage = StreamMessage<ChangeContent, ContentChange>;

fn nine_o_clock() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
}

/// What the inbox says of `feature/one`: its pull request into `main`, the first of a stack of two,
/// as its forge said at nine.
fn summary() -> ChangeSummary {
    ChangeSummary {
        base: Some("main".into()),
        pull_request: Some(PullRequest {
            number: 1,
            title: "the change of feature/one".into(),
            author: "someone".into(),
            draft: true,
            head_commit: HEAD.into(),
            checks: Checks {
                passed: 3,
                failed: 0,
                running: 1,
            },
            updated_at: nine_o_clock(),
            url: format!("https://{WIDGETS}/pull/1"),
            concern: Some(Concern::OpenedByMe),
        }),
        stack: Some(StackPlace {
            position: 1,
            size: 2,
            id: None,
        }),
        forge: Some(Source {
            id: "example.com".into(),
            title: "Example".into(),
            status: SourceStatus::Current { at: nine_o_clock() },
        }),
    }
}

fn summary_json() -> Value {
    json!({
        "base": "main",
        "pull_request": {
            "number": 1,
            "title": "the change of feature/one",
            "author": "someone",
            "draft": true,
            "head_commit": HEAD,
            "checks": { "passed": 3, "failed": 0, "running": 1 },
            "updated_at": NINE_O_CLOCK,
            "url": format!("https://{WIDGETS}/pull/1"),
            "concern": "opened-by-me",
        },
        "stack": { "position": 1, "size": 2, "id": null },
        "forge": {
            "id": "example.com",
            "title": "Example",
            "status": { "status": "current", "at": NINE_O_CLOCK },
        },
    })
}

/// The JSON of `message`, which must read back as itself.
fn round_trip(message: &ChangeMessage) -> Value {
    let written = serde_json::to_value(message).unwrap();
    assert_eq!(
        &serde_json::from_value::<ChangeMessage>(written.clone()).unwrap(),
        message
    );
    written
}

/// Adds the keys of `more` to the map `value`.
fn with(mut value: Value, more: Value) -> Value {
    let (Value::Object(keys), Value::Object(more)) = (&mut value, more) else {
        panic!("two maps");
    };
    keys.extend(more);
    value
}

#[test]
fn a_change_is_a_subject_of_review_named_by_its_repository_and_its_branch() {
    let name = ChangeName {
        repository: WIDGETS.parse().unwrap(),
        branch: BRANCH.into(),
    };

    let query = serde_urlencoded::to_string(&name).unwrap();

    assert_eq!(<Change as Subject>::KIND, "change");
    assert_eq!(
        <<Change as Subject>::Feature as komrade_control_api::Feature>::NAME,
        <Review as komrade_control_api::Feature>::NAME
    );
    assert_eq!(
        query,
        "repository=example.com%2Facme%2Fwidgets&branch=feature%2Fone"
    );
    assert_eq!(
        serde_urlencoded::from_str::<ChangeName>(&query).unwrap(),
        name
    );
}

#[test]
fn a_query_that_names_no_repository_is_no_name_of_a_change() {
    assert!(serde_urlencoded::from_str::<ChangeName>("branch=feature%2Fone").is_err());
    assert!(
        serde_urlencoded::from_str::<ChangeName>("repository=widgets&branch=feature%2Fone")
            .is_err()
    );
}

#[test]
fn a_snapshot_holds_what_the_inbox_says_of_the_change_as_keys_of_its_own() {
    let snapshot: ChangeMessage = StreamMessage::Snapshot(Snapshot {
        run: RUN.parse::<RunId>().unwrap(),
        revision: Revision::new(3),
        state: ChangeContent { summary: summary() },
    });

    assert_eq!(
        round_trip(&snapshot),
        json!({
            "message": "snapshot",
            "run": RUN,
            "revision": 3,
            "state": summary_json(),
        })
    );
}

#[test]
fn a_change_with_no_pull_request_and_no_forge_says_so_with_nulls() {
    let snapshot: ChangeMessage = StreamMessage::Snapshot(Snapshot {
        run: RUN.parse::<RunId>().unwrap(),
        revision: Revision::INITIAL,
        state: ChangeContent::default(),
    });

    assert_eq!(
        round_trip(&snapshot)["state"],
        json!({ "base": null, "pull_request": null, "stack": null, "forge": null })
    );
}

#[test]
fn a_change_of_the_stream_says_what_one_part_is_now_or_that_the_change_left() {
    let pull_request_changed: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(4),
        change: ContentChange::PullRequestChanged(Box::new(summary())),
    });
    let left: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(5),
        change: ContentChange::Left,
    });

    assert_eq!(
        round_trip(&pull_request_changed),
        json!({
            "message": "change",
            "revision": 4,
            "change": with(json!({ "change": "pull-request-changed" }), summary_json()),
        })
    );
    assert_eq!(
        round_trip(&left),
        json!({ "message": "change", "revision": 5, "change": { "change": "left" } })
    );
}

#[test]
fn applying_a_change_replaces_its_part_and_a_change_that_left_holds_nothing() {
    let mut content = ChangeContent::default();

    content.apply(ContentChange::PullRequestChanged(Box::new(summary())));
    assert_eq!(content, ChangeContent { summary: summary() });
    content.apply(ContentChange::PullRequestChanged(Box::new(summary())));
    assert_eq!(content, ChangeContent { summary: summary() });

    content.apply(ContentChange::Left);
    assert_eq!(content, ChangeContent::default());
}
