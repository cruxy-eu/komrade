//! The JSON of every operation of review, its answer and its error, and of every message of its live stream.

use std::collections::BTreeSet;

use chrono::TimeZone;
use komrade_control_api::Subject;
use komrade_control_api::{
    AnyOperation, Change, Operation, OperationRequest, Revision, RunId, Snapshot, StreamMessage,
};
use komrade_kernel::{ItemNumber, Repository, SessionId};
use komrade_review_api::{
    AddComment, Adoption, Attachment, BranchToCheck, CanMerge, CanMergeError, ChangeComment,
    Changed, CheckPullRequests, CheckPullRequestsError, CheckedBranch, CheckedPullRequest,
    CheckoutAt, Checks, ChecksAtMerge, Concern, CountedInbox, DeleteComment, DraftError,
    EndSending, FailedChecks, FileAtHead, FileText, FinishReview, FinishedReview, ForgeError,
    Group, Inbox, InboxChange, InboxName, ItemText, LastVerdict, Looked, MarkError, MarkMoves,
    MarkRead, MarkSeen, MarkSeenError, MarkUnread, MarkViewed, MarkViewedError, MarkedRead, Merge,
    MergeError, MergeMethod, MergeStands, Mergeable, MergedDetails, PullRequest, ReadFile,
    ReadFileError, ReadItemText, ReadItemTextError, ReadState, Refresh, RefreshError, ReopenThread,
    ReplyToThread, ResolveThread, ResolvedBy, RestoreComment, Review, ReviewAsText,
    ReviewOperation, ReviewedDiff, ReviewsAtMerge, Row, Says, SeenMark, Sending, SendingEnded,
    SinceVerdict, Source, SourceKind, SourceStatus, StampKind, Stands, StopsMerge,
    TakeCommentsToSend, Thread, Timestamp, UnmarkSeen, UnmarkViewed, UnmergedState, Unread,
    Verdict, ViewState, WrittenText,
};
use serde_json::{Value, json};

const WIDGETS: &str = "example.com/acme/widgets";
const FORGE: &str = "example.com";
const PROJECT: &str = "project:acme/widgets";
const NOTES: &str = "notes";
const SESSION: &str = "a1b2c3d4";
const SESSION_NAME: &str = "widgets/one";
const STACK: &str = "stack-7";
const HEAD: &str = "1111111111111111111111111111111111111111";
/// The commit that a head is compared with.
const MERGE_BASE: &str = "0000000000000000000000000000000000000000";
const NINE_O_CLOCK: &str = "2026-11-30T09:00:00Z";
const RUN: &str = "9f86d081884c7d65";
const NEW_COMMITS: u32 = 2;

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
        code: None,
        title: format!("the change of {branch}"),
        author: "someone".into(),
        draft,
        head_commit: HEAD.into(),
        checks: Some(Checks {
            passed: 3,
            failed: 0,
            running: 1,
        }),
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

#[test]
fn checks_that_a_forge_did_not_say_are_null() {
    let pull_request = PullRequest {
        checks: None,
        ..pull_request(4, "feature/login", false)
    };
    let mut json = pull_request_json(4, "feature/login", false);
    json["checks"] = Value::Null;

    assert_eq!(serde_json::to_value(&pull_request).unwrap(), json);
    let read: PullRequest = serde_json::from_value(json).unwrap();
    assert_eq!(read, pull_request);
}

/// The sessions, which stated their rows at nine, and the forge of `example.com`, which has said nothing.
fn sources() -> Vec<Source> {
    vec![
        Source {
            id: "sessions".into(),
            title: "Sessions".into(),
            kind: SourceKind::Rows {
                looked: Looked::Everywhere,
            },
            status: SourceStatus::Current { at: nine_o_clock() },
        },
        Source {
            id: FORGE.into(),
            title: "Example".into(),
            kind: SourceKind::Forge,
            status: SourceStatus::Waiting,
        },
    ]
}

fn sources_json() -> Value {
    json!([
        {
            "id": "sessions",
            "title": "Sessions",
            "kind": "rows",
            "looked": "everywhere",
            "status": { "status": "current", "at": NINE_O_CLOCK },
        },
        {
            "id": FORGE,
            "title": "Example",
            "kind": "forge",
            "status": { "status": "waiting" },
        },
    ])
}

#[test]
fn a_source_of_rows_says_when_it_still_looks_and_when_a_place_cannot_be_read() {
    for (looked, says) in [
        (Looked::NotEverywhere, "not-everywhere"),
        (Looked::WhereItCould, "where-it-could"),
    ] {
        let source = Source {
            kind: SourceKind::Rows { looked },
            ..sources().remove(0)
        };
        assert_eq!(
            round_trip(&source),
            json!({
                "id": "sessions",
                "title": "Sessions",
                "kind": "rows",
                "looked": says,
                "status": { "status": "current", "at": NINE_O_CLOCK },
            })
        );
    }
}

#[test]
fn a_source_of_a_kind_that_is_not_known_is_no_forge_and_the_inbox_is_read() {
    let mut from_a_newer_daemon = json!({ "sources": sources_json(), "groups": [] });
    from_a_newer_daemon["sources"][0]["kind"] = "calendar".into();

    let inbox: Inbox = serde_json::from_value(from_a_newer_daemon).unwrap();

    let forges = inbox.sources.iter().map(Source::is_forge);
    assert_eq!(forges.collect::<Vec<_>>(), [false, true]);
}

/// The group of a project with one row: the worktree of a session on `feature/one`, unread with two new commits,
/// with its pull request and its place in the stack that its forge keeps, and under it the branch that is stacked
/// on it, which I read, and which has a badge, its branch, and a place that review counted.
fn widgets() -> Group {
    Group {
        id: PROJECT.into(),
        title: Some("acme/widgets".into()),
        rows: vec![Row {
            id: "worktree:/work/widgets/one".into(),
            title: "one".into(),
            full_title: None,
            folders: Vec::new(),
            state: Some(ReadState::Unread {
                new: Some(NEW_COMMITS),
            }),
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: vec![
                Attachment::Worktree {
                    path: "/work/widgets/one".into(),
                },
                Attachment::Session {
                    id: SessionId::from(SESSION),
                    name: Some(SESSION_NAME.into()),
                },
                Attachment::Branch {
                    repository: repository(WIDGETS),
                    branch: "feature/one".into(),
                    base: Some("main".into()),
                },
                Attachment::PullRequest(pull_request(1, "feature/one", true)),
                Attachment::Stack {
                    position: 1,
                    size: 2,
                    id: Some(STACK.into()),
                },
            ],
            children: vec![Row {
                id: "worktree:/work/widgets/one/feature/two".into(),
                title: "feature/two".into(),
                full_title: None,
                folders: Vec::new(),
                state: Some(ReadState::Read),
                answered: 0,
                last_verdict: None,
                adoption: None,
                can_join: Vec::new(),
                badges: vec!["new".into()],
                attachments: vec![
                    Attachment::Branch {
                        repository: repository(WIDGETS),
                        branch: "feature/two".into(),
                        base: Some("feature/one".into()),
                    },
                    Attachment::Stack {
                        position: 2,
                        size: 2,
                        id: None,
                    },
                ],
                children: Vec::new(),
                changed_at: None,
            }],
            changed_at: Some(nine_o_clock()),
        }],
    }
}

