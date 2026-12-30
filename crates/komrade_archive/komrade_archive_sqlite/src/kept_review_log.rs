//! What the database keeps of a review log, as a document of its own, and how it is read back.
//!
//! The change that it is about stands in columns next to the document, and nowhere in it. No reason here says what I
//! wrote or what code it is on. A field that this build does not know is an error: without it the log may say
//! something else.

mod review;

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use komrade_kernel::{Address, MessageId, RequestId, SessionId};
use komrade_review::{
    ChangeHead, ChangeId, Comment, CommentId, CommitId, CommitRange, Ended, FileHash, Given, Reply,
    ReplyBy, Resolved, ResolvedBy, ReviewLog, ReviewLogParts, Says, Sending, Sent, Stamp,
    StampKind, Suggestion, Thread, ThreadId, Words,
};
use komrade_review_diff::{
    Anchor, AnchorParts, AnchoredLines, AtBase, Clue, Columns, FileSides, Sided, Stood,
};
use serde::{Deserialize, Serialize};

use self::review::KeptReview;
use crate::document::place_of;

/// What is kept is no review log that this build reads, or a log could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptReviewLogError {
    #[error("it is no review log: {reason}")]
    NotALog { reason: String },
    #[error("it cannot be written: {reason}")]
    NotWritten { reason: String },
}

fn not_a_log(reason: impl ToString) -> KeptReviewLogError {
    KeptReviewLogError::NotALog {
        reason: reason.to_string(),
    }
}

/// The document of `log`: everything of the root but the change that names it.
pub(crate) fn write(log: &ReviewLog) -> Result<String, KeptReviewLogError> {
    let ReviewLogParts {
        change: _,
        last_thread,
        last_comment,
        last_review,
        threads,
        reviews,
        sending,
        ended,
    } = log.parts();
    let document = Document {
        last_thread,
        last_comment,
        last_review,
        threads: threads.into_iter().map(KeptThread::of).collect(),
        reviews: reviews.into_iter().map(KeptReview::of).collect(),
        sending: sending.map(|it| KeptSending {
            request: it.request.as_str().to_owned(),
            to: it.to,
            text: it.text,
            comments: numbers(&it.comments),
        }),
        ended: ended.map(|it| KeptEnded {
            request: it.request.as_str().to_owned(),
            to: it.to,
            comments: numbers(&it.comments),
        }),
    };
    serde_json::to_string(&document).map_err(|error| KeptReviewLogError::NotWritten {
        reason: place_of(&error),
    })
}

/// The log that `document` is, of `change`.
pub(crate) fn read(change: ChangeId, document: &str) -> Result<ReviewLog, KeptReviewLogError> {
    let document: Document =
        serde_json::from_str(document).map_err(|error| not_a_log(place_of(&error)))?;
    let threads = document.threads.into_iter().map(KeptThread::into_thread);
    let reviews = document.reviews.into_iter().map(KeptReview::into_review);
    let sending = document.sending.map(|it| {
        Ok(Sending {
            request: request(&it.request)?,
            to: it.to,
            text: it.text,
            comments: comments(&it.comments),
        })
    });
    let ended = document.ended.map(|it| {
        Ok(Ended {
            request: request(&it.request)?,
            to: it.to,
            comments: comments(&it.comments),
        })
    });
    ReviewLog::from_parts(ReviewLogParts {
        change,
        last_thread: document.last_thread,
        last_comment: document.last_comment,
        last_review: document.last_review,
        threads: threads.collect::<Result<_, _>>()?,
        reviews: reviews.collect::<Result<_, _>>()?,
        sending: sending.transpose()?,
        ended: ended.transpose()?,
    })
    .map_err(not_a_log)
}

fn numbers(comments: &BTreeSet<CommentId>) -> Vec<u32> {
    comments.iter().map(|comment| comment.0).collect()
}

/// Whether no number was handed out.
fn is_none(last: &u32) -> bool {
    *last == 0
}

fn comments(numbers: &[u32]) -> BTreeSet<CommentId> {
    numbers.iter().copied().map(CommentId).collect()
}

