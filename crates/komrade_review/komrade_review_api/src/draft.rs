//! The operations on what I write about a change. They are mine alone, but for [`ReplyToThread`] and [`ResolveThread`], which a
//! session sends too.

use komrade_control_api::Operation;
use komrade_kernel::{Address, MessageId, Repository};
use serde::{Deserialize, Serialize};

use crate::{CodeLines, Place, Review, StampKind, Thread, Words, WrittenText};

/// What a comment is to say. It has a stamp, words or both, or a suggestion with or without words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Says {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<StampKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
    /// The lines to put in place of those that the comment is on: whole lines of the file as the change has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<CodeLines>,
}

/// `add-comment`: say something on a place of a file, as the change has it at `head`: what is on the screen.
///
/// `{ "operation": "add-comment", "repository": "github.com/acme/widgets", "branch": "feature/one", "head": "9f86d081…",
/// "path": "src/lib.rs", "place": { "new": { "start": 47, "count": 1 } }, "says": { "stamp": "bad" }, "saw": { "there": "nothing" } }`
///
/// Where a comment of mine is that was not sent, it changes that one or takes its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddComment {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
    pub path: String,
    pub place: Place,
    pub says: Says,
    /// What the client saw there. When something else is there by now, that stays and nothing is added.
    pub saw: OnThePlace,
}

/// A thread that an operation was about, and the one of its place as it was before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub thread: Thread,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Thread>,
}

impl Operation for AddComment {
    type Feature = Review;
    const NAME: &'static str = "add-comment";
    type Answer = Changed;
    type Error = DraftError;
}

/// `change-comment`: have a comment that was not sent say something else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeComment {
    pub repository: Repository,
    pub branch: String,
    pub comment: u32,
    pub says: Says,
    /// What it said when the client saw it. One that says something else by now stays as it is.
    pub saw: Says,
}

impl Operation for ChangeComment {
    type Feature = Review;
    const NAME: &'static str = "change-comment";
    type Answer = Changed;
    type Error = DraftError;
}

/// `delete-comment`: take off a comment that was not sent. It answers with its thread, which
/// [`restore-comment`](RestoreComment) puts back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteComment {
    pub repository: Repository,
    pub branch: String,
    pub comment: u32,
    /// What it said when the client saw it, as in [`ChangeComment`].
    pub saw: Says,
}

impl Operation for DeleteComment {
    type Feature = Review;
    const NAME: &'static str = "delete-comment";
    type Answer = Thread;
    type Error = DraftError;
}

/// `restore-comment`: put back a thread that went, as it was, with its numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreComment {
    pub repository: Repository,
    pub branch: String,
    pub thread: Box<Thread>,
    /// What the client saw on its place. When another comment is there by now, that one stays and the thread does not come
    /// back.
    pub saw: OnThePlace,
}

/// What a client saw of what was not sent on the place of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "there", rename_all = "kebab-case")]
pub enum OnThePlace {
    Nothing,
    Comment { comment: u32, says: Says },
}

impl Operation for RestoreComment {
    type Feature = Review;
    const NAME: &'static str = "restore-comment";
    type Answer = Changed;
    type Error = DraftError;
}

/// `reply`: say something under the comment of a thread that was sent.
///
/// `{ "operation": "reply", "repository": "github.com/acme/widgets", "branch": "feature/one", "comment": 5,
/// "words": { "text": "Because the page would load again.", "given": "typed" } }`
///
/// My reply goes to an agent with the next comments that I send, and until then another one takes its place. A session replies
/// to what was sent to it, or to its workspace, and what it says twice in a row is there once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyToThread {
    pub repository: Repository,
    pub branch: String,
    #[serde(flatten)]
    pub named: NamedThread,
    pub words: Words,
}

impl Operation for ReplyToThread {
    type Feature = Review;
    const NAME: &'static str = "reply";
    type Answer = Changed;
    type Error = DraftError;
}