fn widgets_json() -> Value {
    json!({
        "id": PROJECT,
        "title": "acme/widgets",
        "rows": [{
            "id": "worktree:/work/widgets/one",
            "title": "one",
            "state": "unread",
            "new": NEW_COMMITS,
            "badges": [],
            "attachments": [
                { "kind": "worktree", "path": "/work/widgets/one" },
                { "kind": "session", "id": SESSION, "name": SESSION_NAME },
                {
                    "kind": "branch",
                    "repository": WIDGETS,
                    "branch": "feature/one",
                    "base": "main",
                },
                pull_request_attachment_json(1, "feature/one", true),
                { "kind": "stack", "position": 1, "size": 2, "id": STACK },
            ],
            "children": [{
                "id": "worktree:/work/widgets/one/feature/two",
                "title": "feature/two",
                "state": "read",
                "badges": ["new"],
                "attachments": [
                    {
                        "kind": "branch",
                        "repository": WIDGETS,
                        "branch": "feature/two",
                        "base": "feature/one",
                    },
                    { "kind": "stack", "position": 2, "size": 2, "id": null },
                ],
                "children": [],
            }],
            "changed_at": NINE_O_CLOCK,
        }],
    })
}

fn pull_request_attachment_json(number: u64, branch: &str, draft: bool) -> Value {
    let mut attachment = pull_request_json(number, branch, draft);
    attachment["kind"] = json!("pull-request");
    attachment
}

#[test]
fn a_row_says_which_repositories_can_join_its_workspace_and_nothing_when_none_can() {
    let with_none = notes().rows.remove(0);
    let row = Row {
        can_join: vec![repository(WIDGETS)],
        ..with_none.clone()
    };

    let json = serde_json::to_value(&row).unwrap();

    assert_eq!(json["can_join"], json!([WIDGETS]));
    assert_eq!(serde_json::from_value::<Row>(json).unwrap(), row);
    let json = serde_json::to_value(&with_none).unwrap();
    assert!(json.get("can_join").is_none(), "{json}");
}

#[test]
fn a_row_says_that_its_worktree_is_not_adopted_and_nothing_otherwise() {
    let with_nothing = notes().rows.remove(0);
    let not_adopted = Row {
        adoption: Some(Adoption::NotAdopted),
        ..with_nothing.clone()
    };
    let json = json!({
        "id": "note:1",
        "title": "read me",
        "badges": [],
        "attachments": [],
        "children": [],
    });
    let mut json_not_adopted = json.clone();
    json_not_adopted["adoption"] = json!("not-adopted");
    let mut json_from_a_later_daemon = json.clone();
    json_from_a_later_daemon["adoption"] = json!("on-its-way");

    assert_eq!(
        serde_json::from_value::<Row>(json_from_a_later_daemon).unwrap(),
        with_nothing
    );

    for (row, json) in [(with_nothing, json), (not_adopted, json_not_adopted)] {
        assert_eq!(serde_json::to_value(&row).unwrap(), json);
        assert_eq!(serde_json::from_value::<Row>(json).unwrap(), row);
    }
}

#[test]
fn a_pull_request_carries_the_code_of_its_repository_only_when_it_has_one() {
    let with_none = Attachment::PullRequest(pull_request(13, "feature/one", false));
    let with_a_code = Attachment::PullRequest(PullRequest {
        code: Some("wp".parse().unwrap()),
        ..pull_request(13, "feature/one", false)
    });
    let json = pull_request_attachment_json(13, "feature/one", false);
    let mut json_with_a_code = json.clone();
    json_with_a_code["code"] = json!("wp");

    for (attachment, json) in [(with_none, json), (with_a_code, json_with_a_code)] {
        assert_eq!(serde_json::to_value(&attachment).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<Attachment>(json).unwrap(),
            attachment
        );
    }
}