fn request(id: &str) -> Result<RequestId, KeptReviewLogError> {
    RequestId::new(id).map_err(|_| not_a_log("a request has no ID"))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    last_thread: u32,
    last_comment: u32,
    #[serde(default, skip_serializing_if = "is_none")]
    last_review: u32,
    threads: Vec<KeptThread>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reviews: Vec<KeptReview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sending: Option<KeptSending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<KeptEnded>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptSending {
    request: String,
    to: Address,
    text: String,
    comments: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptEnded {
    request: String,
    to: Address,
    comments: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptThread {
    id: u32,
    /// Its comment, and the replies after it.
    comments: Vec<KeptComment>,
    path: String,
    at_base: KeptAtBase,
    on: KeptSides<KeptLines>,
    base: String,
    head: String,
    of_head: KeptChangeHead,
    file: KeptSides<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    again: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resolved: Option<KeptResolved>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptComment {
    id: u32,
    /// The session that wrote it, when I did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stamp: Option<KeptStamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    words: Option<KeptWords>,
    /// Lines in place of those of the thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suggestion: Option<Vec<String>>,
    written_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sent: Option<KeptSent>,
}

/// Something of the old file, of the new one, or of both.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptSides<T> {
    #[serde(default = "none", skip_serializing_if = "Option::is_none")]
    old: Option<T>,
    #[serde(default = "none", skip_serializing_if = "Option::is_none")]
    new: Option<T>,
}

fn none<T>() -> Option<T> {
    None
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptChangeHead {
    Local,
    Pushed,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptAtBase {
    SamePath,
    RenamedFrom(String),
    Nothing,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptLines {
    first: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    columns: Option<(u32, u32)>,
    text: Vec<String>,
    before: Vec<String>,
    after: Vec<String>,
    clues: Vec<KeptClue>,
    before_stood: u32,
    after_stood: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptClue {
    Once,
    Place,
    Apart,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptStamp {
    kind: KeptKind,
    sentence: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptKind {
    Delete,
    PutBack,
    Move,
    Bad,
    Overdone,
    Rename,
    Test,
    Why,
    ProveIt,
    Keep,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum KeptWords {
    Typed(String),
    Spoken(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptSent {
    request: String,
    to: Address,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<MessageId>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptResolved {
    by: KeptResolvedBy,
    at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptResolvedBy {
    Me,
    Session(SessionId),
    Itself,
}

impl KeptThread {
    fn of(thread: Thread) -> Self {
        let Thread {
            id,
            anchor,
            written_on,
            of_head,
            written_in,
            comment,
            replies,
            again,
            resolved,
        } = thread;
        let AnchorParts { path, at_base, on } = anchor.parts().clone();
        let (old, new) = match on {
            Sided::Old(old) => (Some(old), None),
            Sided::New(new) => (None, Some(new)),
            Sided::Both { old, new } => (Some(old), Some(new)),
        };
        Self {
            id: id.0,
            comments: std::iter::once(KeptComment::of(comment))
                .chain(replies.into_iter().map(KeptComment::of_reply))
                .collect(),
            path,
            at_base: match at_base {
                AtBase::SamePath => KeptAtBase::SamePath,
                AtBase::RenamedFrom(from) => KeptAtBase::RenamedFrom(from),
                AtBase::Nothing => KeptAtBase::Nothing,
            },
            on: KeptSides {
                old: old.map(KeptLines::of),
                new: new.map(KeptLines::of),
            },
            base: written_on.base.to_string(),
            head: written_on.head.to_string(),
            of_head: match of_head {
                ChangeHead::Local => KeptChangeHead::Local,
                ChangeHead::Pushed => KeptChangeHead::Pushed,
            },
            file: KeptSides {
                old: written_in.old.map(|hash| hash.to_string()),
                new: written_in.new.map(|hash| hash.to_string()),
            },
            again: again.map(|again| again.0),
            resolved: resolved.map(|resolved| KeptResolved {
                by: match resolved.by {
                    ResolvedBy::Me => KeptResolvedBy::Me,
                    ResolvedBy::Session(session) => KeptResolvedBy::Session(session),
                    ResolvedBy::Itself => KeptResolvedBy::Itself,
                },
                at: resolved.at,
            }),
        }
    }

    fn into_thread(self) -> Result<Thread, KeptReviewLogError> {
        let commit = |id: &str| CommitId::new(id).map_err(|_| not_a_log("a commit has no ID"));
        let hash = |hash: Option<String>| {
            let hash = hash.map(|it| it.parse::<FileHash>());
            hash.transpose()
                .map_err(|_| not_a_log("a file has no hash"))
        };
        let old = self.on.old.map(KeptLines::into_lines);
        let new = self.on.new.map(KeptLines::into_lines);
        let on = match (old, new) {
            (Some(old), Some(new)) => Sided::Both { old, new },
            (Some(old), None) => Sided::Old(old),
            (None, Some(new)) => Sided::New(new),
            (None, None) => return Err(not_a_log("a thread is on no lines")),
        };
        let anchor = Anchor::from_parts(AnchorParts {
            path: self.path,
            at_base: match self.at_base {
                KeptAtBase::SamePath => AtBase::SamePath,
                KeptAtBase::RenamedFrom(from) => AtBase::RenamedFrom(from),
                KeptAtBase::Nothing => AtBase::Nothing,
            },
            on,
        });
        let mut comments = self.comments.into_iter();
        let comment = comments.next();
        let comment = comment.ok_or_else(|| not_a_log("a thread has no comment"))?;
        let replies = comments.map(KeptComment::into_reply);
        Ok(Thread {
            id: ThreadId(self.id),
            anchor: anchor.map_err(not_a_log)?,
            written_on: CommitRange {
                base: commit(&self.base)?,
                head: commit(&self.head)?,
            },
            of_head: match self.of_head {
                KeptChangeHead::Local => ChangeHead::Local,
                KeptChangeHead::Pushed => ChangeHead::Pushed,
            },
            written_in: FileSides {
                old: hash(self.file.old)?,
                new: hash(self.file.new)?,
            },
            comment: comment.into_comment()?,
            replies: replies.collect::<Result<_, _>>()?,
            again: self.again.map(CommentId),
            resolved: self.resolved.map(|resolved| Resolved {
                by: match resolved.by {
                    KeptResolvedBy::Me => ResolvedBy::Me,
                    KeptResolvedBy::Session(session) => ResolvedBy::Session(session),
                    KeptResolvedBy::Itself => ResolvedBy::Itself,
                },
                at: resolved.at,
            }),
        })
    }
}

impl KeptWords {
    fn of(words: &Words) -> Self {
        let text = words.as_str().to_owned();
        match words.given() {
            Given::Typed => Self::Typed(text),
            Given::Spoken => Self::Spoken(text),
        }
    }

    fn into_words(self) -> Result<Words, KeptReviewLogError> {
        let words = match self {
            Self::Typed(text) => Words::new(&text, Given::Typed),
            Self::Spoken(text) => Words::new(&text, Given::Spoken),
        };
        words.map_err(not_a_log)
    }
}

impl KeptSent {
    fn of(sent: Sent) -> Self {
        Self {
            request: sent.request.as_str().to_owned(),
            to: sent.to,
            message: sent.message,
        }
    }

    fn into_sent(self) -> Result<Sent, KeptReviewLogError> {
        Ok(Sent {
            request: request(&self.request)?,
            to: self.to,
            message: self.message,
        })
    }
}

impl KeptComment {
    fn of(comment: Comment) -> Self {
        Self {
            id: comment.id.0,
            by: None,
            stamp: comment.says.stamp().map(|stamp| KeptStamp {
                kind: KeptKind::of(stamp.kind),
                sentence: stamp.sentence.clone(),
            }),
            words: comment.says.words().map(KeptWords::of),
            suggestion: comment.says.suggestion().map(|it| it.lines().to_vec()),
            written_at: comment.written_at,
            sent: comment.sent.map(KeptSent::of),
        }
    }

    fn of_reply(reply: Reply) -> Self {
        let (by, sent) = match reply.by {
            ReplyBy::Me { sent } => (None, sent.map(KeptSent::of)),
            ReplyBy::Session(session) => (Some(session), None),
        };
        Self {
            id: reply.id.0,
            by,
            stamp: None,
            words: Some(KeptWords::of(&reply.words)),
            suggestion: None,
            written_at: reply.written_at,
            sent,
        }
    }

    fn into_comment(self) -> Result<Comment, KeptReviewLogError> {
        if self.by.is_some() {
            return Err(not_a_log("a thread begins with a comment of a session"));
        }
        let words = self.words.map(KeptWords::into_words).transpose()?;
        let suggestion = self.suggestion.map(|lines| Suggestion::new(&lines));
        let suggestion = suggestion.transpose().map_err(not_a_log)?;
        let stamp = self.stamp.map(|it| Stamp {
            kind: it.kind.into_kind(),
            sentence: it.sentence,
        });
        Ok(Comment {
            id: CommentId(self.id),
            says: Says::of(stamp, words, suggestion).map_err(not_a_log)?,
            written_at: self.written_at,
            sent: self.sent.map(KeptSent::into_sent).transpose()?,
        })
    }

    fn into_reply(self) -> Result<Reply, KeptReviewLogError> {
        let (None, Some(words), None) = (self.stamp, self.words, self.suggestion) else {
            return Err(not_a_log("a reply has more than words, or none"));
        };
        let sent = self.sent.map(KeptSent::into_sent).transpose()?;
        Ok(Reply {
            id: CommentId(self.id),
            by: match (self.by, sent) {
                (None, sent) => ReplyBy::Me { sent },
                (Some(session), None) => ReplyBy::Session(session),
                (Some(_), Some(_)) => return Err(not_a_log("a reply of a session was sent")),
            },
            words: words.into_words()?,
            written_at: self.written_at,
        })
    }
}

impl KeptLines {
    fn of(lines: AnchoredLines) -> Self {
        Self {
            first: lines.first,
            columns: lines.columns.map(|it| (it.first, it.last)),
            text: lines.text,
            before: lines.before,
            after: lines.after,
            clues: lines.clues.into_iter().map(KeptClue::of).collect(),
            before_stood: lines.stood.before,
            after_stood: lines.stood.after,
        }
    }

    fn into_lines(self) -> AnchoredLines {
        AnchoredLines {
            first: self.first,
            columns: self.columns.map(|(first, last)| Columns { first, last }),
            text: self.text,
            before: self.before,
            after: self.after,
            clues: self.clues.into_iter().map(KeptClue::into_clue).collect(),
            stood: Stood {
                before: self.before_stood,
                after: self.after_stood,
            },
        }
    }
}

impl KeptClue {
    fn of(clue: Clue) -> Self {
        match clue {
            Clue::Once => Self::Once,
            Clue::Place => Self::Place,
            Clue::Apart => Self::Apart,
        }
    }

    fn into_clue(self) -> Clue {
        match self {
            Self::Once => Clue::Once,
            Self::Place => Clue::Place,
            Self::Apart => Clue::Apart,
        }
    }
}

impl KeptKind {
    fn of(kind: StampKind) -> Self {
        match kind {
            StampKind::Delete => Self::Delete,
            StampKind::PutBack => Self::PutBack,
            StampKind::Move => Self::Move,
            StampKind::Bad => Self::Bad,
            StampKind::Overdone => Self::Overdone,
            StampKind::Rename => Self::Rename,
            StampKind::Test => Self::Test,
            StampKind::Why => Self::Why,
            StampKind::ProveIt => Self::ProveIt,
            StampKind::Keep => Self::Keep,
        }
    }

    fn into_kind(self) -> StampKind {
        match self {
            Self::Delete => StampKind::Delete,
            Self::PutBack => StampKind::PutBack,
            Self::Move => StampKind::Move,
            Self::Bad => StampKind::Bad,
            Self::Overdone => StampKind::Overdone,
            Self::Rename => StampKind::Rename,
            Self::Test => StampKind::Test,
            Self::Why => StampKind::Why,
            Self::ProveIt => StampKind::ProveIt,
            Self::Keep => StampKind::Keep,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A log with everything that one can hold: a thread on a part of a line that was sent and is resolved, one on both
    /// sides that is on its way, and one on an old line that was not sent.
    const LOG: &str = r#"{"last_thread":4,"last_comment":5,"threads":[{"id":1,"comments":[{"id":1,"stamp":{"kind":"rename","sentence":"Another name."},"words":{"spoken":"resync"},"written_at":"2026-12-29T14:02:11Z","sent":{"request":"r-00000001","to":"komrade/one","message":"msg-7f3a9c-813"}}],"path":"b.rs","at_base":{"renamed-from":"a.rs"},"on":{"new":{"first":2,"columns":[5,8],"text":["let data = 1;"],"before":["one"],"after":["two"],"clues":["once","place","apart"],"before_stood":1,"after_stood":1}},"base":"0000000000000000000000000000000000000000","head":"1111111111111111111111111111111111111111","of_head":"pushed","file":{"new":"HASH"},"resolved":{"by":{"session":"a1b2c3d4"},"at":"2026-12-29T15:02:11Z"}},{"id":2,"comments":[{"id":3,"words":{"typed":"why both?"},"written_at":"2026-12-29T14:03:11Z"}],"path":"b.rs","at_base":"same-path","on":{"old":{"first":1,"text":["old"],"before":[],"after":[],"clues":[],"before_stood":0,"after_stood":0},"new":{"first":1,"text":["new"],"before":[],"after":[],"clues":["once"],"before_stood":0,"after_stood":0}},"base":"0000000000000000000000000000000000000000","head":"1111111111111111111111111111111111111111","of_head":"pushed","file":{"old":"HASH","new":"HASH"},"again":1},{"id":4,"comments":[{"id":5,"stamp":{"kind":"put-back","sentence":"Put it back."},"written_at":"2026-12-29T14:04:11Z"}],"path":"c.rs","at_base":"nothing","on":{"old":{"first":1,"text":["old"],"before":[],"after":[],"clues":[],"before_stood":0,"after_stood":0}},"base":"0000000000000000000000000000000000000000","head":"1111111111111111111111111111111111111111","of_head":"local","file":{"old":"HASH"}}],"sending":{"request":"r-00000002","to":"komrade/one","text":"1 comment","comments":[3]},"ended":{"request":"r-00000001","to":"komrade/one","comments":[1]}}"#;

    fn document() -> String {
        LOG.replace("HASH", &"ab".repeat(32))
    }

    /// The log, with an answer of a session in its first thread, which nobody resolved.
    pub(crate) fn with_an_answer() -> String {
        let resolved = r#","resolved":{"by":{"session":"a1b2c3d4"},"at":"2026-12-29T15:02:11Z"}"#;
        let answer = r#",{"id":6,"by":"a1b2c3d4","words":{"typed":"It is."},"written_at":"2026-12-29T20:00:00Z"}],"path""#;
        document()
            .replace(resolved, "")
            .replacen(r#"],"path""#, answer, 1)
            .replace(r#""last_comment":5"#, r#""last_comment":6"#)
    }

    fn change() -> ChangeId {
        ChangeId {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            branch: "feature/one".parse().expect("a branch"),
        }
    }

    #[test]
    fn a_log_is_read_as_it_was_written() {
        let log = read(change(), &document()).expect("it reads");

        assert_eq!(write(&log), Ok(document()));
        assert_eq!(log.threads().count(), 3);
    }

    #[test]
    fn a_finished_review_is_kept_with_what_it_says_and_the_diff_it_names() {
        let state = "cd".repeat(32);
        let reviews = r#""last_review":2,"threads""#;
        let finished = format!(
            r#""reviews":[{{"id":1,"request":"r-00000001","verdict":"request-changes","words":{{"spoken":"Not yet."}},"base":"{0}","head":"{1}","diff":{{"kept":"{state}"}},"comments":[1,3],"finished_at":"2026-12-29T14:05:11Z"}},{{"id":2,"request":"r-00000002","verdict":"approve","base":"{0}","head":"{1}","diff":{{"too-large":20000000}},"comments":[],"finished_at":"2026-12-29T15:05:11Z"}}],"sending""#,
            "0".repeat(40),
            "1".repeat(40),
        );
        let document =
            document()
                .replacen(r#""threads""#, reviews, 1)
                .replacen(r#""sending""#, &finished, 1);
        let log = read(change(), &document).expect("it reads");

        assert_eq!(write(&log), Ok(document.clone()));
        assert_eq!(log.reviews().count(), 2);
        for (right, wrong) in [
            (r#""approve""#, r#""merge""#),
            (state.as_str(), "no state"),
            ("r-00000002", "r-00000001"),
            (r#""comments":[1,3]"#, r#""comments":[1,9]"#),
            (r#""last_review":2"#, r#""last_review":1"#),
        ] {
            let wrong = document.replacen(right, wrong, 1);
            assert!(read(change(), &wrong).is_err(), "{right}");
        }
    }

    #[test]
    fn a_thread_is_kept_with_its_replies_and_who_wrote_each() {
        let after = r#""written_at":"2026-12-29T20:00:00Z""#;
        let (reply, mine) = (
            format!(r#"{{"id":6,"by":"a1b2c3d4","words":{{"typed":"It is."}},{after}}}"#),
            format!(r#"{{"id":7,"words":{{"typed":"No."}},{after}}}"#),
        );
        let first = document();
        let end = first
            .find(r#"],"path""#)
            .expect("the comments of the first thread");
        let document = |replies: &str| {
            let (before, after) = first.split_at(end);
            let document = format!("{before},{replies}{after}");
            document.replacen(r#""last_comment":5"#, r#""last_comment":7"#, 1)
        };
        let both = document(&format!("{reply},{mine}"));
        let log = read(change(), &both).expect("it reads");
        assert_eq!(write(&log), Ok(both));
        let replies = log.threads().next().map(|it| it.replies.len());
        assert_eq!(replies, Some(2));
        assert_eq!(log.answered_threads(), 0, "it is resolved");

        for damaged in [
            format!("{mine},{reply}"),
            format!("{reply},{}", mine.replace(r#""id":7"#, r#""id":6"#)),
            mine.replace(r#"{"typed":"No."}"#, r#"{"typed":" "}"#),
        ] {
            assert!(read(change(), &document(&damaged)).is_err(), "{damaged}");
        }
        let two_wait = format!("{},{mine}", mine.replace(r#""id":7"#, r#""id":6"#));
        assert!(read(change(), &document(&two_wait)).is_err());
    }

    #[test]
    fn a_suggestion_is_kept_as_its_lines_and_not_with_a_stamp() {
        let suggests = document()
            .replace(
                r#""stamp":{"kind":"rename","sentence":"Another name."},"words":{"spoken":"resync"}"#,
                r#""words":{"spoken":"resync"},"suggestion":["\tlet a = 1;",""]"#,
            )
            .replace(r#""columns":[5,8],"#, "");
        let log = read(change(), &suggests).expect("it reads");
        assert_eq!(write(&log), Ok(suggests.clone()));

        for (part, other) in [
            (r#"["\tlet a = 1;",""]"#, "[]"),
            (
                r#""words":{"spoken":"resync"}"#,
                r#""stamp":{"kind":"bad","sentence":"No."}"#,
            ),
            // On both sides.
            (
                r#""words":{"typed":"why both?"}"#,
                r#""suggestion":["one"]"#,
            ),
        ] {
            let damaged = suggests.replacen(part, other, 1);
            assert_ne!(damaged, suggests, "{part}");
            assert!(read(change(), &damaged).is_err(), "{other}");
        }
    }

    #[test]
    fn every_stamp_is_kept_under_a_name_of_its_own() {
        for kind in [
            "delete", "put-back", "move", "bad", "overdone", "rename", "test", "why", "prove-it",
            "keep",
        ] {
            let of_kind = document().replace(r#""kind":"rename""#, &format!(r#""kind":"{kind}""#));
            let log = read(change(), &of_kind).expect("it reads");
            assert_eq!(write(&log), Ok(of_kind));
        }
    }

    #[test]
    fn what_is_no_log_is_an_error_that_does_not_say_what_i_wrote() {
        let fine = document();
        for (part, other) in [
            (r#""last_thread":4"#, r#""last_thread":3"#),
            (r#""id":2,"comments""#, r#""id":1,"comments""#),
            (r#""comments":[{"id":3"#, r#""comments":[{"id":1"#),
            (r#""again":1"#, r#""again":9"#),
            (r#""comments":[3]"#, r#""comments":[1]"#),
            (r#""head":"1111"#, r#""head":"xyz"#),
            (r#""new":"abab"#, r#""new":"ab"#),
            (r#""columns":[5,8]"#, r#""columns":[5,80]"#),
            (r#"{"spoken":"resync"}"#, r#"{"spoken":" "}"#),
            (r#"{"spoken":"resync"}"#, r#"{"sung":"resync"}"#),
            (r#""again":1"#, r#""later":1"#),
        ] {
            let damaged = fine.replacen(part, other, 1);
            assert_ne!(damaged, fine, "{part}");
            let error = read(change(), &damaged).expect_err(other).to_string();
            assert!(
                !error.contains("resync") && !error.contains("data"),
                "{error}"
            );
        }
        assert!(read(change(), "[]").is_err());
    }
}
