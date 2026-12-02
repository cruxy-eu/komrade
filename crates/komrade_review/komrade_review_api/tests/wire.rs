//! The JSON of every operation of review, its answer and its error, and of every message of its live stream.

use std::collections::BTreeSet;

use chrono::TimeZone;
use komrade_control_api::{
    AnyOperation, Change, Operation, OperationRequest, Revision, RunId, Snapshot, StreamMessage,
};
use komrade_kernel::{Repository, SessionId};
use komrade_review_api::{
    Checkout, Checks, Concern, Entry, ForgeError, Inbox, InboxChange, PullRequest, Refresh,
    RefreshError, RepositoryInbox, ReviewOperation, Source, SourceKind, SourceStatus, Timestamp,
};
use serde_json::{Value, json};

const WIDGETS: &str = "example.com/acme/widgets";
const GADGETS: &str = "example.com/acme/gadgets";
const FORGE: &str = "example.com";
const SESSION: &str = "a1b2c3d4";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NINE_O_CLOCK: &str = "2026-11-30T09:00:00Z";
const RUN: &str = "9f86d081884c7d65";

fn nine_o_clock() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
}

fn repository(name: &str) -> Repository {
    name.parse().unwrap()
}

/// The pull request of `branch`, which I opened, at [`HEAD`], with three checks that passed and one that runs.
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
        concern: Some(Concern::OpenedByMe),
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
        "concern": "opened-by-me",
    })
}

/// The sessions, which stated their checkouts at nine, and the forge of `example.com`, which has said nothing.
fn sources() -> Vec<Source> {
    vec![
        Source {
            source: SourceKind::Sessions,
            status: SourceStatus::Current { at: nine_o_clock() },
        },
        Source {
            source: SourceKind::Forge { host: FORGE.into() },
            status: SourceStatus::Waiting,
        },
    ]
}

fn sources_json() -> Value {
    json!([
        {
            "source": { "kind": "sessions" },
            "status": { "status": "current", "at": NINE_O_CLOCK },
        },
        {
            "source": { "kind": "forge", "host": FORGE },
            "status": { "status": "waiting" },
        },
    ])
}

/// `feature/one`, with its pull request and a worktree by hand, and `feature/two` stacked on it:
/// the worktree of a session that was started from `feature/one`, with no pull request.
fn widgets() -> RepositoryInbox {
    RepositoryInbox {
        repository: repository(WIDGETS),
        stacks: vec![Entry {
            branch: "feature/one".into(),
            base: Some("main".into()),
            pull_request: Some(pull_request(1, "feature/one", true)),
            checkouts: vec![Checkout {
                worktree: "/work/widgets/one".into(),
                project: None,
                sessions: Vec::new(),
                started_from: None,
            }],
            children: vec![Entry {
                branch: "feature/two".into(),
                base: Some("feature/one".into()),
                pull_request: None,
                checkouts: vec![Checkout {
                    worktree: "/work/widgets/two".into(),
                    project: Some("acme/widgets/two".into()),
                    sessions: vec![SessionId::from(SESSION)],
                    started_from: Some("feature/one".into()),
                }],
                children: Vec::new(),
            }],
        }],
    }
}

fn widgets_json() -> Value {
    json!({
        "repository": WIDGETS,
        "stacks": [{
            "branch": "feature/one",
            "base": "main",
            "pull_request": pull_request_json(1, "feature/one", true),
            "checkouts": [{
                "worktree": "/work/widgets/one",
                "project": null,
                "sessions": [],
                "started_from": null,
            }],
            "children": [{
                "branch": "feature/two",
                "base": "feature/one",
                "pull_request": null,
                "checkouts": [{
                    "worktree": "/work/widgets/two",
                    "project": "acme/widgets/two",
                    "sessions": [SESSION],
                    "started_from": "feature/one",
                }],
                "children": [],
            }],
        }],
    })
}

