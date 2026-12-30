//! The JSON of what a forge says of a pull request in full.

use chrono::{TimeDelta, TimeZone, Utc};
use komrade_review_api::{
    ChangeContent, Check, CheckState, Checks, ContentChange, ContentNow, ContentState, ForgeError,
    ForgeVerdict, Happened, HeadChecks, ItemText, LastSaid, LongText, Opened, PullRequestContent,
    Pushed, ReadContent, Shown, Timeline, TimelineEntry, Timestamp, WhyNotRead,
};
use serde_json::{Value, json};

const NINE: &str = "2026-12-29T09:00:00Z";

fn nine() -> Timestamp {
    Utc.with_ymd_and_hms(2026, 12, 29, 9, 0, 0).unwrap()
}

fn text(text: &str) -> LongText {
    LongText {
        text: ItemText::new(text),
        shown: Shown::Whole,
    }
}

fn whole(text: &str) -> Value {
    json!({ "text": text, "shown": "whole" })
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
        opened: Opened {
            by: Some("ada".into()),
            at: nine(),
        },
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

    let last = read(checks, what);
    let counted = Checks {
        failed: 1,
        ..Checks::default()
    };
    assert_eq!(last.checks.counted(), Some(counted));
    let written = round_trip(&PullRequestContent {
        state: ContentState::Read,
        last: Some(last),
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
            "head_commit": "9f86", "opened": { "by": "ada", "at": NINE },
            "description": whole("It stops."),
            "checks": {
                "state": "known",
                "checks": [{ "name": "CI / test", "state": "failed", "url": null }],
                "left_out": 1,
            },
            "timeline": { "left_out": 2, "entries": [
                by_ada(json!({ "what": "push", "head": null, "how": "replaced" })),
                by_ada(json!({ "what": "commit", "commit": "9f86", "title": whole("Stop it") })),
                by_ada(json!({ "what": "comment", "text": whole("Why?"), "url": "https://example.com/c" })),
                by_ada(json!({
                    "what": "review", "verdict": "requested-changes", "text": whole(""), "comments": 3,
                    "url": "https://example.com/r",
                })),
                by_ada(json!({ "what": "merge", "commit": "c51f" })),
            ] },
        } })
    );
}

#[test]
fn what_is_on_its_way_or_was_not_read_says_why_and_keeps_what_was_said_last() {
    let written = |state: ContentState, last: Option<ReadContent>| {
        round_trip(&PullRequestContent { state, last })
    };
    assert_eq!(
        written(ContentState::NoPullRequest, None),
        json!({ "state": "no-pull-request", "last": null })
    );
    assert_eq!(
        written(ContentState::Reading, None),
        json!({ "state": "reading", "last": null })
    );
    let not_there = ContentState::NotRead {
        why: WhyNotRead::NoPullRequest,
    };
    assert_eq!(
        written(not_there, None),
        json!({ "state": "not-read", "why": { "why": "no-pull-request" }, "last": null })
    );
    let not_answered = ContentState::NotRead {
        why: WhyNotRead::NotAnswered(ForgeError::Unreachable {
            reason: "timed out".into(),
        }),
    };
    let last = read(HeadChecks::NotSaid, vec![]);
    assert_eq!(last.checks.counted(), None);
    let written = written(not_answered, Some(last));
    assert_eq!(
        written["why"],
        json!({ "why": "not-answered", "error": "unreachable", "reason": "timed out" })
    );
    assert_eq!(written["last"]["checks"], json!({ "state": "not-said" }));
}

#[test]
fn what_a_client_holds_already_does_not_travel_again() {
    let mut held = PullRequestContent::default();
    let mut says = |state: ContentState, last: LastSaid| {
        let now = ContentNow { state, last };
        let change = ContentChange::ContentChanged(Box::new(now.clone()));
        let written = serde_json::to_value(&change).unwrap();
        let back: ContentChange = serde_json::from_value(written.clone()).unwrap();
        assert_eq!(back, change);
        held.apply(now);
        (written, held.clone())
    };
    let said = read(HeadChecks::NotSaid, vec![]);

    let (written, _) = says(ContentState::Reading, LastSaid::Nothing);
    assert_eq!(
        written,
        json!({ "change": "content-changed", "state": "reading", "last": { "is": "nothing" } })
    );
    let (written, holds) = says(ContentState::Read, LastSaid::Another(said.clone()));
    assert_eq!(written["last"]["is"], "another");
    assert_eq!(written["last"]["description"], whole("It stops."));
    assert_eq!(holds.last, Some(said.clone()));
    let at = nine() + TimeDelta::hours(1);
    let (written, holds) = says(ContentState::Read, LastSaid::Same { at });
    assert_eq!(
        written,
        json!({
            "change": "content-changed", "state": "read",
            "last": { "is": "same", "at": "2026-12-29T10:00:00Z" },
        })
    );
    assert_eq!(holds.last, Some(ReadContent { at, ..said }));
    let (_, holds) = says(ContentState::NoPullRequest, LastSaid::Nothing);
    assert_eq!(holds, PullRequestContent::default());
}

#[test]
fn an_entry_that_is_not_known_yet_reads_as_unknown_and_an_older_daemon_says_no_content() {
    let entry = json!({ "by": null, "at": NINE, "what": "labelled", "label": "bug" });
    let entry: TimelineEntry = serde_json::from_value(entry).unwrap();
    assert_eq!(entry.what, Happened::Unknown);

    let mut older = serde_json::to_value(ChangeContent::default()).unwrap();
    let keys = older.as_object_mut().expect("a map");
    assert!(keys.remove("content").is_some());
    let older: ChangeContent = serde_json::from_value(older).unwrap();
    assert_eq!(older, ChangeContent::default());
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
    let content = PullRequestContent {
        state: ContentState::Read,
        last: Some(last),
    };
    assert!(!format!("{content:?}").contains("secret"));
}
