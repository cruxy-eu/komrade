//! A typed client of review on the control plane: one method for each operation, the live stream of the inbox,
//! and the stream of one change.
//!
//! It re-exports the types of `komrade_review_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_review_client::{Refresh, ReviewClient};
//!
//! # async fn refresh() -> Result<(), Box<dyn std::error::Error>> {
//! let control = ControlClient::new(ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock"))?;
//! let review = ReviewClient::new(control);
//! review.refresh(Refresh::default()).await??;
//! # Ok(())
//! # }
//! ```
//!
//! # IO
//!
//! None of its own but a timer for [`ReviewClient::read_item_text`]: it calls `komrade_control_client`.

use std::time::Duration;

use komrade_control_api::{Feature, Operation};
use komrade_control_client::{
    ControlClient, LiveStream, SendError, StreamError, SubjectStream, SubjectStreamError,
};

pub use komrade_review_api::{
    AddComment, Adoption, AtBase, Attachment, BranchToCheck, CanMerge, CanMergeError, Change,
    ChangeComment, ChangeContent, ChangeFiles, ChangeName, ChangeSummary, Changed, ChangedFile,
    Check, CheckPullRequests, CheckPullRequestsError, CheckState, CheckedBranch,
    CheckedPullRequest, CheckoutAt, Checks, ChecksAtMerge, Clue, CodeLines, Columns, Comment,
    Commit, Concern, ContentChange, ContentNow, ContentState, CountedInbox, DeleteComment,
    DraftError, EndSending, FailedChecks, FetchFailure, FileAtHead, FileMarks, FileSince,
    FileStatus, FileText, FilesAtHead, FilesMarked, FinishReview, FinishedReview, ForgeError,
    ForgeVerdict, Given, Group, Happened, HeadAt, HeadChecks, Heads, HeadsNow, Inbox, InboxChange,
    InboxName, ItemText, LastSaid, LastVerdict, LineRange, LongText, Looked, MarkError, MarkMoves,
    MarkRead, MarkSeen, MarkSeenError, MarkUnread, MarkViewed, MarkViewedError, MarkedRead, Merge,
    MergeError, MergeMethod, MergeStands, Mergeable, MergedDetails, NamedThread, OnThePlace,
    Opened, Place, PullRequest, PullRequestContent, Pushed, ReadContent, ReadFile, ReadFileError,
    ReadItemText, ReadItemTextError, ReadState, Refresh, RefreshError, ReopenThread, Reply,
    ReplyBy, ReplyStands, ReplyToThread, ResolveThread, ResolvedBy, RestoreComment, Review,
    ReviewAsText, ReviewedDiff, ReviewsAtMerge, Row, Says, SeenMark, Sending, SendingEnded, Shown,
    SinceSeen, SinceVerdict, Sits, Source, SourceKind, SourceStatus, Span, StackPlace,
    StackedChange, StackedPullRequest, Stamp, StampKind, Stands, StopsMerge, TakeCommentsToSend,
    Thread, ThreadNow, Threads, Timeline, TimelineEntry, Timestamp, UnmarkSeen, UnmarkViewed,
    UnmergedState, Unread, Verdict, ViewState, WhyNotRead, Words, Written, WrittenLines,
    WrittenText,
};

/// The live stream of review: a snapshot of the inbox, then what its sources and each of its groups are now.
pub type InboxStream = LiveStream<Review>;

/// A message of the live stream of review.
pub type InboxMessage = komrade_control_api::StreamMessage<Inbox, InboxChange>;

/// The stream of the inbox for one head that counts: a snapshot of the inbox, in which each row says how I stand
/// with it, then what its sources and each of its groups are now.
pub type CountedInboxStream = SubjectStream<CountedInbox>;

/// The stream of one change: a snapshot of what it is, then each part of it that changed.
pub type ChangeStream = SubjectStream<Change>;

/// A message of the stream of a change.
pub type ChangeMessage = komrade_control_api::StreamMessage<ChangeContent, ContentChange>;

/// A client of review, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct ReviewClient {
    control: ControlClient,
}