/// A group with no title, of one row that has a name and a title and nothing else.
fn notes() -> Group {
    Group {
        id: NOTES.into(),
        title: None,
        rows: vec![Row {
            id: "note:1".into(),
            title: "read me".into(),
            full_title: None,
            folders: Vec::new(),
            state: None,
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: Vec::new(),
            children: Vec::new(),
            changed_at: None,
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
        ReviewOperation::MarkRead(_) => MarkRead::NAME,
        ReviewOperation::MarkUnread(_) => MarkUnread::NAME,
        ReviewOperation::MarkSeen(_) => MarkSeen::NAME,
        ReviewOperation::UnmarkSeen(_) => UnmarkSeen::NAME,
        ReviewOperation::MarkViewed(_) => MarkViewed::NAME,
        ReviewOperation::UnmarkViewed(_) => UnmarkViewed::NAME,
        ReviewOperation::CheckPullRequests(_) => CheckPullRequests::NAME,
        ReviewOperation::ReadItemText(_) => ReadItemText::NAME,
        ReviewOperation::ReadFile(_) => ReadFile::NAME,
        ReviewOperation::CanMerge(_) => CanMerge::NAME,
        ReviewOperation::Merge(_) => Merge::NAME,
        ReviewOperation::AddComment(_) => AddComment::NAME,
        ReviewOperation::ChangeComment(_) => ChangeComment::NAME,
        ReviewOperation::DeleteComment(_) => DeleteComment::NAME,
        ReviewOperation::RestoreComment(_) => RestoreComment::NAME,
        ReviewOperation::ReplyToThread(_) => ReplyToThread::NAME,
        ReviewOperation::ResolveThread(_) => ResolveThread::NAME,
        ReviewOperation::ReopenThread(_) => ReopenThread::NAME,
        ReviewOperation::TakeCommentsToSend(_) => TakeCommentsToSend::NAME,
        ReviewOperation::EndSending(_) => EndSending::NAME,
        ReviewOperation::FinishReview(_) => FinishReview::NAME,
        ReviewOperation::ReviewAsText(_) => ReviewAsText::NAME,
    }
}

mod common;

use common::{thread, thread_json};

/// The JSON of each operation on what I write, as a client sends it.
fn draft_json(name: &str) -> Value {
    let what = match name {
        AddComment::NAME => json!({
            "head": HEAD,
            "path": "a.rs",
            "place": { "old": { "start": 2, "count": 3 }, "new": { "start": 4, "count": 1, "columns": { "first": 2, "last": 6 } } },
            "says": { "stamp": "prove-it", "words": { "text": "on a slow line", "given": "typed" } },
            "saw": { "there": "comment", "comment": 6, "says": { "stamp": "bad" } },
        }),
        ChangeComment::NAME => {
            json!({ "comment": 5, "says": { "stamp": "overdone" }, "saw": { "stamp": "bad" } })
        }
        DeleteComment::NAME => json!({ "comment": 5, "saw": { "stamp": "bad" } }),
        RestoreComment::NAME => json!({
            "thread": thread_json(&json!({ "state": "not-sent" })),
            "saw": { "there": "nothing" },
        }),
        ReplyToThread::NAME => {
            json!({ "comment": 5, "words": { "text": "It is not.", "given": "typed" } })
        }
        ResolveThread::NAME => json!({ "comment": 5 }),
        ReopenThread::NAME => json!({
            "thread": 4,
            "saw": { "there": "comment", "comment": 6, "says": { "stamp": "bad" } },
        }),
        TakeCommentsToSend::NAME => {
            json!({ "request": "r-00000001", "address": "claude@widgets/one" })
        }
        EndSending::NAME => {
            json!({ "request": "r-00000001", "ended": { "how": "sent", "message": "msg-7f3a9c-813" } })
        }
        FinishReview::NAME => json!({
            "request": "r-00000001",
            "verdict": "request-changes",
            "words": { "text": "Not yet.", "given": "typed" },
            "head": HEAD,
            "base": MERGE_BASE,
        }),
        ReviewAsText::NAME => json!({ "review": 2 }),
        other => panic!("{other} is no operation on what I write"),
    };
    let mut operation =
        json!({ "operation": name, "repository": WIDGETS, "branch": "feature/one" });
    let what = what.as_object().unwrap().clone();
    operation.as_object_mut().unwrap().extend(what);
    operation
}

#[test]
fn a_finished_review_says_whether_its_diff_is_kept() {
    for (diff, json) in [
        (ReviewedDiff::Kept, json!({ "state": "kept" })),
        (
            ReviewedDiff::TooLarge { most_bytes: 20 },
            json!({ "state": "too-large", "most_bytes": 20 }),
        ),
    ] {
        let review = FinishedReview {
            review: 2,
            verdict: Verdict::Approve,
            head: HEAD.into(),
            at: nine_o_clock(),
            diff,
        };
        let expected = json!({
            "review": 2,
            "verdict": "approve",
            "head": HEAD,
            "at": NINE_O_CLOCK,
            "diff": json,
        });
        assert_eq!(round_trip(&review), expected);
    }
}

#[test]
fn my_last_verdict_says_what_came_after_it() {
    for (verdict, since, called, more) in [
        (
            Verdict::Comment,
            SinceVerdict::Nothing,
            "comment",
            json!({ "since": "nothing" }),
        ),
        (
            Verdict::Approve,
            SinceVerdict::Commits { new: Some(2) },
            "approve",
            json!({ "since": "commits", "new": 2 }),
        ),
        (
            Verdict::RequestChanges,
            SinceVerdict::Commits { new: None },
            "request-changes",
            json!({ "since": "commits" }),
        ),
    ] {
        let last = LastVerdict {
            verdict,
            head: HEAD.into(),
            at: nine_o_clock(),
            since,
        };
        let mut expected = json!({ "verdict": called, "head": HEAD, "at": NINE_O_CLOCK });
        let more = more.as_object().unwrap().clone();
        expected.as_object_mut().unwrap().extend(more);
        assert_eq!(round_trip(&last), expected);
    }
}

#[test]
fn a_row_stays_when_a_client_does_not_know_the_verdict_on_it() {
    let mut json = widgets_json();
    json["rows"][0]["last_verdict"] = json!({
        "verdict": "dismiss",
        "head": HEAD,
        "at": NINE_O_CLOCK,
        "since": "nothing",
    });
    let read: Group = serde_json::from_value(json).unwrap();
    assert_eq!(read, widgets(), "with no verdict on it");
}

#[test]
fn a_suggestion_travels_as_its_lines_and_its_debug_does_not_say_them() {
    let json = json!({ "suggestion": ["    let a = 1;", ""] });
    let says: Says = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(&says).unwrap(), json);
    assert!(!format!("{says:?}").contains("let a"));
}

#[test]
fn a_reply_of_somebody_that_this_client_does_not_know_is_still_read() {
    let reply = json!({
        "number": 9,
        "by": { "who": "linter", "rule": { "name": "unused" } },
        "words": { "text": "It is unused.", "given": "typed" },
        "at": "2026-12-29T14:02:11Z",
    });
    let read: komrade_review_api::Reply = serde_json::from_value(reply).unwrap();
    assert_eq!(read.by, komrade_review_api::ReplyBy::Unknown);
}

#[test]
fn a_row_says_how_many_threads_were_answered_and_nothing_when_there_is_none() {
    let mut row = widgets().rows.remove(0);
    let none = serde_json::to_value(&row).unwrap();
    assert_eq!(none.get("answered"), None);
    assert_eq!(serde_json::from_value::<Row>(none).unwrap(), row);

    row.answered = 2;
    let two = serde_json::to_value(&row).unwrap();
    assert_eq!(two["answered"], 2);
    assert_eq!(serde_json::from_value::<Row>(two).unwrap(), row);
}

/// The operation `O` as it is written, which is its [`draft_json`].
fn draft_operation<O>() -> String
where
    O: Operation + serde::Serialize + serde::de::DeserializeOwned,
{
    let json = draft_json(O::NAME);
    let read: O = serde_json::from_value(json.clone()).unwrap();
    let written = serde_json::to_value(OperationRequest::new(&read)).unwrap();
    assert_eq!(written, json);
    written.to_string()
}

fn mark_read() -> MarkRead {
    MarkRead {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        head: HEAD.into(),
        moves: MarkMoves::Forward,
    }
}

fn mark_seen() -> MarkSeen {
    MarkSeen {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        head: HEAD.into(),
        base: MERGE_BASE.into(),
    }
}

fn unmark_seen() -> UnmarkSeen {
    UnmarkSeen {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
    }
}

fn mark_viewed() -> MarkViewed {
    MarkViewed {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        head: HEAD.into(),
        base: MERGE_BASE.into(),
        path: "src/lib.rs".into(),
    }
}

fn unmark_viewed() -> UnmarkViewed {
    UnmarkViewed {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        path: "src/lib.rs".into(),
    }
}

fn mark_unread() -> MarkUnread {
    MarkUnread {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        from: None,
    }
}

fn read_item_text() -> ReadItemText {
    ReadItemText {
        repository: repository(WIDGETS),
        number: ItemNumber::new(88).unwrap(),
    }
}

fn read_file() -> ReadFile {
    ReadFile {
        repository: repository(WIDGETS),
        head: HEAD.into(),
        path: "src/lib.rs".into(),
    }
}

fn merge() -> Merge {
    Merge {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
        head: HEAD.into(),
        base: "main".into(),
        method: MergeMethod::Squash,
        checks: ChecksAtMerge::Failed(failed()),
        reviews: ReviewsAtMerge::NoneAgainst,
    }
}

fn failed() -> FailedChecks {
    FailedChecks {
        named: vec!["CI / test (push)".into()],
        unnamed: 2,
    }
}

fn can_merge() -> CanMerge {
    CanMerge {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
    }
}

fn check_pull_requests() -> CheckPullRequests {
    CheckPullRequests {
        branches: vec![BranchToCheck {
            repository: repository(WIDGETS),
            branch: "feature/one".into(),
        }],
    }
}

#[test]
fn every_operation_reads_as_its_variant_and_every_variant_is_named() {
    let every_operation = [
        (
            Refresh::NAME,
            serde_json::to_string(&OperationRequest::new(&Refresh::default())).unwrap(),
        ),
        (
            MarkRead::NAME,
            serde_json::to_string(&OperationRequest::new(&mark_read())).unwrap(),
        ),
        (
            MarkUnread::NAME,
            serde_json::to_string(&OperationRequest::new(&mark_unread())).unwrap(),
        ),
        (
            MarkSeen::NAME,
            serde_json::to_string(&OperationRequest::new(&mark_seen())).unwrap(),
        ),
        (
            UnmarkSeen::NAME,
            serde_json::to_string(&OperationRequest::new(&unmark_seen())).unwrap(),
        ),
        (
            MarkViewed::NAME,
            serde_json::to_string(&OperationRequest::new(&mark_viewed())).unwrap(),
        ),
        (
            UnmarkViewed::NAME,
            serde_json::to_string(&OperationRequest::new(&unmark_viewed())).unwrap(),
        ),
        (
            CheckPullRequests::NAME,
            serde_json::to_string(&OperationRequest::new(&check_pull_requests())).unwrap(),
        ),
        (
            ReadItemText::NAME,
            serde_json::to_string(&OperationRequest::new(&read_item_text())).unwrap(),
        ),
        (
            ReadFile::NAME,
            serde_json::to_string(&OperationRequest::new(&read_file())).unwrap(),
        ),
        (
            CanMerge::NAME,
            serde_json::to_string(&OperationRequest::new(&can_merge())).unwrap(),
        ),
        (
            Merge::NAME,
            serde_json::to_string(&OperationRequest::new(&merge())).unwrap(),
        ),
        (AddComment::NAME, draft_operation::<AddComment>()),
        (ChangeComment::NAME, draft_operation::<ChangeComment>()),
        (DeleteComment::NAME, draft_operation::<DeleteComment>()),
        (RestoreComment::NAME, draft_operation::<RestoreComment>()),
        (ReplyToThread::NAME, draft_operation::<ReplyToThread>()),
        (ResolveThread::NAME, draft_operation::<ResolveThread>()),
        (ReopenThread::NAME, draft_operation::<ReopenThread>()),
        (
            TakeCommentsToSend::NAME,
            draft_operation::<TakeCommentsToSend>(),
        ),
        (EndSending::NAME, draft_operation::<EndSending>()),
        (FinishReview::NAME, draft_operation::<FinishReview>()),
        (ReviewAsText::NAME, draft_operation::<ReviewAsText>()),
    ];

    for (sent, body) in &every_operation {
        let read: ReviewOperation = serde_json::from_str(body).unwrap();
        assert_eq!(name(&read), *sent);
    }
    let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
    assert_eq!(sent, ReviewOperation::NAMES.iter().copied().collect());
}

#[test]
fn a_merge_names_what_was_on_the_screen() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&merge())).unwrap(),
        json!({
            "operation": "merge",
            "repository": WIDGETS,
            "branch": "feature/one",
            "head": HEAD,
            "base": "main",
            "method": "squash",
            "checks": { "is": "failed", "named": ["CI / test (push)"], "unnamed": 2 },
            "reviews": "none-against",
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&can_merge())).unwrap(),
        json!({ "operation": "can-merge", "repository": WIDGETS, "branch": "feature/one" })
    );
    let answer: <Merge as Operation>::Answer = ();
    assert_eq!(serde_json::to_value(answer).unwrap(), Value::Null);
}