/// `resolve-thread`: close the thread of a comment that was sent. Asked twice, it answers the same.
///
/// A session closes one that was sent to it, or to its workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveThread {
    pub repository: Repository,
    pub branch: String,
    #[serde(flatten)]
    pub named: NamedThread,
}

/// What names a thread: `"thread": 4`, or `"comment": 5` by the number that an agent reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NamedThread {
    Thread(u32),
    /// The thread of this comment.
    Comment(u32),
}

impl Operation for ResolveThread {
    type Feature = Review;
    const NAME: &'static str = "resolve-thread";
    type Answer = Thread;
    type Error = DraftError;
}

/// `reopen-thread`: ask again for what the comment of a resolved thread asked for. That makes a new thread on the same
/// place, and the old one stays resolved. Asked again while the new one is open, it answers with that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReopenThread {
    pub repository: Repository,
    pub branch: String,
    pub thread: u32,
    /// What the client saw of what was not sent on that place. When something else is there by now, that stays and nothing
    /// is asked again.
    pub saw: OnThePlace,
}

impl Operation for ReopenThread {
    type Feature = Review;
    const NAME: &'static str = "reopen-thread";
    type Answer = Changed;
    type Error = DraftError;
}

/// `take-comments-to-send`: put the comments that were not sent on their way to `address`, under `request`: as many as one
/// message has room for.
///
/// While some are on their way it takes nothing, and answers with those: their request, address and text.
/// Without an address it only does that, for when there is nobody to send more to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeCommentsToSend {
    pub repository: Repository,
    pub branch: String,
    pub request: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
}

/// What is on its way: what to send, to whom, and under which request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sending {
    pub request: String,
    pub address: Address,
    pub text: WrittenText,
    /// The number of each comment in it.
    pub comments: Vec<u32>,
    /// How many had no room in it, and go with the next `take-comments-to-send`.
    #[serde(default)]
    pub left: u32,
}

impl Operation for TakeCommentsToSend {
    type Feature = Review;
    const NAME: &'static str = "take-comments-to-send";
    type Answer = Sending;
    type Error = DraftError;
}

/// `end-sending`: say how the sending of `request` ended. It answers with its threads as they stand now, and asked twice
/// with the same. Of two clients that say different things, the one that says that it was sent is right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndSending {
    pub repository: Repository,
    pub branch: String,
    pub request: String,
    pub ended: SendingEnded,
}

/// With `serde`, its `how` key names it: `{ "how": "sent", "message": "msg-7f3a9c-813" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "kebab-case")]
pub enum SendingEnded {
    /// Without a message when the mail says that it was sent and is damaged: nobody can name it, and it does not go again.
    Sent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
    /// The mail did not take it, so its comments were not sent.
    Refused,
}

impl Operation for EndSending {
    type Feature = Review;
    const NAME: &'static str = "end-sending";
    type Answer = Vec<Thread>;
    type Error = DraftError;
}

