use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_kernel::RequestId;
use komrade_review::{
    BranchName, ChangeHead, ChangeId, ChangeMarks, CheckCounts, CheckState, Checks, Comment,
    CommentId, CommitId, CommitRange, Concern, DiffState, FetchSource, FileHash, FinishedReview,
    ForgeCheck, ForgeChecks, ForgeContent, ForgeStack, ForgeVerdict, Given, Happened, ItemText,
    LongText, Opened, PatchHash, PullRequestNumber, PullRequestSummary, Pushed, Reply, ReplyBy,
    Resolved, ResolvedBy, ReviewId, ReviewedDiff, Says, Sending, Sent, Shown, Thread, ThreadId,
    Timeline, TimelineEntry, Timestamp, Verdict, Words,
};
use komrade_review_diff::{Anchor, FileSides, LineRange, Patch, Sided, Span};

pub(crate) fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).expect("a commit")
}

pub(crate) fn change(branch: &str) -> ChangeId {
    ChangeId {
        repository: "example.com/acme/widgets".parse().expect("a repository"),
        branch: BranchName::new(branch).expect("a branch"),
    }
}

/// A moment with more than a clock shows, because one comes back as it was.
pub(crate) fn moment(minutes: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH
        + TimeDelta::days(20_000)
        + TimeDelta::minutes(minutes)
        + TimeDelta::nanoseconds(123_456_789)
}

/// What a forge can say of a pull request in full: each kind of entry, and each value that one can hold.
pub(crate) fn content() -> ForgeContent {
    let head = commit('1');
    let check = |state| ForgeCheck {
        name: "CI / test".into(),
        state,
        url: Some("https://example.com/checks".into()),
    };
    let review = |verdict| Happened::Review {
        verdict,
        text: LongText::whole("Good."),
        comments: 2,
        url: "https://example.com/r".into(),
    };
    let what = [
        Happened::Push {
            head: None,
            how: Pushed::Added,
        },
        Happened::Push {
            head: Some(head.clone()),
            how: Pushed::Replaced,
        },
        Happened::Commit {
            commit: head.clone(),
            title: LongText::whole("Stop it"),
        },
        Happened::Comment {
            text: LongText {
                text: ItemText::new("Why"),
                shown: Shown::Cut,
            },
            url: "https://example.com/c".into(),
        },
        review(ForgeVerdict::Commented),
        review(ForgeVerdict::Approved),
        review(ForgeVerdict::RequestedChanges),
        review(ForgeVerdict::Dismissed),
        Happened::Merge {
            commit: Some(head.clone()),
        },
    ];
    let entries = what.into_iter().map(|what| TimelineEntry {
        by: Some("ada".into()),
        at: "2026-12-30T09:00:00Z".parse().expect("a moment"),
        what,
    });
    ForgeContent {
        head_commit: head,
        opened: Opened {
            by: Some("ada".into()),
            at: moment(0),
        },
        description: LongText::whole("It stops."),
        checks: ForgeChecks::Known {
            checks: vec![
                check(CheckState::Passed),
                check(CheckState::Failed),
                ForgeCheck {
                    url: None,
                    ..check(CheckState::Running)
                },
            ],
            left_out: 3,
        },
        timeline: Timeline {
            entries: entries.collect(),
            left_out: 4,
        },
    }
}

/// Marks of the change of `branch` with every part that they can have, read up to the commit of `read`.
pub(crate) fn marks(branch: &str, read: char) -> ChangeMarks {
    let seen = CommitRange {
        base: commit('0'),
        head: commit(read),
    };
    let viewed = [("src/lib.rs".to_owned(), PatchHash::of("a patch"))];
    ChangeMarks::new(change(branch), Some(commit(read)), Some(moment(0)))
        .with_seen(Some(seen))
        .with_reviewed(Some(ReviewId(2)))
        .with_viewed(viewed.into())
}

/// A pull request on the forge of `host` with nothing that a forge may leave out.
pub(crate) fn pull_request(host: &str, number: u64) -> PullRequestSummary {
    let repository = format!("{host}/acme/widgets");
    PullRequestSummary {
        repository: repository.parse().expect("a repository"),
        number: PullRequestNumber::new(number).expect("a number"),
        title: format!("change {number}"),
        author: "ada".to_owned(),
        draft: false,
        head: BranchName::new(&format!("feature/{number}")).expect("a branch"),
        head_commit: commit('1'),
        base: BranchName::new("main").expect("a branch"),
        from_fork: false,
        checks: Checks::default(),
        updated_at: moment(0),
        url: format!("https://{repository}/pull/{number}"),
        concern: None,
        fetch: FetchSource {
            address: format!("https://{repository}.git"),
            head_ref: format!("refs/pull/{number}/head"),
        },
        stack: None,
    }
}

