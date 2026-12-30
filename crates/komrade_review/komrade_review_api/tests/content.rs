//! The JSON of what a forge says of a pull request in full.

use chrono::{TimeZone, Utc};
use komrade_review_api::{
    ChangeSummary, Check, CheckState, ForgeError, ForgeVerdict, Happened, HeadChecks, ItemText,
    PullRequestContent, Pushed, ReadContent, Timeline, TimelineEntry, Timestamp, WhyNotRead,
};
use serde_json::{Value, json};

const NINE: &str = "2026-12-29T09:00:00Z";

fn nine() -> Timestamp {
    Utc.with_ymd_and_hms(2026, 12, 29, 9, 0, 0).unwrap()
}

fn text(text: &str) -> ItemText {
    ItemText::new(text)
}

fn read(checks: HeadChecks, what: Vec<Happened>) -> ReadContent {
    let entries = what.into_iter().map(|what| TimelineEntry {
        by: Some("ada".into()),
        at: nine(),
        what,
    });
    ReadContent {
        at: nine(),
        head_commit: "9f86".into(),
        description: text("It stops."),
        checks,
        timeline: Timeline {
            entries: entries.collect(),
            left_out: 2,
        },
    }
}

/// The JSON of `content`, which must read back as itself.
fn round_trip(content: &PullRequestContent) -> Value {
    let written = serde_json::to_value(content).unwrap();
    let back: PullRequestContent = serde_json::from_value(written.clone()).unwrap();
    assert_eq!(&back, content);
    written
}

#[test]
fn what_was_read_says_when_and_at_which_head_and_each_entry_what_happened() {
    let checks = HeadChecks::Known {
        checks: vec![Check {
            name: "CI / test".into(),
            state: CheckState::Failed,
            url: None,
        }],
        left_out: 1,
    };
    let what = vec![
        Happened::Push {
            head: None,
            how: Pushed::Replaced,
        },
        Happened::Commit {
            commit: "9f86".into(),
            title: text("Stop it"),
        },
        Happened::Comment {
            text: text("Why?"),
            url: "https://example.com/c".into(),
        },
        Happened::Review {
            verdict: ForgeVerdict::RequestedChanges,
            text: text(""),
            comments: 3,
            url: "https://example.com/r".into(),
        },
        Happened::Merge {
            commit: Some("c51f".into()),
        },
    ];

    let written = round_trip(&PullRequestContent::Read {
        last: read(checks, what),
    });

    let by_ada = |what: Value| {
        let mut entry = json!({ "by": "ada", "at": NINE });
        let (Value::Object(entry_keys), Value::Object(what)) = (&mut entry, what) else {
            panic!("two maps");
        };
        entry_keys.extend(what);
        entry
    };
    assert_eq!(
        written,
        json!({ "state": "read", "last": {
            "at": NINE,
            "head_commit": "9f86",
            "description": "It stops.",
            "checks": {
                "state": "known",
                "checks": [{ "name": "CI / test", "state": "failed", "url": null }],
                "left_out": 1,
            },
            "timeline": { "left_out": 2, "entries": [
                by_ada(json!({ "what": "push", "head": null, "how": "replaced" })),
                by_ada(json!({ "what": "commit", "commit": "9f86", "title": "Stop it" })),
                by_ada(json!({ "what": "comment", "text": "Why?", "url": "https://example.com/c" })),
                by_ada(json!({
                    "what": "review", "verdict": "requested-changes", "text": "", "comments": 3,
                    "url": "https://example.com/r",
                })),
                by_ada(json!({ "what": "merge", "commit": "c51f" })),
            ] },
        } })
    );
}

#[test]
fn what_is_on_its_way_or_was_not_read_says_why_and_keeps_what_was_said_last() {
    assert_eq!(
        round_trip(&PullRequestContent::Reading { last: None }),
        json!({ "state": "reading", "last": null })
    );
    let not_there = PullRequestContent::NotRead {
        why: WhyNotRead::NoPullRequest,
        last: None,
    };
    assert_eq!(
        round_trip(&not_there),
        json!({ "state": "not-read", "why": { "why": "no-pull-request" }, "last": null })
    );
    let last = read(HeadChecks::NotSaid, vec![]);
    let not_answered = PullRequestContent::NotRead {
        why: WhyNotRead::NotAnswered(ForgeError::Unreachable {
            reason: "timed out".into(),
        }),
        last: Some(last.clone()),
    };
    let written = round_trip(&not_answered);
    assert_eq!(
        written["why"],
        json!({ "why": "not-answered", "error": "unreachable", "reason": "timed out" })
    );
    assert_eq!(written["last"]["checks"], json!({ "state": "not-said" }));
    assert_eq!(not_answered.last(), Some(&last));
}

#[test]
fn an_entry_that_is_not_known_yet_reads_as_unknown_and_an_older_daemon_says_no_content() {
    let entry = json!({ "by": null, "at": NINE, "what": "labelled", "label": "bug" });
    let entry: TimelineEntry = serde_json::from_value(entry).unwrap();
    assert_eq!(entry.what, Happened::Unknown);

    let older = json!({ "base": null, "pull_request": null, "stack": null, "forge": null });
    let summary: ChangeSummary = serde_json::from_value(older.clone()).unwrap();
    assert_eq!(summary.content, None);
    assert_eq!(serde_json::to_value(&summary).unwrap(), older);
}

#[test]
fn debug_repeats_nothing_that_somebody_wrote() {
    let what = vec![
        Happened::Comment {
            text: text("secret"),
            url: "https://example.com/c".into(),
        },
        Happened::Commit {
            commit: "9f86".into(),
            title: text("secret"),
        },
    ];
    let mut last = read(HeadChecks::NotSaid, what);
    last.description = text("secret");
    assert!(!format!("{:?}", PullRequestContent::Read { last }).contains("secret"));
}
