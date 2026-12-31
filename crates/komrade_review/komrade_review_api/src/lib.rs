//! What review says over the control plane, as types of its own.
//!
//! `docs/specs/architecture/control-plane.md` describes [review on the control plane](Review):
//! its operations, each with its answer and its error, the [inbox](Inbox) as its live state,
//! and each [change](Change) as a subject with a live state of its own.
//! These types share nothing with the logic behind them, in `komrade_review`:
//! `komrade_review_server` maps between the two, so a change inside review never changes what travels by accident.
//!
//! | Type | Is |
//! |---|---|
//! | [`Review`] | The feature, as the types that travel for it. |
//! | [`ReviewOperation`] | Every operation of review, as one value. |
//! | [`Refresh`], [`RefreshError`] | The operation `refresh`, and why it failed. |
//! | [`MarkRead`], [`MarkedRead`], [`MarkUnread`], [`MarkError`] | The operations `mark-read` and `mark-unread`, and why one failed. |
//! | [`MarkSeen`], [`UnmarkSeen`], [`SeenMark`], [`MarkSeenError`] | The operations `mark-seen` and `unmark-seen`, the mark that each replaced, and why none was set. |
//! | [`MarkViewed`], [`UnmarkViewed`], [`ViewState`], [`MarkViewedError`] | The operations `mark-viewed` and `unmark-viewed`, how I stood with the file before, and why one failed. |
//! | [`CheckPullRequests`], [`CheckedBranch`], [`CheckPullRequestsError`] | The operation `check-pull-requests`, what it answers of each branch, and why it failed. |
//! | [`ReadItemText`], [`ItemText`], [`ReadItemTextError`] | The operation `read-item-text`, the text of a pull request or an issue, and why there is none. |
//! | [`Merge`], [`CanMerge`], [`Mergeable`], [`CanMergeError`], [`MergeError`] | The operations `merge` and `can-merge`, what the forge says of the pull request, and why nothing was merged. |
//! | [`ReadFile`], [`FileAtHead`], [`FileText`], [`ReadFileError`] | The operation `read-file`, one file whole as a head has it, and why it was not read. |
//! | [`AddComment`], [`ChangeComment`], [`DeleteComment`], [`RestoreComment`], [`OnThePlace`], [`Changed`] | What I write on the code: a comment with a [stamp](StampKind), words or both, and what an operation on one answers. |
//! | [`ReplyToThread`], [`ResolveThread`], [`ReopenThread`], [`TakeCommentsToSend`], [`Sending`], [`EndSending`] | Replying in a thread, closing it and asking again, and how the comments go to an agent. |
//! | [`FinishReview`], [`FinishedReview`], [`ReviewAsText`] | Finishing my draft with a [`Verdict`], what it answers, and a review as text for an agent. |
//! | [`LastVerdict`], [`SinceVerdict`] | My last verdict on a change, with what came after it. |
//! | [`DraftError`] | Why nothing was done with what I wrote. |
//! | [`Threads`], [`ThreadNow`], [`Thread`], [`Sits`], [`Stands`] | What I wrote, as live state of a change: each thread, where it is now and how it stands. |
//! | [`Inbox`], [`InboxChange`] | The live state, and what its sources or one group of it are now. |
//! | [`CountedInbox`], [`InboxName`], [`Unread`] | The inbox as a subject, named by the head that counts as unread. |
//! | [`Row`], [`Attachment`], [`CheckoutAt`], [`MergedDetails`], [`UnmergedState`], [`ReadState`] | A row of the inbox, what can be attached to one, and how I stand with it. A row needs nothing attached. |
//! | [`Change`], [`ChangeName`] | One change, as a subject that a client follows while it looks at it, and what names it. |
//! | [`ChangeContent`], [`ContentChange`], [`Heads`], [`HeadAt`], [`HeadsNow`] | The live state of a change, what one part of it is now, and its heads. |
//! | [`ChangeFiles`], [`FilesAtHead`], [`ChangedFile`] | The commits and the files of a change at its head, each file with its patch, or why they are not there. |
//! | [`FileMarks`], [`SinceSeen`], [`FileSince`], [`LineRange`], [`FilesMarked`] | How I stand with these files: which lines are new since my last look, and which files I viewed. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_review_api::Refresh;
//!
//! let refresh = Refresh { repository: Some("github.com/acme/widgets".parse().unwrap()) };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&refresh)).unwrap(),
//!     serde_json::json!({ "operation": "refresh", "repository": "github.com/acme/widgets" }),
//! );
//! ```

mod change;
mod content;
mod draft;
mod inbox;
mod merge;
mod operation;
mod review;
mod thread;

pub use change::{
    Change, ChangeContent, ChangeFiles, ChangeName, ChangeSummary, ChangedFile, Commit,
    ContentChange, FetchFailure, FileMarks, FileSince, FileStatus, FilesAtHead, FilesMarked,
    HeadAt, Heads, HeadsNow, LineRange, SinceSeen, StackPlace, StackedChange, StackedPullRequest,
};

pub use content::{
    Check, CheckState, ContentNow, ContentState, ForgeVerdict, Happened, HeadChecks, LastSaid,
    LongText, Opened, PullRequestContent, Pushed, ReadContent, Shown, Timeline, TimelineEntry,
    WhyNotRead,
};
pub use draft::{
    AddComment, ChangeComment, Changed, DeleteComment, DraftError, EndSending, NamedThread,
    OnThePlace, ReopenThread, ReplyToThread, ResolveThread, RestoreComment, Says, Sending,
    SendingEnded, TakeCommentsToSend,
};
pub use inbox::{
    Adoption, Attachment, CheckoutAt, Checks, Concern, CountedInbox, ForgeError, Group, Inbox,
    InboxChange, InboxName, Looked, MergedDetails, PullRequest, ReadState, Row, Source, SourceKind,
    SourceStatus, Timestamp, UnmergedState, Unread,
};
pub use merge::{
    CanMerge, CanMergeError, ChecksAtMerge, FailedChecks, Merge, MergeError, MergeMethod,
    MergeStands, Mergeable, ReviewsAtMerge, StopsMerge,
};
pub use operation::{
    BranchToCheck, CheckPullRequests, CheckPullRequestsError, CheckedBranch, CheckedPullRequest,
    FileAtHead, FileText, ItemText, MarkError, MarkMoves, MarkRead, MarkSeen, MarkSeenError,
    MarkUnread, MarkViewed, MarkViewedError, MarkedRead, ReadFile, ReadFileError, ReadItemText,
    ReadItemTextError, Refresh, RefreshError, Review, ReviewOperation, SeenMark, UnmarkSeen,
    UnmarkViewed, ViewState,
};
pub use review::{
    FinishReview, FinishedReview, LastVerdict, ReviewAsText, ReviewedDiff, SinceVerdict, Verdict,
};
pub use thread::{
    AtBase, ChangeHead, Clue, CodeLines, Columns, Comment, Given, Place, Reply, ReplyBy,
    ReplyStands, ResolvedBy, Sits, Span, Stamp, StampKind, Stands, Thread, ThreadNow, Threads,
    Words, Written, WrittenLines, WrittenText,
};
