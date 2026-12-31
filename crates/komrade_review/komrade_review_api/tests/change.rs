//! The JSON of the stream of a change, and the query that names one.

use chrono::TimeZone;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage, Subject};
use komrade_review_api::{
    Change, ChangeContent, ChangeFiles, ChangeName, ChangeSummary, ChangedFile, Checks, Columns,
    Commit, Concern, ContentChange, FetchFailure, FileMarks, FileSince, FileStatus, FilesAtHead,
    FilesMarked, HeadAt, Heads, HeadsNow, LastVerdict, LineRange, Place, PullRequest,
    PullRequestContent, ReadState, Review, SinceSeen, SinceVerdict, Sits, Source, SourceKind,
    SourceStatus, Span, StackPlace, StackedChange, StackedPullRequest, Stands, ThreadNow, Threads,
    Timestamp, Unread, Verdict,
};
use serde_json::{Value, json};

const WIDGETS: &str = "example.com/acme/widgets";
const BRANCH: &str = "feature/one";
const HEAD: &str = "1111111111111111111111111111111111111111";
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

/// The patch of a file that moved and lost a line.
const PATCH: &str = "\
diff --git a/docs/old.md b/docs/new.md
similarity index 80%
rename from docs/old.md
rename to docs/new.md
--- a/docs/old.md
+++ b/docs/new.md
@@ -1,2 +1 @@
 notes
-to go
";
const NINE_O_CLOCK: &str = "2026-11-30T09:00:00Z";
const RUN: &str = "9f86d081884c7d65";
const NEW_COMMITS: u32 = 2;

type ChangeMessage = StreamMessage<ChangeContent, ContentChange>;

mod common;

use common::{thread, thread_json};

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
            code: None,
            title: "the change of feature/one".into(),
            author: "someone".into(),
            draft: true,
            head_commit: HEAD.into(),
            checks: Some(Checks {
                passed: 3,
                failed: 0,
                running: 1,
            }),
            updated_at: nine_o_clock(),
            url: format!("https://{WIDGETS}/pull/1"),
            concern: Some(Concern::OpenedByMe),
        }),
        stack: Some(StackPlace {
            position: 1,
            size: 2,
            id: None,
        }),
        stack_changes: vec![
            StackedChange {
                branch: "feature/one".into(),
                pull_request: Some(StackedPullRequest {
                    number: 1,
                    title: "the change of feature/one".into(),
                    draft: true,
                    checks: Some(Checks {
                        passed: 3,
                        failed: 0,
                        running: 1,
                    }),
                }),
            },
            StackedChange {
                branch: "feature/two".into(),
                pull_request: None,
            },
        ],
        forge: Some(Source {
            id: "example.com".into(),
            title: "Example".into(),
            kind: SourceKind::Forge,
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
        "stack_changes": [
            { "branch": "feature/one", "pull_request": {
                "number": 1,
                "title": "the change of feature/one",
                "draft": true,
                "checks": { "passed": 3, "failed": 0, "running": 1 },
            } },
            { "branch": "feature/two", "pull_request": null },
        ],
        "forge": {
            "id": "example.com",
            "title": "Example",
            "kind": "forge",
            "status": { "status": "current", "at": NINE_O_CLOCK },
        },
    })
}

/// The heads of `feature/one`: its pull request at [`HEAD`], as its forge said at nine, and no checkout.
fn heads() -> Heads {
    Heads {
        local: None,
        pushed: Some(HeadAt {
            commit: HEAD.into(),
            at: nine_o_clock(),
        }),
    }
}

fn heads_json() -> Value {
    json!({ "local": null, "pushed": { "commit": HEAD, "at": NINE_O_CLOCK } })
}

/// The commits and the files of the change at [`HEAD`]: one commit, which moved one file.
fn files() -> ChangeFiles {
    ChangeFiles::Ready(FilesAtHead {
        fetched_at: None,
        head: HEAD.into(),
        base: MERGE_BASE.into(),
        commits: vec![Commit {
            id: HEAD.into(),
            title: "move the notes".into(),
            author: "Ada".into(),
            authored_at: nine_o_clock(),
        }],
        files: vec![ChangedFile {
            path: "docs/new.md".into(),
            old_path: Some("docs/old.md".into()),
            status: FileStatus::Renamed,
            binary: false,
            added: 0,
            removed: 1,
            patch: PATCH.into(),
        }],
        marks: FileMarks {
            since: SinceSeen::Comparing,
            viewed: vec!["docs/new.md".into()],
        },
    })
}