/// A pull request with every part that a summary can hold.
pub(crate) fn whole_pull_request(host: &str, number: u64) -> PullRequestSummary {
    PullRequestSummary {
        draft: true,
        from_fork: true,
        checks: Checks::Counted(CheckCounts {
            passed: 3,
            failed: 1,
            running: 2,
        }),
        concern: Some(Concern::OpenedByMe),
        stack: Some(ForgeStack {
            id: "stack-7".to_owned(),
            position: 2,
            size: 3,
        }),
        ..pull_request(host, number)
    }
}

const PATCH: &str = "diff --git a/a.rs b/a.rs
index 1111111..2222222 100644
--- a/a.rs
+++ b/a.rs
@@ -1 +1 @@
-let one = 1;
+let two = 2;
";

fn request(number: u32) -> RequestId {
    RequestId::new(&format!("r-{number:08}")).expect("a request")
}

/// Three threads: one on the pushed head that was sent and is resolved, one on the local head that is on its way with
/// [`sending`], and one that a session replied to, which waits for me. The last number in them is 4.
pub(crate) fn threads() -> Vec<Thread> {
    let patch: Patch = PATCH.parse().expect("a patch");
    let texts = FileSides {
        old: Some("let one = 1;\n"),
        new: Some("let two = 2;\n"),
    };
    let first_line = Span {
        lines: LineRange { start: 1, count: 1 },
        columns: None,
    };
    let thread = |number, of_head, place, says: &str| {
        let anchor = Anchor::new(&patch.files()[0], place, texts).expect("it is in the file");
        Thread {
            id: ThreadId(number),
            written_on: CommitRange {
                base: commit('0'),
                head: commit('1'),
            },
            of_head,
            written_in: FileHash::of(&anchor, texts),
            anchor,
            comment: Comment {
                id: CommentId(number),
                says: Says::Words(Words::new(says, Given::Typed).expect("words")),
                written_at: moment(1),
                sent: None,
            },
            replies: Vec::new(),
            again: None,
            resolved: None,
        }
    };
    let sent = || {
        Some(Sent {
            request: request(1),
            to: "komrade/one".parse().expect("an address"),
            message: None,
        })
    };
    let mut done = thread(1, ChangeHead::Pushed, Sided::New(first_line), "Why two?");
    done.comment.sent = sent();
    done.resolved = Some(Resolved {
        by: ResolvedBy::Me,
        at: moment(2),
    });
    let on_its_way = thread(
        2,
        ChangeHead::Local,
        Sided::Old(first_line),
        "Keep this one.",
    );
    let mut answered = thread(3, ChangeHead::Pushed, Sided::New(first_line), "And three?");
    answered.comment.sent = sent();
    answered.replies = vec![Reply {
        id: CommentId(4),
        by: ReplyBy::Session("claude".into()),
        words: Words::new("Three was one too many.", Given::Typed).expect("words"),
        written_at: moment(3),
    }];
    vec![done, on_its_way, answered]
}

pub(crate) fn sending() -> Sending {
    Sending {
        request: request(2),
        to: "komrade/one".parse().expect("an address"),
        text: "1 comment".to_owned(),
        comments: [CommentId(2)].into(),
    }
}

/// The diff that the first of [`reviews`] was made on.
pub(crate) fn state() -> DiffState {
    DiffState::new(&"cd".repeat(32)).expect("a state")
}

/// Two reviews with every verdict but one, both kinds of diff, with words and without.
pub(crate) fn reviews() -> Vec<FinishedReview> {
    let review = |id, verdict, diff| FinishedReview {
        id: ReviewId(id),
        request: request(id),
        verdict,
        words: None,
        on: CommitRange {
            base: commit('0'),
            head: commit('1'),
        },
        diff,
        comments: BTreeSet::new(),
        finished_at: moment(4),
    };
    vec![
        FinishedReview {
            words: Some(Words::new("Not \"yet\".\nSee below.", Given::Spoken).expect("words")),
            comments: [CommentId(1)].into(),
            ..review(1, Verdict::RequestChanges, ReviewedDiff::Kept(state()))
        },
        review(
            3,
            Verdict::Approve,
            ReviewedDiff::TooLarge {
                most_bytes: 16_000_000,
            },
        ),
    ]
}