impl ReviewClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Asks review to ask the forge of one repository, or every forge, now.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn refresh(
        &self,
        refresh: Refresh,
    ) -> exn::Result<Result<(), RefreshError>, SendError> {
        self.control.send(refresh).await
    }

    /// Sets the read mark of a change to the head that was on the screen.
    /// The answer is the read mark that it replaced, and the one that is there now.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn mark_read(
        &self,
        mark: MarkRead,
    ) -> exn::Result<Result<MarkedRead, MarkError>, SendError> {
        self.control.send(mark).await
    }

    /// Removes the read mark of a change. The answer is the read mark it removed.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn mark_unread(
        &self,
        mark: MarkUnread,
    ) -> exn::Result<Result<Option<String>, MarkError>, SendError> {
        self.control.send(mark).await
    }

    /// Sets the seen mark of a change to the head that was on the screen, with the commit it was compared with. The answer
    /// is the seen mark it replaced.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn mark_seen(
        &self,
        mark: MarkSeen,
    ) -> exn::Result<Result<Option<SeenMark>, MarkSeenError>, SendError> {
        self.control.send(mark).await
    }

    /// Removes the seen mark of a change. The answer is the seen mark it removed.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn unmark_seen(
        &self,
        mark: UnmarkSeen,
    ) -> exn::Result<Result<Option<SeenMark>, MarkError>, SendError> {
        self.control.send(mark).await
    }

    /// Marks a file of a change as viewed, as it is at the head that was on the screen. The answer is how I stood with it
    /// before.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn mark_viewed(
        &self,
        mark: MarkViewed,
    ) -> exn::Result<Result<ViewState, MarkViewedError>, SendError> {
        self.control.send(mark).await
    }

    /// Removes the viewed mark of a file of a change. The answer is how I stood with it before.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn unmark_viewed(
        &self,
        mark: UnmarkViewed,
    ) -> exn::Result<Result<ViewState, MarkViewedError>, SendError> {
        self.control.send(mark).await
    }

    /// Has the forges asked now how the pull request of each of some branches stands.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn check_pull_requests(
        &self,
        check: CheckPullRequests,
    ) -> exn::Result<Result<Vec<CheckedBranch>, CheckPullRequestsError>, SendError> {
        self.control.send(check).await
    }

    /// Reads one file of a change whole, as the head that is on the screen has it.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says:
    /// [`SendError::NotServed`] from a daemon that does not know the operation yet.
    pub async fn read_file(
        &self,
        read: ReadFile,
    ) -> exn::Result<Result<FileAtHead, ReadFileError>, SendError> {
        self.control.send(read).await
    }

    /// Says something on a place of a file, as it is on the screen.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn add_comment(
        &self,
        comment: AddComment,
    ) -> exn::Result<Result<Changed, DraftError>, SendError> {
        self.control.send(comment).await
    }

    /// Has a comment that was not sent say something else.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn change_comment(
        &self,
        change: ChangeComment,
    ) -> exn::Result<Result<Changed, DraftError>, SendError> {
        self.control.send(change).await
    }

    /// Takes off a comment that was not sent. The answer is its thread, which [`restore_comment`](Self::restore_comment) puts back.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn delete_comment(
        &self,
        delete: DeleteComment,
    ) -> exn::Result<Result<Thread, DraftError>, SendError> {
        self.control.send(delete).await
    }

    /// Puts back a thread that went, as it was, with its numbers.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn restore_comment(
        &self,
        restore: RestoreComment,
    ) -> exn::Result<Result<Changed, DraftError>, SendError> {
        self.control.send(restore).await
    }

    /// Replies in the thread of a comment that was sent.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn reply(
        &self,
        reply: ReplyToThread,
    ) -> exn::Result<Result<Changed, DraftError>, SendError> {
        self.control.send(reply).await
    }

    /// Closes the thread of a comment that was sent.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn resolve_thread(
        &self,
        resolve: ResolveThread,
    ) -> exn::Result<Result<Thread, DraftError>, SendError> {
        self.control.send(resolve).await
    }

    /// Asks again for what a resolved comment asked for, with a new comment on the same place.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn reopen_thread(
        &self,
        reopen: ReopenThread,
    ) -> exn::Result<Result<Changed, DraftError>, SendError> {
        self.control.send(reopen).await
    }

    /// Puts every comment that was not sent on its way, or answers with those that are.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn take_comments_to_send(
        &self,
        take: TakeCommentsToSend,
    ) -> exn::Result<Result<Sending, DraftError>, SendError> {
        self.control.send(take).await
    }

    /// Says how the sending of a request ended.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn end_sending(
        &self,
        end: EndSending,
    ) -> exn::Result<Result<Vec<Thread>, DraftError>, SendError> {
        self.control.send(end).await
    }

    /// Finishes my draft with a verdict.
    ///
    /// Until there is an answer, the request ID stays with exactly this verdict, text and commits, and another try sends
    /// those: with anything else the daemon refuses it, when the first try made a review.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn finish_review(
        &self,
        finish: FinishReview,
    ) -> exn::Result<Result<FinishedReview, DraftError>, SendError> {
        self.control.send(finish).await
    }

    /// Reads a finished review, or my draft, as text for an agent.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn review_as_text(
        &self,
        read: ReviewAsText,
    ) -> exn::Result<Result<WrittenText, DraftError>, SendError> {
        self.control.send(read).await
    }

    /// Has the forge asked now whether the open pull request of a change can be merged, and how.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn can_merge(
        &self,
        ask: CanMerge,
    ) -> exn::Result<Result<Mergeable, CanMergeError>, SendError> {
        self.control.send(ask).await
    }

    /// Has the forge merge the open pull request of a change, as it was on the screen.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says: it may be merged then.
    pub async fn merge(&self, merge: Merge) -> exn::Result<Result<(), MergeError>, SendError> {
        self.control.send(merge).await
    }

    /// How long [`read_item_text`](Self::read_item_text) waits. The daemon gives the forge five seconds, and its answer
    /// has to come back too.
    pub const READ_ITEM_TEXT_LIMIT: Duration = Duration::from_secs(7);

    /// Has the forge asked now for the text of a pull request or an issue, which others may have written.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says, and
    /// [`SendError::Unanswered`] already after [`READ_ITEM_TEXT_LIMIT`](Self::READ_ITEM_TEXT_LIMIT): an agent waits to
    /// start.
    pub async fn read_item_text(
        &self,
        read: ReadItemText,
    ) -> exn::Result<Result<ItemText, ReadItemTextError>, SendError> {
        tokio::time::timeout(Self::READ_ITEM_TEXT_LIMIT, self.control.send(read))
            .await
            .unwrap_or_else(|_| {
                Err(SendError::Unanswered {
                    feature: <Review as Feature>::NAME,
                    operation: <ReadItemText as Operation>::NAME,
                }
                .into())
            })
    }

    /// Opens the stream of the inbox for the head that counts as unread, which starts with a snapshot.
    /// Following the other head is opening the other stream.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says: `SubjectStreamError::NotServed` when the daemon serves no inbox
    /// as a subject.
    pub async fn follow_inbox(
        &self,
        unread: Unread,
    ) -> exn::Result<CountedInboxStream, SubjectStreamError> {
        self.control
            .follow_subject::<CountedInbox>(&InboxName { unread })
            .await
    }

    /// Opens the live stream of the inbox, which starts with a snapshot. It says no read state.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says: `StreamError::NotServed` when the daemon does not mount review.
    pub async fn follow(&self) -> exn::Result<InboxStream, StreamError> {
        self.control.follow::<Review>().await
    }

    /// Opens the stream of `change`, which starts with a snapshot of what the change is, with how I stand with it
    /// for the head that its name counts.
    ///
    /// Following is how review learns that someone looks at the change: it works on it for as long as the stream is
    /// open, and no operation says so.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says: `SubjectStreamError::NotServed` when the daemon serves no stream
    /// of a change. A change that review does not know opens, and ends with `SubjectStreamError::NotKnown`.
    pub async fn follow_change(
        &self,
        change: &ChangeName,
    ) -> exn::Result<ChangeStream, SubjectStreamError> {
        self.control.follow_subject::<Change>(change).await
    }
}