#[test]
fn whether_it_can_be_merged_has_a_word_for_each_method_and_each_thing_in_the_way() {
    let mergeable = |method, stands| Mergeable {
        head: HEAD.into(),
        base: "main".into(),
        method,
        stands,
    };
    for (method, name) in [
        (MergeMethod::Merge, "merge"),
        (MergeMethod::Squash, "squash"),
        (MergeMethod::Rebase, "rebase"),
    ] {
        for (checks, says) in [
            (ChecksAtMerge::NoChecks, json!({ "is": "no-checks" })),
            (ChecksAtMerge::Passed, json!({ "is": "passed" })),
            (
                ChecksAtMerge::Failed(failed()),
                json!({ "is": "failed", "named": ["CI / test (push)"], "unnamed": 2 }),
            ),
            (
                ChecksAtMerge::Running(FailedChecks::default()),
                json!({ "is": "running", "named": [], "unnamed": 0 }),
            ),
            (ChecksAtMerge::NotSaid, json!({ "is": "not-said" })),
        ] {
            for (reviews, review) in [
                (ReviewsAtMerge::NoneAgainst, "none-against"),
                (ReviewsAtMerge::ChangesRequested, "changes-requested"),
                (ReviewsAtMerge::NotSaid, "not-said"),
            ] {
                let stands = json!({ "is": "ready", "checks": says, "reviews": review });
                assert_eq!(
                    round_trip(&mergeable(
                        method,
                        MergeStands::Ready {
                            checks: checks.clone(),
                            reviews
                        }
                    )),
                    json!({ "head": HEAD, "base": "main", "method": name, "stands": stands })
                );
            }
        }
    }
    assert_eq!(round_trip(&MergeStands::Merged), json!({ "is": "merged" }));
    for (by, name) in [
        (StopsMerge::Closed, "closed"),
        (StopsMerge::NoRight, "no-right"),
        (StopsMerge::Draft, "draft"),
        (StopsMerge::Conflicts, "conflicts"),
        (StopsMerge::Behind, "behind"),
        (StopsMerge::Queue, "queue"),
        (StopsMerge::ChangesRequested, "changes-requested"),
        (StopsMerge::ReviewMissing, "review-missing"),
        (StopsMerge::ChecksFailed, "checks-failed"),
        (StopsMerge::ChecksRunning, "checks-running"),
        (StopsMerge::Rule, "rule"),
        (StopsMerge::NotKnownYet, "not-known-yet"),
    ] {
        assert_eq!(
            round_trip(&MergeStands::Stopped { by }),
            json!({ "is": "stopped", "by": name })
        );
        assert_eq!(
            round_trip(&MergeError::Stopped { by }),
            json!({ "error": "stopped", "by": name })
        );
    }
    let later: StopsMerge = serde_json::from_value(json!("moon")).unwrap();
    assert_eq!(later, StopsMerge::Unknown);
}

