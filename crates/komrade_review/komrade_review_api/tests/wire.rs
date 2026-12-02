//! The JSON of every operation of review, its answer and its error, and of every message of its live stream.

use std::collections::BTreeSet;

use chrono::TimeZone;
use komrade_control_api::{
    AnyOperation, Change, Operation, OperationRequest, Revision, RunId, Snapshot, StreamMessage,
};
use komrade_kernel::Repository;
use komrade_review_api::{
    Checks, Entry, ForgeError, ForgeStatus, Inbox, InboxChange, PullRequest, Reason, Refresh,
    RefreshError, RepositoryInbox, ReviewOperation, Timestamp,
};
use serde_json::{Value, json};

const WIDGETS: &str = "example.com/acme/widgets";
const GADGETS: &str = "example.com/acme/gadgets";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NINE_O_CLOCK: &str = "2026-11-30T09:00:00Z";
const RUN: &str = "9f86d081884c7d65";

fn nine_o_clock() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
}

fn repository(name: &str) -> Repository {
    name.parse().unwrap()
}

/// The pull request of `branch`, at [`HEAD`], with three checks that passed and one that runs.
fn pull_request(number: u64, branch: &str, draft: bool) -> PullRequest {
    PullRequest {
        number,
        title: format!("the change of {branch}"),
        author: "someone".into(),
        draft,
        head_commit: HEAD.into(),
        checks: Checks {
            passed: 3,
            failed: 0,
            running: 1,
        },
        updated_at: nine_o_clock(),
        url: format!("https://{WIDGETS}/pull/{number}"),
    }
}

fn pull_request_json(number: u64, branch: &str, draft: bool) -> Value {
    json!({
        "number": number,
        "title": format!("the change of {branch}"),
        "author": "someone",
        "draft": draft,
        "head_commit": HEAD,
        "checks": { "passed": 3, "failed": 0, "running": 1 },
        "updated_at": NINE_O_CLOCK,
        "url": format!("https://{WIDGETS}/pull/{number}"),
    })
}

/// `feature/one`, mine, and `feature/two` stacked on it: a draft that asks for my review.
fn widgets() -> RepositoryInbox {
    RepositoryInbox {
        repository: repository(WIDGETS),
        status: ForgeStatus::Current { at: nine_o_clock() },
        stacks: vec![Entry {
            branch: "feature/one".into(),
            reason: Reason::Mine,
            base: "main".into(),
            pull_request: pull_request(1, "feature/one", false),
            children: vec![Entry {
                branch: "feature/two".into(),
                reason: Reason::Asked,
                base: "feature/one".into(),
                pull_request: pull_request(2, "feature/two", true),
                children: Vec::new(),
            }],
        }],
    }
}

fn widgets_json() -> Value {
    json!({
        "repository": WIDGETS,
        "status": { "status": "current", "at": NINE_O_CLOCK },
        "stacks": [{
            "branch": "feature/one",
            "reason": "mine",
            "base": "main",
            "pull_request": pull_request_json(1, "feature/one", false),
            "children": [{
                "branch": "feature/two",
                "reason": "asked",
                "base": "feature/one",
                "pull_request": pull_request_json(2, "feature/two", true),
                "children": [],
            }],
        }],
    })
}

/// Another repository, with nothing in its stacks: only its status matters to the tests.
fn gadgets(status: ForgeStatus) -> RepositoryInbox {
    RepositoryInbox {
        repository: repository(GADGETS),
        status,
        stacks: Vec::new(),
    }
}

/// The JSON of `value`, which must read back as itself.
fn round_trip<T>(value: &T) -> Value
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let written = serde_json::to_value(value).unwrap();
    assert_eq!(
        &serde_json::from_value::<T>(written.clone()).unwrap(),
        value
    );
    written
}

/// The name of the operation that a variant holds. A new variant does not compile until it is named here.
fn name(operation: &ReviewOperation) -> &'static str {
    match operation {
        ReviewOperation::Refresh(_) => Refresh::NAME,
    }
}

#[test]
fn every_operation_reads_as_its_variant_and_every_variant_is_named() {
    let every_operation = [(
        Refresh::NAME,
        serde_json::to_string(&OperationRequest::new(&Refresh::default())).unwrap(),
    )];

    for (sent, body) in &every_operation {
        let read: ReviewOperation = serde_json::from_str(body).unwrap();
        assert_eq!(name(&read), *sent);
    }
    let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
    assert_eq!(sent, ReviewOperation::NAMES.iter().copied().collect());
}

#[test]
fn refresh_names_its_repository_or_none() {
    let one = Refresh {
        repository: Some(repository(WIDGETS)),
    };

    assert_eq!(
        serde_json::to_value(OperationRequest::new(&one)).unwrap(),
        json!({ "operation": "refresh", "repository": WIDGETS })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&Refresh::default())).unwrap(),
        json!({ "operation": "refresh" })
    );
    assert_eq!(
        serde_json::from_value::<ReviewOperation>(json!({ "operation": "refresh" })).unwrap(),
        ReviewOperation::Refresh(Refresh::default())
    );
}

#[test]
fn refresh_answers_null_and_fails_for_an_unknown_repository() {
    let answer: <Refresh as Operation>::Answer = ();
    assert_eq!(serde_json::to_value(answer).unwrap(), Value::Null);

    let error = RefreshError::UnknownRepository {
        repository: repository(WIDGETS),
    };
    assert_eq!(
        round_trip(&error),
        json!({ "error": "unknown-repository", "repository": WIDGETS })
    );
}