fn files_json() -> Value {
    json!({
        "state": "ready",
        "head": HEAD,
        "base": MERGE_BASE,
        "commits": [{
            "id": HEAD,
            "title": "move the notes",
            "author": "Ada",
            "authored_at": NINE_O_CLOCK,
        }],
        "files": [{
            "path": "docs/new.md",
            "old_path": "docs/old.md",
            "status": "renamed",
            "binary": false,
            "added": 0,
            "removed": 1,
            "patch": PATCH,
        }],
        "marks": { "since": { "state": "comparing" }, "viewed": ["docs/new.md"] },
    })
}

/// One thread that was sent and is on a part of a line now.
fn threads() -> Threads {
    Threads::Ready {
        threads: vec![ThreadNow {
            thread: thread(Stands::Sent { message: None }),
            sits: Sits::At {
                path: "docs/new.md".into(),
                place: Place {
                    old: None,
                    new: Some(Span {
                        start: 4,
                        count: 1,
                        columns: Some(Columns { first: 1, last: 5 }),
                    }),
                },
            },
        }],
    }
}

fn threads_json() -> Value {
    json!({
        "state": "ready",
        "threads": [with(
            thread_json(&json!({ "state": "sent" })),
            json!({ "sits": {
                "state": "at",
                "path": "docs/new.md",
                "place": { "new": { "start": 4, "count": 1, "columns": { "first": 1, "last": 5 } } },
            } }),
        )],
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
fn a_change_is_a_subject_of_review_named_by_its_repository_its_branch_and_the_head_that_counts() {
    let name = ChangeName {
        repository: WIDGETS.parse().unwrap(),
        branch: BRANCH.into(),
        unread: Unread::Local,
    };

    let query = serde_urlencoded::to_string(&name).unwrap();

    assert_eq!(<Change as Subject>::KIND, "change");
    assert_eq!(
        <<Change as Subject>::Feature as komrade_control_api::Feature>::NAME,
        <Review as komrade_control_api::Feature>::NAME
    );
    assert_eq!(
        query,
        "repository=example.com%2Facme%2Fwidgets&branch=feature%2Fone&unread=local"
    );
    assert_eq!(
        serde_urlencoded::from_str::<ChangeName>(&query).unwrap(),
        name
    );
    assert_eq!(
        serde_urlencoded::from_str::<ChangeName>(
            "repository=example.com%2Facme%2Fwidgets&branch=feature%2Fone"
        )
        .unwrap()
        .unread,
        Unread::Pushed,
        "a query that names no head counts the pushed one"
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
        state: ChangeContent {
            summary: summary(),
            content: PullRequestContent::default(),
            heads: heads(),
            state: Some(ReadState::Unread {
                new: Some(NEW_COMMITS),
            }),
            last_verdict: None,
            files: files(),
            threads: threads(),
        },
    });

    assert_eq!(
        round_trip(&snapshot),
        json!({
            "message": "snapshot",
            "run": RUN,
            "revision": 3,
            "state": with(
                summary_json(),
                json!({
                    "content": { "state": "no-pull-request", "last": null },
                    "heads": heads_json(),
                    "state": "unread",
                    "new": NEW_COMMITS,
                    "files": files_json(),
                    "threads": threads_json(),
                })
            ),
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
        json!({
            "base": null,
            "pull_request": null,
            "stack": null,
            "stack_changes": [],
            "forge": null,
            "content": { "state": "no-pull-request", "last": null },
            "heads": { "local": null, "pushed": null },
            "files": { "state": "no-pull-request" },
            "threads": { "state": "loading" },
        })
    );
}

#[test]
fn the_files_of_a_change_say_how_they_stand_by_their_state_key() {
    let files_changed = |files: ChangeFiles| {
        let message: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
            revision: Revision::new(4),
            change: ContentChange::FilesChanged(files),
        });
        round_trip(&message)["change"].clone()
    };

    assert_eq!(
        files_changed(files()),
        with(json!({ "change": "files-changed" }), files_json())
    );
    assert_eq!(
        files_changed(ChangeFiles::Fetching { head: HEAD.into() }),
        json!({ "change": "files-changed", "state": "fetching", "head": HEAD })
    );
    assert_eq!(
        files_changed(ChangeFiles::NoPullRequest),
        json!({ "change": "files-changed", "state": "no-pull-request" })
    );
    assert_eq!(
        files_changed(ChangeFiles::NoBase { head: HEAD.into() }),
        json!({ "change": "files-changed", "state": "no-base", "head": HEAD })
    );
    assert_eq!(
        files_changed(ChangeFiles::TooLarge { head: HEAD.into() }),
        json!({ "change": "files-changed", "state": "too-large", "head": HEAD })
    );
    let reasons = [
        (FetchFailure::Unreachable, "unreachable"),
        (FetchFailure::NoLogin, "no-login"),
        (FetchFailure::RefNotFound, "ref-not-found"),
        (FetchFailure::HeadNotFound, "head-not-found"),
        (FetchFailure::NotConfigured, "not-configured"),
        (FetchFailure::NoMergeBase, "no-merge-base"),
        (FetchFailure::Failed, "failed"),
        (FetchFailure::SwitchedOff, "switched-off"),
    ];
    for (reason, word) in reasons {
        assert_eq!(
            files_changed(ChangeFiles::Unavailable {
                head: HEAD.into(),
                reason,
            }),
            json!({ "change": "files-changed", "state": "unavailable", "head": HEAD, "reason": word })
        );
    }
}

#[test]
fn how_i_stand_with_the_files_of_a_head_comes_without_them_and_replaces_what_was_said_of_them() {
    let run = |start, count| LineRange { start, count };
    let marks = FileMarks {
        since: SinceSeen::Compared {
            files: vec![
                FileSince::Same,
                FileSince::New {
                    added: vec![run(4, 1), run(9, 3)],
                    removed: Vec::new(),
                },
            ],
            left: vec!["docs/gone.md".into()],
        },
        viewed: Vec::new(),
    };
    let marked = |head: &str, base: &str| {
        ContentChange::FilesMarked(FilesMarked {
            fetched_at: None,
            head: head.into(),
            base: base.into(),
            marks: marks.clone(),
        })
    };

    let said = |change: ContentChange| {
        let message: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
            revision: Revision::new(4),
            change,
        });
        round_trip(&message)["change"].clone()
    };

    assert_eq!(
        said(marked(HEAD, MERGE_BASE)),
        json!({
            "change": "files-marked",
            "head": HEAD,
            "base": MERGE_BASE,
            "since": {
                "state": "compared",
                "files": [
                    { "state": "same" },
                    {
                        "state": "new",
                        "added": [{ "start": 4, "count": 1 }, { "start": 9, "count": 3 }],
                        "removed": [],
                    },
                ],
                "left": ["docs/gone.md"],
            },
            "viewed": [],
        })
    );
    let at_a_moment = said(ContentChange::FilesMarked(FilesMarked {
        head: HEAD.into(),
        base: MERGE_BASE.into(),
        fetched_at: Some("2026-11-28T09:14:02Z".parse().unwrap()),
        marks: FileMarks::default(),
    }));
    assert_eq!(at_a_moment["fetched_at"], "2026-11-28T09:14:02Z");
    let all_new = [
        (SinceSeen::NeverSeen, "never-seen"),
        (SinceSeen::Lost, "lost"),
    ];
    for (since, word) in all_new {
        let marked = FilesMarked {
            fetched_at: None,
            head: HEAD.into(),
            base: MERGE_BASE.into(),
            marks: FileMarks {
                since,
                viewed: Vec::new(),
            },
        };
        let since = &said(ContentChange::FilesMarked(marked))["since"];
        assert_eq!(*since, json!({ "state": word }));
    }

    let mut content = ChangeContent {
        files: files(),
        ..ChangeContent::default()
    };
    for of_other_files in [marked(MERGE_BASE, MERGE_BASE), marked(HEAD, HEAD)] {
        content.apply(of_other_files);
        assert_eq!(content.files, files());
    }
    content.apply(marked(HEAD, MERGE_BASE));
    let ChangeFiles::Ready(held) = content.files else {
        panic!("they stay");
    };
    assert_eq!(held.marks, marks);
    assert_eq!(held.files.len(), 1);
}