#[test]
fn a_merge_that_did_not_happen_says_why_and_one_that_may_have_says_so() {
    let branch = || "feature/one".to_owned();
    let reason = || "it did not answer".to_owned();
    for (error, json) in [
        (
            MergeError::UnknownChange {
                repository: repository(WIDGETS),
                branch: branch(),
            },
            json!({ "error": "unknown-change", "repository": WIDGETS, "branch": "feature/one" }),
        ),
        (
            MergeError::NoPullRequest {
                repository: repository(WIDGETS),
                branch: branch(),
            },
            json!({ "error": "no-pull-request", "repository": WIDGETS, "branch": "feature/one" }),
        ),
        (
            MergeError::ForgeCannotMerge,
            json!({ "error": "forge-cannot-merge" }),
        ),
        (
            MergeError::AnotherHead {
                head: HEAD.into(),
                now: Some(MERGE_BASE.into()),
            },
            json!({ "error": "another-head", "head": HEAD, "now": MERGE_BASE }),
        ),
        (
            MergeError::AnotherHead {
                head: HEAD.into(),
                now: None,
            },
            json!({ "error": "another-head", "head": HEAD }),
        ),
        (
            MergeError::AnotherBase {
                base: "main".into(),
                now: Some("release".into()),
            },
            json!({ "error": "another-base", "base": "main", "now": "release" }),
        ),
        (
            MergeError::MergedAlready { head: HEAD.into() },
            json!({ "error": "merged-already", "head": HEAD }),
        ),
        (
            MergeError::OtherChecks {
                now: ChecksAtMerge::Failed(failed()),
            },
            json!({ "error": "other-checks", "now": { "is": "failed", "named": ["CI / test (push)"], "unnamed": 2 } }),
        ),
        (
            MergeError::OtherReviews {
                now: ReviewsAtMerge::ChangesRequested,
            },
            json!({ "error": "other-reviews", "now": "changes-requested" }),
        ),
        (
            MergeError::UnknownMethod,
            json!({ "error": "unknown-method" }),
        ),
        (MergeError::OnItsWay, json!({ "error": "on-its-way" })),
        (
            MergeError::Refused { reason: reason() },
            json!({ "error": "refused", "reason": reason() }),
        ),
        (MergeError::SwitchedOff, json!({ "error": "switched-off" })),
        (
            MergeError::NotAnswered { reason: reason() },
            json!({ "error": "not-answered", "reason": reason() }),
        ),
        (
            MergeError::NotKnown { reason: reason() },
            json!({ "error": "not-known", "reason": reason() }),
        ),
        (MergeError::NotYours, json!({ "error": "not-yours" })),
    ] {
        assert_eq!(round_trip(&error), json);
    }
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
fn marks_name_their_change_and_answer_what_was_there_or_null() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&mark_read())).unwrap(),
        json!({ "operation": "mark-read", "repository": WIDGETS, "branch": "feature/one", "head": HEAD, "moves": "forward" })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&mark_unread())).unwrap(),
        json!({ "operation": "mark-unread", "repository": WIDGETS, "branch": "feature/one" })
    );
    let says_nothing = json!({ "repository": WIDGETS, "branch": "feature/one", "head": HEAD });
    assert_eq!(
        serde_json::from_value::<MarkRead>(says_nothing).unwrap(),
        mark_read()
    );
    let went = |was| MarkedRead {
        was,
        is: Some(HEAD.into()),
    };
    let back = MarkRead {
        moves: MarkMoves::From(MERGE_BASE.into()),
        ..mark_read()
    };
    assert_eq!(round_trip(&back)["moves"], json!({ "from": MERGE_BASE }));
    let away = MarkUnread {
        from: Some(HEAD.into()),
        ..mark_unread()
    };
    assert_eq!(round_trip(&away)["from"], json!(HEAD));
    let nowhere = MarkedRead {
        was: None,
        is: None,
    };
    assert_eq!(round_trip(&nowhere), json!({ "was": null, "is": null }));
    let none: <MarkUnread as Operation>::Answer = None;
    assert_eq!(round_trip(&went(None)), json!({ "was": null, "is": HEAD }));
    assert_eq!(
        round_trip(&went(Some(MERGE_BASE.into()))),
        json!({ "was": MERGE_BASE, "is": HEAD })
    );
    assert_eq!(serde_json::to_value(none).unwrap(), Value::Null);

    let error = MarkError::UnknownChange {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
    };
    assert_eq!(
        round_trip(&error),
        json!({ "error": "unknown-change", "repository": WIDGETS, "branch": "feature/one" })
    );
}

#[test]
fn the_seen_mark_is_a_head_with_the_commit_it_was_compared_with() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&mark_seen())).unwrap(),
        json!({
            "operation": "mark-seen",
            "repository": WIDGETS,
            "branch": "feature/one",
            "head": HEAD,
            "base": MERGE_BASE,
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&unmark_seen())).unwrap(),
        json!({ "operation": "unmark-seen", "repository": WIDGETS, "branch": "feature/one" })
    );
    let replaced: <MarkSeen as Operation>::Answer = Some(SeenMark {
        head: HEAD.into(),
        base: MERGE_BASE.into(),
    });
    let none: <UnmarkSeen as Operation>::Answer = None;
    assert_eq!(
        serde_json::to_value(replaced).unwrap(),
        json!({ "head": HEAD, "base": MERGE_BASE })
    );
    assert_eq!(serde_json::to_value(none).unwrap(), Value::Null);

    let unknown = MarkSeenError::UnknownChange {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
    };
    assert_eq!(
        round_trip(&unknown),
        json!({ "error": "unknown-change", "repository": WIDGETS, "branch": "feature/one" })
    );
    let not_held = MarkSeenError::NotHeld { head: HEAD.into() };
    assert_eq!(
        round_trip(&not_held),
        json!({ "error": "not-held", "head": HEAD })
    );
    let not_read = MarkSeenError::NotRead {
        reason: "a lock".into(),
    };
    assert_eq!(
        round_trip(&not_read),
        json!({ "error": "not-read", "reason": "a lock" })
    );
}

#[test]
fn a_viewed_mark_names_its_file_and_answers_how_i_stood_with_it() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&mark_viewed())).unwrap(),
        json!({
            "operation": "mark-viewed",
            "repository": WIDGETS,
            "branch": "feature/one",
            "head": HEAD,
            "base": MERGE_BASE,
            "path": "src/lib.rs",
        })
    );
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&unmark_viewed())).unwrap(),
        json!({
            "operation": "unmark-viewed",
            "repository": WIDGETS,
            "branch": "feature/one",
            "path": "src/lib.rs",
        })
    );
    assert_eq!(round_trip(&ViewState::Viewed), json!("viewed"));
    assert_eq!(round_trip(&ViewState::NotViewed), json!("not-viewed"));

    let unknown = MarkViewedError::UnknownChange {
        repository: repository(WIDGETS),
        branch: "feature/one".into(),
    };
    assert_eq!(
        round_trip(&unknown),
        json!({ "error": "unknown-change", "repository": WIDGETS, "branch": "feature/one" })
    );
    let refused = [
        (MarkViewedError::NoFiles, json!({ "error": "no-files" })),
        (
            MarkViewedError::AnotherHead {
                head: "1".into(),
                now: "2".into(),
            },
            json!({ "error": "another-head", "head": "1", "now": "2" }),
        ),
        (
            MarkViewedError::AnotherBase {
                base: "1".into(),
                now: "2".into(),
            },
            json!({ "error": "another-base", "base": "1", "now": "2" }),
        ),
        (
            MarkViewedError::NoSuchFile {
                path: "src/lib.rs".into(),
            },
            json!({ "error": "no-such-file", "path": "src/lib.rs" }),
        ),
    ];
    for (error, written) in refused {
        assert_eq!(round_trip(&error), written);
    }
}