/// Why nothing was done with what I wrote. In each case all of it is as it was.
///
/// With `serde`: `{ "error": "another-head", "head": "9f86d081…", "now": "4be1c07f…" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum DraftError {
    /// A session asked for something else than to resolve what was sent to it, or to reply to that.
    #[error("what is written about a change is of the user alone")]
    NotYours,
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
    #[error("what I wrote about this change could not be read where it is kept")]
    NotRead,
    #[error("it could not be kept, so it was not done")]
    NotSaved,
    /// Nobody looks at the change, or its commits cannot be fetched.
    #[error("review does not hold the files of the change now")]
    NoFiles,
    #[error("the change is at `{now}` now, and not at `{head}` any more")]
    AnotherHead { head: String, now: String },
    /// Two clients look at one head each.
    #[error(
        "what is written now is about the head at `{now}`, and `{head}` is the other head of the change"
    )]
    OtherHead { head: String, now: String },
    #[error("the change has no file `{path}`")]
    NoSuchFile { path: String },
    #[error("`{path}` could not be read as text")]
    FileNotRead { path: String },
    #[error("nothing can be written there: {reason}")]
    NoPlace { reason: String },
    /// It says nothing, has a stamp and a suggestion, or has words or lines that cannot be kept.
    #[error("the comment cannot say that: {reason}")]
    InvalidComment { reason: String },
    #[error("there is no comment {comment} on this change")]
    NoSuchComment { comment: u32 },
    /// It was there once: it was taken off, or its change was gone for long. An old message still names it.
    #[error("comment {comment} is not there any more, so nothing is left to do for it")]
    CommentGone { comment: u32 },
    #[error("there is no review {review} on this change")]
    NoSuchReview { review: u32 },
    /// So the draft has no text.
    #[error("nothing was written since the last review")]
    NothingWritten,
    #[error("there is no thread {thread} on this change")]
    NoSuchThread { thread: u32 },
    #[error("comment {comment} is on its way to an agent, so it does not change now")]
    OnItsWay { comment: u32 },
    #[error("comment {comment} was sent, so it does not change any more")]
    WasSent { comment: u32 },
    #[error("comment {comment} is of a review that is finished, so it does not change any more")]
    IsFinished { comment: u32 },
    /// A review that asks for something has to say what.
    #[error("only an approval says enough without a word. Write one, or put a stamp on the code")]
    SaysNothing,
    #[error("the code that the review is about, up to `{head}`, cannot be read any more")]
    DiffNotRead { head: String },
    #[error("comment {comment} was not sent, so nobody resolves it or replies to it")]
    NotSent { comment: u32 },
    /// A session asked to resolve it, or to reply.
    #[error(
        "comment {comment} was sent to somebody else, so it is not yours to resolve or to answer"
    )]
    SentToAnother { comment: u32 },
    #[error("comment {comment} is not resolved")]
    NotResolved { comment: u32 },
    #[error("comment {comment} is resolved, so it takes no reply. Ask for it again instead")]
    IsResolved { comment: u32 },
    #[error("comment {comment} is a reply, which changes by replying again")]
    IsAReply { comment: u32 },
    #[error("your reply {comment} there was not sent yet. Send it or take it off first")]
    ReplyWaits { comment: u32 },
    #[error("your reply {comment} there is on its way to an agent. Wait until it was sent")]
    ReplyOnItsWay { comment: u32 },
    #[error("a thread has at most {most} replies, and that of comment {comment} has them")]
    TooManyReplies { comment: u32, most: u32 },
    /// A session replied, and those on this change said all that a review log takes of them.
    #[error(
        "the answers on one change have at most {most} characters together. Say the rest in the mail"
    )]
    AnswersFull { most: u32 },
    #[error("comment {comment} did not go from this change, so it cannot come back")]
    NeverWent { comment: u32 },
    /// The client named what it saw, and another client wrote there since.
    #[error("comment {comment} says something else by now, so it stays as it is")]
    SaysAnother { comment: u32 },
    #[error("the file of comment {comment} could not be read, so it is not known where it is now")]
    NotPlaced { comment: u32 },
    #[error("there is nothing to send")]
    NothingToSend,
    #[error("only Keep was set, which asks for nothing by itself")]
    OnlyKeep,
    #[error("one message has at most {most} bytes, and this one would have {given}")]
    TooLong { most: u64, given: u64 },
    #[error("the ID of a request is 8 to 64 characters of `a-z`, `0-9` and `-`")]
    InvalidRequest,
    /// The mail takes each request once.
    #[error("the request `{request}` was used already")]
    RequestUsed { request: String },
    #[error("nothing of this change is on its way with the request `{request}`")]
    NoSuchRequest { request: String },
    /// Another client said how it ended, and it cannot count as this one says.
    #[error("somebody said already that the request `{request}` ended in another way")]
    EndedOtherwise { request: String },
}