#[test]
fn what_became_of_a_file_is_named_in_words_and_only_a_moved_or_copied_one_has_an_old_path() {
    let words = [
        (FileStatus::Added, "added"),
        (FileStatus::Deleted, "deleted"),
        (FileStatus::Modified, "modified"),
        (FileStatus::Renamed, "renamed"),
        (FileStatus::Copied, "copied"),
    ];
    for (status, word) in words {
        assert_eq!(serde_json::to_value(status).unwrap(), json!(word));
    }
    let added = ChangedFile {
        path: "NOTES.md".into(),
        old_path: None,
        status: FileStatus::Added,
        binary: true,
        added: 0,
        removed: 0,
        patch: "diff --git a/NOTES.md b/NOTES.md\n".into(),
    };
    assert_eq!(
        serde_json::to_value(&added).unwrap(),
        json!({
            "path": "NOTES.md",
            "old_path": null,
            "status": "added",
            "binary": true,
            "added": 0,
            "removed": 0,
            "patch": "diff --git a/NOTES.md b/NOTES.md\n",
        })
    );
}

fn last_verdict() -> LastVerdict {
    LastVerdict {
        verdict: Verdict::Approve,
        head: "1".repeat(40),
        at: "2026-11-30T09:00:00Z".parse().unwrap(),
        since: SinceVerdict::Nothing,
    }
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
    let heads_changed: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(6),
        change: ContentChange::HeadsChanged(HeadsNow {
            heads: heads(),
            state: Some(ReadState::Read),
            last_verdict: Some(last_verdict()),
        }),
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
    assert_eq!(
        round_trip(&heads_changed),
        json!({
            "message": "change",
            "revision": 6,
            "change": {
                "change": "heads-changed",
                "heads": heads_json(),
                "state": "read",
                "last_verdict": {
                    "verdict": "approve",
                    "head": last_verdict().head,
                    "at": last_verdict().at,
                    "since": "nothing",
                },
            },
        })
    );
}