#[test]
fn the_inbox_is_a_subject_named_by_the_head_that_counts_and_the_pushed_one_when_none_is_named() {
    let local = InboxName {
        unread: Unread::Local,
    };

    assert_eq!(<CountedInbox as Subject>::KIND, "inbox");
    assert_eq!(
        <<CountedInbox as Subject>::Feature as komrade_control_api::Feature>::NAME,
        <Review as komrade_control_api::Feature>::NAME
    );
    assert_eq!(serde_urlencoded::to_string(local).unwrap(), "unread=local");
    assert_eq!(
        serde_urlencoded::from_str::<InboxName>("unread=local").unwrap(),
        local
    );
    assert_eq!(
        serde_urlencoded::from_str::<InboxName>("").unwrap(),
        InboxName {
            unread: Unread::Pushed
        }
    );
    assert!(serde_urlencoded::from_str::<InboxName>("unread=somewhere").is_err());
}

#[test]
fn a_row_with_nothing_to_read_says_no_state_and_an_unread_one_whose_count_is_not_known_no_new() {
    let mut row = widgets().rows.remove(0);
    row.children.clear();
    row.state = None;
    let mut unread = row.clone();
    unread.state = Some(ReadState::Unread { new: None });

    let nothing = round_trip(&row);
    let not_counted = round_trip(&unread);

    assert_eq!(nothing.get("state"), None);
    assert_eq!(nothing.get("new"), None);
    assert_eq!(not_counted.get("state"), Some(&json!("unread")));
    assert_eq!(not_counted.get("new"), None);
}

#[test]
fn an_item_says_the_folders_it_is_in_and_what_it_is_called_alone_and_neither_when_it_has_none() {
    let mut in_folders = notes().rows.remove(0);
    let in_none = round_trip(&in_folders);
    in_folders.folders = vec!["releases".into(), "0.19".into()];
    in_folders.full_title = Some("widgets/releases/0.19/read-me".into());

    assert_eq!(in_none.get("folders"), None);
    assert_eq!(in_none.get("full_title"), None);
    let written = round_trip(&in_folders);
    assert_eq!(written["folders"], json!(["releases", "0.19"]));
    assert_eq!(written["full_title"], "widgets/releases/0.19/read-me");
}

#[test]
fn a_snapshot_holds_the_inbox_with_its_sources_and_each_group_whole() {
    let snapshot: StreamMessage<Inbox, InboxChange> = StreamMessage::Snapshot(Snapshot {
        run: RUN.parse::<RunId>().unwrap(),
        revision: Revision::new(41),
        state: Inbox {
            sources: sources(),
            groups: vec![notes(), widgets()],
        },
    });

    assert_eq!(
        round_trip(&snapshot),
        json!({
            "message": "snapshot",
            "run": RUN,
            "revision": 41,
            "state": {
                "sources": sources_json(),
                "groups": [
                    {
                        "id": NOTES,
                        "title": null,
                        "rows": [{
                            "id": "note:1",
                            "title": "read me",
                            "badges": [],
                            "attachments": [],
                            "children": [],
                        }],
                    },
                    widgets_json(),
                ],
            },
        })
    );
}

#[test]
fn a_change_says_what_the_sources_or_one_group_are_now_or_that_a_group_is_gone() {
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
        change: InboxChange::GroupChanged(widgets()),
    });
    let mut changed_json = widgets_json();
    changed_json["change"] = json!("group-changed");
    assert_eq!(
        round_trip(&changed),
        json!({ "message": "change", "revision": 42, "change": changed_json })
    );

    let removed: StreamMessage<Inbox, InboxChange> = StreamMessage::Change(Change {
        revision: Revision::new(43),
        change: InboxChange::GroupRemoved {
            group: PROJECT.into(),
        },
    });
    assert_eq!(
        round_trip(&removed),
        json!({
            "message": "change",
            "revision": 43,
            "change": { "change": "group-removed", "group": PROJECT },
        })
    );
}

#[test]
fn an_attachment_of_a_kind_that_is_not_known_reads_as_unknown_and_its_row_stays() {
    let from_a_newer_daemon = json!({
        "id": "note:1",
        "title": "read me",
        "badges": [],
        "attachments": [
            { "kind": "issue", "number": 12 },
            { "kind": "worktree", "path": "/work/widgets/one" },
        ],
        "children": [],
    });

    let row: Row = serde_json::from_value(from_a_newer_daemon).unwrap();

    assert_eq!(
        row.attachments,
        [
            Attachment::Unknown,
            Attachment::Worktree {
                path: "/work/widgets/one".into()
            },
        ]
    );
}

#[test]
fn a_merged_pull_request_says_where_the_worktree_is_next_to_it_and_what_is_known_of_it() {
    let bare = Attachment::MergedPullRequest {
        number: 12,
        code: None,
        checkout: CheckoutAt::AnotherCommit,
        details: None,
    };
    let whole = Attachment::MergedPullRequest {
        number: 12,
        code: Some("wd".parse().unwrap()),
        checkout: CheckoutAt::MergedCommit,
        details: Some(MergedDetails {
            title: "add login".into(),
            base: "main".into(),
            url: "https://example.com/acme/widgets/pull/12".into(),
        }),
    };

    for (attachment, json) in [
        (
            bare,
            json!({ "kind": "merged-pull-request", "number": 12, "checkout": "another-commit" }),
        ),
        (
            whole,
            json!({
                "kind": "merged-pull-request",
                "number": 12,
                "code": "wd",
                "checkout": "merged-commit",
                "details": {
                    "title": "add login",
                    "base": "main",
                    "url": "https://example.com/acme/widgets/pull/12",
                },
            }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&attachment).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<Attachment>(json).unwrap(),
            attachment
        );
    }
}