/// Another repository: the worktree of its `main`, whose base nobody knows.
fn gadgets() -> RepositoryInbox {
    RepositoryInbox {
        repository: repository(GADGETS),
        stacks: vec![Entry {
            branch: "main".into(),
            base: None,
            pull_request: None,
            checkouts: vec![Checkout {
                worktree: "/work/gadgets/main".into(),
                project: None,
                sessions: Vec::new(),
                started_from: None,
            }],
            children: Vec::new(),
        }],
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
fn a_snapshot_holds_the_inbox_with_its_sources_and_each_repository_whole() {
    let snapshot: StreamMessage<Inbox, InboxChange> = StreamMessage::Snapshot(Snapshot {
        run: RUN.parse::<RunId>().unwrap(),
        revision: Revision::new(41),
        state: Inbox {
            sources: sources(),
            repositories: vec![widgets()],
        },
    });

    assert_eq!(
        round_trip(&snapshot),
        json!({
            "message": "snapshot",
            "run": RUN,
            "revision": 41,
            "state": { "sources": sources_json(), "repositories": [widgets_json()] },
        })
    );
}

#[test]
fn a_change_says_what_the_sources_or_one_repository_are_now_or_that_a_repository_is_gone() {
    let sources_changed: StreamMessage<Inbox, InboxChange> = StreamMessage::Change(Change {
        revision: Revision::new(41),
        change: InboxChange::SourcesChanged { sources: sources() },
    });
    assert_eq!(
        round_trip(&sources_changed),
        json!({
            "message": "change",
            "revision": 41,
            "change": { "change": "sources-changed", "sources": sources_json() },
        })
    );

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
fn every_status_of_a_source_is_named_by_its_status_key() {
    let statuses = [
        (SourceStatus::Waiting, json!({ "status": "waiting" })),
        (
            SourceStatus::Current { at: nine_o_clock() },
            json!({ "status": "current", "at": NINE_O_CLOCK }),
        ),
        (
            SourceStatus::Old {
                since: nine_o_clock(),
                error: ForgeError::NotSignedIn,
            },
            json!({ "status": "old", "since": NINE_O_CLOCK, "error": { "error": "not-signed-in" } }),
        ),
        (
            SourceStatus::Old {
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
            SourceStatus::Old {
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
        assert_eq!(round_trip(&status), expected);
    }
}

#[test]
fn why_a_pull_request_concerns_me_is_named_in_words() {
    let concerns = [
        (Concern::OpenedByMe, "opened-by-me"),
        (Concern::AsksMyReview, "asks-my-review"),
    ];

    for (concern, name) in concerns {
        assert_eq!(round_trip(&concern), json!(name));
    }
}

#[test]
fn the_changes_between_two_inboxes_turn_the_one_into_the_other() {
    let before = Inbox {
        sources: sources(),
        repositories: vec![gadgets(), widgets()],
    };
    let mut without_its_child = widgets();
    without_its_child.stacks[0].children.clear();
    let mut the_forge_answered = sources();
    the_forge_answered[1].status = SourceStatus::Current { at: nine_o_clock() };
    let after = Inbox {
        sources: the_forge_answered.clone(),
        repositories: vec![without_its_child.clone()],
    };

    let changes = before.changes_to(&after);

    assert_eq!(
        changes,
        vec![
            InboxChange::SourcesChanged {
                sources: the_forge_answered
            },
            InboxChange::RepositoryRemoved {
                repository: repository(GADGETS)
            },
            InboxChange::RepositoryChanged(without_its_child),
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
        sources: sources(),
        repositories: vec![widgets()],
    };

    inbox.apply(InboxChange::RepositoryChanged(gadgets()));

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
        sources: sources(),
        repositories: vec![gadgets(), widgets()],
    };

    let mut applied = empty.clone();
    for change in empty.changes_to(&next) {
        applied.apply(change);
    }

    assert_eq!(applied, next);
    assert_eq!(
        next.changes_to(&empty),
        vec![
            InboxChange::SourcesChanged {
                sources: Vec::new()
            },
            InboxChange::RepositoryRemoved {
                repository: repository(GADGETS)
            },
            InboxChange::RepositoryRemoved {
                repository: repository(WIDGETS)
            },
        ]
    );
}