#[test]
fn a_last_verdict_in_words_that_a_client_does_not_know_is_missing_and_the_rest_is_read() {
    let known = json!({
        "verdict": "approve",
        "head": last_verdict().head,
        "at": last_verdict().at,
        "since": "nothing",
    });
    let read = |last: &serde_json::Value| {
        let json = json!({ "heads": heads_json(), "state": "read", "last_verdict": last });
        let now: HeadsNow = serde_json::from_value(json).unwrap();
        assert_eq!((now.heads, now.state), (heads(), Some(ReadState::Read)));
        now.last_verdict
    };
    assert_eq!(read(&known), Some(last_verdict()));
    for (key, word) in [("verdict", "dismiss"), ("since", "a-new-base")] {
        let mut later = known.clone();
        later[key] = word.into();
        assert_eq!(read(&later), None, "{key}");
    }
}

#[test]
fn a_change_whose_forge_is_of_a_kind_that_is_not_known_is_read() {
    let mut from_a_newer_daemon = summary_json();
    from_a_newer_daemon["forge"]["kind"] = "calendar".into();

    let read: ChangeSummary = serde_json::from_value(from_a_newer_daemon).unwrap();

    assert_eq!(read.stack_changes, summary().stack_changes);
    assert!(!read.forge.unwrap().is_forge());
}

#[test]
fn applying_a_change_replaces_its_part_and_a_change_that_left_holds_nothing() {
    let mut content = ChangeContent::default();

    content.apply(ContentChange::PullRequestChanged(Box::new(summary())));
    content.apply(ContentChange::FilesChanged(files()));
    content.apply(ContentChange::HeadsChanged(HeadsNow {
        heads: heads(),
        state: Some(ReadState::Read),
        last_verdict: Some(last_verdict()),
    }));
    content.apply(ContentChange::ThreadsChanged { threads: threads() });
    let whole = ChangeContent {
        summary: summary(),
        content: PullRequestContent::default(),
        heads: heads(),
        state: Some(ReadState::Read),
        last_verdict: Some(last_verdict()),
        files: files(),
        threads: threads(),
    };
    assert_eq!(content, whole);
    content.apply(ContentChange::PullRequestChanged(Box::new(summary())));
    content.apply(ContentChange::FilesChanged(files()));
    assert_eq!(content, whole);

    content.apply(ContentChange::Left);
    assert_eq!(content, ChangeContent::default());
}

#[test]
fn what_i_wrote_says_by_its_state_key_whether_it_is_there_and_where_each_thread_is() {
    let threads_changed: ChangeMessage = StreamMessage::Change(komrade_control_api::Change {
        revision: Revision::new(7),
        change: ContentChange::ThreadsChanged { threads: threads() },
    });
    assert_eq!(
        round_trip(&threads_changed),
        json!({
            "message": "change",
            "revision": 7,
            "change": { "change": "threads-changed", "threads": threads_json() },
        })
    );
    for (threads, state) in [
        (Threads::Loading, "loading"),
        (Threads::NotRead, "not-read"),
    ] {
        assert_eq!(
            serde_json::to_value(threads).unwrap(),
            json!({ "state": state })
        );
    }
    let path = || "a.rs".to_owned();
    for (sits, written) in [
        (
            Sits::Outdated { path: path() },
            json!({ "state": "outdated", "path": "a.rs" }),
        ),
        (
            Sits::Gone { path: path() },
            json!({ "state": "gone", "path": "a.rs" }),
        ),
        (Sits::NotKnown, json!({ "state": "not-known" })),
    ] {
        assert_eq!(serde_json::to_value(sits).unwrap(), written);
    }
}