#[test]
fn a_check_names_its_branches_and_answers_how_the_pull_request_of_each_stands() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&check_pull_requests())).unwrap(),
        json!({
            "operation": "check-pull-requests",
            "branches": [{ "repository": WIDGETS, "branch": "feature/one" }],
        })
    );
    let no_answer = ForgeError::Unreachable {
        reason: "timed out".into(),
    };
    let no_program = ForgeError::ProgramMissing {
        program: "gh".into(),
    };
    for (pull_request, json) in [
        (
            CheckedPullRequest::Merged { number: 7 },
            json!({ "state": "merged", "number": 7 }),
        ),
        (
            CheckedPullRequest::Open { number: 8 },
            json!({ "state": "open", "number": 8 }),
        ),
        (
            CheckedPullRequest::Closed { number: 9 },
            json!({ "state": "closed", "number": 9 }),
        ),
        (CheckedPullRequest::None, json!({ "state": "none" })),
        (
            CheckedPullRequest::NotAnswered { error: no_answer },
            json!({
                "state": "not-answered",
                "error": { "error": "unreachable", "reason": "timed out" },
            }),
        ),
        (
            CheckedPullRequest::NotAnswered { error: no_program },
            json!({
                "state": "not-answered",
                "error": { "error": "program-missing", "program": "gh" },
            }),
        ),
        (CheckedPullRequest::NoForge, json!({ "state": "no-forge" })),
    ] {
        let checked = CheckedBranch {
            repository: repository(WIDGETS),
            branch: "feature/one".into(),
            pull_request,
        };
        assert_eq!(
            round_trip(&checked),
            json!({ "repository": WIDGETS, "branch": "feature/one", "pull_request": json })
        );
    }
    let error = CheckPullRequestsError::InvalidBranch {
        branch: "one two".into(),
    };
    assert_eq!(
        round_trip(&error),
        json!({ "error": "invalid-branch", "branch": "one two" })
    );
}

#[test]
fn a_pull_request_that_was_not_merged_says_how_it_stands() {
    let attachment = Attachment::UnmergedPullRequest {
        number: 12,
        code: None,
        state: UnmergedState::Draft,
        title: "try another login".into(),
        base: "main".into(),
        url: "https://example.com/acme/widgets/pull/12".into(),
    };

    assert_eq!(
        round_trip(&attachment),
        json!({
            "kind": "unmerged-pull-request",
            "number": 12,
            "state": "draft",
            "title": "try another login",
            "base": "main",
            "url": "https://example.com/acme/widgets/pull/12",
        })
    );
}

#[test]
fn a_session_from_a_daemon_that_names_none_reads_without_a_name() {
    let from_an_older_daemon = json!({ "kind": "session", "id": SESSION });
    let named_by_none = json!({ "kind": "session", "id": SESSION, "name": null });

    for read in [from_an_older_daemon, named_by_none] {
        assert_eq!(
            serde_json::from_value::<Attachment>(read).unwrap(),
            Attachment::Session {
                id: SessionId::from(SESSION),
                name: None,
            }
        );
    }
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
        groups: vec![notes(), widgets()],
    };
    let mut without_its_child = widgets();
    without_its_child.rows[0].children.clear();
    let mut the_forge_answered = sources();
    the_forge_answered[1].status = SourceStatus::Current { at: nine_o_clock() };
    let after = Inbox {
        sources: the_forge_answered.clone(),
        groups: vec![without_its_child.clone()],
    };

    let changes = before.changes_to(&after);

    assert_eq!(
        changes,
        vec![
            InboxChange::SourcesChanged {
                sources: the_forge_answered
            },
            InboxChange::GroupRemoved {
                group: NOTES.into()
            },
            InboxChange::GroupChanged(without_its_child),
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
fn a_group_that_arrives_takes_its_place_by_its_id() {
    let mut inbox = Inbox {
        sources: sources(),
        groups: vec![widgets()],
    };

    inbox.apply(InboxChange::GroupChanged(notes()));

    let order: Vec<&str> = inbox.groups.iter().map(|group| group.id.as_str()).collect();
    assert_eq!(order, [NOTES, PROJECT]);
}

#[test]
fn applying_the_changes_to_an_inbox_gives_that_inbox_from_an_empty_one() {
    let empty = Inbox::default();
    let next = Inbox {
        sources: sources(),
        groups: vec![notes(), widgets()],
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
            InboxChange::GroupRemoved {
                group: NOTES.into()
            },
            InboxChange::GroupRemoved {
                group: PROJECT.into()
            },
        ]
    );
}

#[test]
fn a_text_is_asked_for_by_its_number_and_answered_as_it_is_or_with_why_there_is_none() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&read_item_text())).unwrap(),
        json!({ "operation": "read-item-text", "repository": WIDGETS, "number": 88 })
    );
    let text = ItemText::new("They stop.\r\n");
    assert_eq!(
        serde_json::to_value(&text).unwrap(),
        json!("They stop.\r\n")
    );
    assert_eq!(format!("{text:?}"), "ItemText(12 bytes)");
    for (error, json) in [
        (
            ReadItemTextError::NoForge {
                repository: repository(WIDGETS),
            },
            json!({ "error": "no-forge", "repository": WIDGETS }),
        ),
        (
            ReadItemTextError::NoItem {
                repository: repository(WIDGETS),
                number: ItemNumber::new(88).unwrap(),
            },
            json!({ "error": "no-item", "repository": WIDGETS, "number": 88 }),
        ),
        (
            ReadItemTextError::SwitchedOff,
            json!({ "error": "switched-off" }),
        ),
        (
            ReadItemTextError::NotAnswered {
                reason: "timed out".into(),
            },
            json!({ "error": "not-answered", "reason": "timed out" }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&error).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<ReadItemTextError>(json).unwrap(),
            error
        );
    }
}

#[test]
fn a_file_is_asked_for_by_its_head_and_its_path_and_answered_by_its_kind() {
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&read_file())).unwrap(),
        json!({ "operation": "read-file", "repository": WIDGETS, "head": HEAD, "path": "src/lib.rs" })
    );
    let text = FileText::new("one\r\ntwo");
    assert_eq!(format!("{text:?}"), "FileText(8 bytes)");
    for (file, json) in [
        (
            FileAtHead::Text { text },
            json!({ "kind": "text", "text": "one\r\ntwo" }),
        ),
        (
            FileAtHead::Binary { bytes: 5120 },
            json!({ "kind": "binary", "bytes": 5120 }),
        ),
        (
            FileAtHead::TooLarge { bytes: 9, most: 8 },
            json!({ "kind": "too-large", "bytes": 9, "most": 8 }),
        ),
        (
            FileAtHead::SymbolicLink {
                target: "../other".into(),
            },
            json!({ "kind": "symbolic-link", "target": "../other" }),
        ),
        (
            FileAtHead::Submodule {
                commit: HEAD.into(),
            },
            json!({ "kind": "submodule", "commit": HEAD }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&file).unwrap(), json);
        assert_eq!(serde_json::from_value::<FileAtHead>(json).unwrap(), file);
    }
    for (error, json) in [
        (
            ReadFileError::NoSuchFile {
                path: "src/lib.rs".into(),
            },
            json!({ "error": "no-such-file", "path": "src/lib.rs" }),
        ),
        (
            ReadFileError::NotHeld { head: HEAD.into() },
            json!({ "error": "not-held", "head": HEAD }),
        ),
        (
            ReadFileError::NotRead {
                reason: "a bad disk".into(),
            },
            json!({ "error": "not-read", "reason": "a bad disk" }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&error).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<ReadFileError>(json).unwrap(),
            error
        );
    }
}