#[test]
fn a_snapshot_holds_the_inbox_with_each_repository_whole() {
    let snapshot: StreamMessage<Inbox, InboxChange> = StreamMessage::Snapshot(Snapshot {
        run: RUN.parse::<RunId>().unwrap(),
        revision: Revision::new(41),
        state: Inbox {
            repositories: vec![widgets()],
        },
    });

    assert_eq!(
        round_trip(&snapshot),
        json!({
            "message": "snapshot",
            "run": RUN,
            "revision": 41,
            "state": { "repositories": [widgets_json()] },
        })
    );
}

#[test]
fn a_change_says_what_one_repository_is_now_or_that_it_is_gone() {
    let changed: StreamMessage<Inbox, InboxChange> = StreamMessage::Change(Change {
        revision: Revision::new(42),
        change: InboxChange::RepositoryChanged(widgets()),
    });
    let mut changed_json = widgets_json();
    changed_json["change"] = json!("repository-changed");
    assert_eq!(
        round_trip(&changed),
        json!({ "message": "change", "revision": 42, "change": changed_json })
    );

    let removed: StreamMessage<Inbox, InboxChange> = StreamMessage::Change(Change {
        revision: Revision::new(43),
        change: InboxChange::RepositoryRemoved {
            repository: repository(WIDGETS),
        },
    });
    assert_eq!(
        round_trip(&removed),
        json!({
            "message": "change",
            "revision": 43,
            "change": { "change": "repository-removed", "repository": WIDGETS },
        })
    );
}

#[test]
fn every_status_of_a_forge_is_named_by_its_status_key() {
    let statuses = [
        (ForgeStatus::Asking, json!({ "status": "asking" })),
        (
            ForgeStatus::Current { at: nine_o_clock() },
            json!({ "status": "current", "at": NINE_O_CLOCK }),
        ),
        (
            ForgeStatus::Old {
                since: nine_o_clock(),
                error: ForgeError::NotSignedIn,
            },
            json!({ "status": "old", "since": NINE_O_CLOCK, "error": { "error": "not-signed-in" } }),
        ),
        (
            ForgeStatus::Old {
                since: nine_o_clock(),
                error: ForgeError::AskedToWait {
                    until: nine_o_clock(),
                },
            },
            json!({
                "status": "old",
                "since": NINE_O_CLOCK,
                "error": { "error": "asked-to-wait", "until": NINE_O_CLOCK },
            }),
        ),
        (
            ForgeStatus::Old {
                since: nine_o_clock(),
                error: ForgeError::Unreachable {
                    reason: "timed out".into(),
                },
            },
            json!({
                "status": "old",
                "since": NINE_O_CLOCK,
                "error": { "error": "unreachable", "reason": "timed out" },
            }),
        ),
    ];

    for (status, expected) in statuses {
        assert_eq!(round_trip(&gadgets(status))["status"], expected);
    }
}

#[test]
fn every_reason_is_named_in_one_word() {
    let reasons = [
        (Reason::Mine, "mine"),
        (Reason::Asked, "asked"),
        (Reason::Stacked, "stacked"),
        (Reason::Below, "below"),
    ];

    for (reason, name) in reasons {
        assert_eq!(round_trip(&reason), json!(name));
    }
}

#[test]
fn the_changes_between_two_inboxes_turn_the_one_into_the_other() {
    let before = Inbox {
        repositories: vec![gadgets(ForgeStatus::Asking), widgets()],
    };
    let mut moved = widgets();
    moved.status = ForgeStatus::Asking;
    let after = Inbox {
        repositories: vec![moved.clone()],
    };

    let changes = before.changes_to(&after);

    assert_eq!(
        changes,
        vec![
            InboxChange::RepositoryRemoved {
                repository: repository(GADGETS)
            },
            InboxChange::RepositoryChanged(moved),
        ]
    );
    let mut applied = before.clone();
    for change in changes.iter().chain(&changes) {
        applied.apply(change.clone());
    }
    assert_eq!(applied, after);
    assert!(after.changes_to(&after).is_empty());
}

#[test]
fn a_repository_that_arrives_takes_its_place_by_repository() {
    let mut inbox = Inbox {
        repositories: vec![widgets()],
    };

    inbox.apply(InboxChange::RepositoryChanged(gadgets(ForgeStatus::Asking)));

    let order: Vec<String> = inbox
        .repositories
        .iter()
        .map(|part| part.repository.to_string())
        .collect();
    assert_eq!(order, [GADGETS, WIDGETS]);
}

#[test]
fn applying_the_changes_to_an_inbox_gives_that_inbox_from_an_empty_one() {
    let empty = Inbox::default();
    let next = Inbox {
        repositories: vec![gadgets(ForgeStatus::Asking), widgets()],
    };

    let mut applied = empty.clone();
    for change in empty.changes_to(&next) {
        applied.apply(change);
    }

    assert_eq!(applied, next);
    assert_eq!(
        next.changes_to(&empty),
        vec![
            InboxChange::RepositoryRemoved {
                repository: repository(GADGETS)
            },
            InboxChange::RepositoryRemoved {
                repository: repository(WIDGETS)
            },
        ]
    );
}
