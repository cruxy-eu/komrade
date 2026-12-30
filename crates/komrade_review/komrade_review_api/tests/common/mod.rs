//! A thread, for the tests of what travels.

use chrono::TimeZone;
use komrade_review_api::{
    AtBase, ChangeHead, Clue, CodeLines, Comment, Given, Span, Stamp, StampKind, Stands, Thread,
    Words, Written, WrittenLines, WrittenText,
};
use serde_json::{Value, json};

/// A thread that asks again for comment 3, with a stamp and words, on one line of a file that the change renamed.
pub fn thread(stands: Stands) -> Thread {
    let lines = |lines: &[&str]| CodeLines(lines.iter().map(|&line| line.to_owned()).collect());
    Thread {
        id: 4,
        comment: Comment {
            number: 5,
            stamp: Some(Stamp {
                kind: StampKind::PutBack,
                sentence: "Put this back.".into(),
            }),
            words: Some(Words {
                text: WrittenText::new("the notes are needed"),
                given: Given::Spoken,
            }),
            at: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
        },
        again: Some(3),
        stands,
        written: Written {
            head: "1".repeat(40),
            of_head: ChangeHead::Local,
            base: "0".repeat(40),
            path: "docs/new.md".into(),
            at_base: AtBase::RenamedFrom("docs/old.md".into()),
            old: None,
            new: Some(WrittenLines {
                span: Span {
                    start: 2,
                    count: 1,
                    columns: None,
                },
                text: lines(&["notes"]),
                before: lines(&["# Notes"]),
                after: lines(&[]),
                clues: vec![Clue::Once, Clue::Apart],
                before_stood: 1,
                after_stood: 0,
                file: "ab".repeat(32),
            }),
        },
    }
}

pub fn thread_json(stands: &Value) -> Value {
    json!({
        "id": 4,
        "comment": {
            "number": 5,
            "stamp": { "kind": "put-back", "sentence": "Put this back." },
            "words": { "text": "the notes are needed", "given": "spoken" },
            "at": "2026-11-30T09:00:00Z",
        },
        "again": 3,
        "stands": stands,
        "written": {
            "head": "1".repeat(40),
            "of_head": "local",
            "base": "0".repeat(40),
            "path": "docs/new.md",
            "at_base": { "renamed-from": "docs/old.md" },
            "new": {
                "start": 2,
                "count": 1,
                "text": ["notes"],
                "before": ["# Notes"],
                "after": [],
                "clues": ["once", "apart"],
                "before_stood": 1,
                "after_stood": 0,
                "file": "ab".repeat(32),
            },
        },
    })
}