#[test]
fn what_is_done_with_my_comments_answers_with_whole_threads_or_with_what_to_send() {
    let changed = Changed {
        thread: thread(Stands::NotSent),
        before: None,
    };
    let not_sent = thread_json(&json!({ "state": "not-sent" }));
    assert_eq!(round_trip(&changed), json!({ "thread": not_sent }));

    let session = ResolvedBy::Session("a1b2c3d4".into());
    let at = chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap();
    let message = Some("msg-7f3a9c-813".parse().unwrap());
    for (stands, json) in [
        (Stands::OnItsWay, json!({ "state": "on-its-way" })),
        (
            Stands::Sent {
                message: message.clone(),
            },
            json!({ "state": "sent", "message": "msg-7f3a9c-813" }),
        ),
        (
            Stands::Resolved {
                by: session,
                at,
                message,
            },
            json!({
                "state": "resolved",
                "by": { "session": "a1b2c3d4" },
                "at": NINE_O_CLOCK,
                "message": "msg-7f3a9c-813",
            }),
        ),
    ] {
        assert_eq!(round_trip(&stands), json);
    }
    assert_eq!(
        round_trip(&SendingEnded::Sent { message: None }),
        json!({ "how": "sent" })
    );
    assert_eq!(
        round_trip(&SendingEnded::Refused),
        json!({ "how": "refused" })
    );

    let sending = Sending {
        request: "r-00000001".into(),
        address: "claude@widgets/one".parse().unwrap(),
        text: WrittenText::new("5. PUT BACK"),
        comments: vec![5],
        left: 2,
    };
    assert_eq!(
        round_trip(&sending),
        json!({
            "request": "r-00000001",
            "address": "claude@widgets/one",
            "text": "5. PUT BACK",
            "comments": [5],
            "left": 2,
        })
    );
}

#[test]
fn a_stamp_of_a_kind_that_a_client_does_not_know_leaves_the_thread_there() {
    let mut json = thread_json(&json!({ "state": "not-sent" }));
    json["comment"]["stamp"]["kind"] = json!("later");
    let read: Thread = serde_json::from_value(json).unwrap();
    let stamp = read.comment.stamp.unwrap();
    assert_eq!(stamp.kind, StampKind::Unknown);
}

#[test]
fn nothing_that_i_wrote_and_no_code_is_in_what_is_logged() {
    let logged = format!("{:?}", thread(Stands::NotSent));
    for secret in ["the notes are needed", "# Notes", "\"notes\""] {
        assert!(!logged.contains(secret), "{logged}");
    }
}

#[test]
fn whoever_writes_on_a_comment_has_to_name_what_it_saw() {
    fn is_refused_without<O: serde::de::DeserializeOwned + Operation>() {
        let mut json = draft_json(O::NAME);
        json.as_object_mut().unwrap().remove("saw").unwrap();
        assert!(serde_json::from_value::<O>(json).is_err(), "{}", O::NAME);
    }
    is_refused_without::<AddComment>();
    is_refused_without::<ChangeComment>();
    is_refused_without::<DeleteComment>();
    is_refused_without::<RestoreComment>();
    is_refused_without::<ReopenThread>();
}

#[test]
fn why_nothing_was_done_with_my_comments_is_a_word_with_what_it_is_about() {
    for (error, json) in [
        (DraftError::NotYours, json!({ "error": "not-yours" })),
        (DraftError::NotSaved, json!({ "error": "not-saved" })),
        (
            DraftError::AnotherHead {
                head: "1".into(),
                now: "2".into(),
            },
            json!({ "error": "another-head", "head": "1", "now": "2" }),
        ),
        (
            DraftError::OtherHead {
                head: "1".into(),
                now: "2".into(),
            },
            json!({ "error": "other-head", "head": "1", "now": "2" }),
        ),
        (
            DraftError::NoSuchThread { thread: 4 },
            json!({ "error": "no-such-thread", "thread": 4 }),
        ),
        (
            DraftError::IsResolved { comment: 4 },
            json!({ "error": "is-resolved", "comment": 4 }),
        ),
        (
            DraftError::IsAReply { comment: 4 },
            json!({ "error": "is-a-reply", "comment": 4 }),
        ),
        (
            DraftError::SaysAnother { comment: 4 },
            json!({ "error": "says-another", "comment": 4 }),
        ),
        (
            DraftError::ReplyWaits { comment: 4 },
            json!({ "error": "reply-waits", "comment": 4 }),
        ),
        (
            DraftError::IsFinished { comment: 5 },
            json!({ "error": "is-finished", "comment": 5 }),
        ),
        (DraftError::SaysNothing, json!({ "error": "says-nothing" })),
        (
            DraftError::DiffNotRead { head: HEAD.into() },
            json!({ "error": "diff-not-read", "head": HEAD }),
        ),
        (
            DraftError::NoSuchReview { review: 2 },
            json!({ "error": "no-such-review", "review": 2 }),
        ),
        (
            DraftError::NothingWritten,
            json!({ "error": "nothing-written" }),
        ),
        (
            DraftError::CommentGone { comment: 5 },
            json!({ "error": "comment-gone", "comment": 5 }),
        ),
        (
            DraftError::ReplyOnItsWay { comment: 5 },
            json!({ "error": "reply-on-its-way", "comment": 5 }),
        ),
        (
            DraftError::AnswersFull { most: 200_000 },
            json!({ "error": "answers-full", "most": 200_000 }),
        ),
        (
            DraftError::TooManyReplies {
                comment: 4,
                most: 100,
            },
            json!({ "error": "too-many-replies", "comment": 4, "most": 100 }),
        ),
        (
            DraftError::TooLong { most: 1, given: 2 },
            json!({ "error": "too-long", "most": 1, "given": 2 }),
        ),
        (
            DraftError::EndedOtherwise {
                request: "r-00000001".into(),
            },
            json!({ "error": "ended-otherwise", "request": "r-00000001" }),
        ),
    ] {
        assert_eq!(round_trip(&error), json);
    }
}

#[test]
fn why_it_is_not_said_whether_a_pull_request_can_be_merged_is_a_case_each() {
    let repository = || WIDGETS.parse::<Repository>().unwrap();
    let branch = || "feature/one".to_owned();
    for (error, json) in [
        (
            CanMergeError::UnknownChange {
                repository: repository(),
                branch: branch(),
            },
            json!({ "error": "unknown-change", "repository": WIDGETS, "branch": "feature/one" }),
        ),
        (
            CanMergeError::NoPullRequest {
                repository: repository(),
                branch: branch(),
            },
            json!({ "error": "no-pull-request", "repository": WIDGETS, "branch": "feature/one" }),
        ),
        (
            CanMergeError::ForgeCannotMerge,
            json!({ "error": "forge-cannot-merge" }),
        ),
        (
            CanMergeError::SwitchedOff,
            json!({ "error": "switched-off" }),
        ),
        (
            CanMergeError::NotAnswered {
                reason: "not signed in to the forge".into(),
            },
            json!({ "error": "not-answered", "reason": "not signed in to the forge" }),
        ),
        (CanMergeError::NotYours, json!({ "error": "not-yours" })),
    ] {
        assert_eq!(round_trip(&error), json);
    }
}
