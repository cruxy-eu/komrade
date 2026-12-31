//! Review as a sans-IO state machine: the changes it knows, the pull requests its forges deliver,
//! and the stacks they make.
//!
//! Everything goes in through [`Review::handle`], with the time, and comes out as [`Output`]s.
//! A [change](ChangeId) is the work on one branch of one repository, and review knows one while a checkout has
//! its branch or a forge has an open pull request of it: a source of checkouts
//! [states its branches](BranchesStated), and a [`PullRequestFeed`] delivers pull requests; the edge fills and runs both.
//! Review says what happened to a change as a [`ReviewEvent`], and whoever shows the changes hears those
//! and [reads](Changes) the rest: review has no row, no group and no inbox, and knows no session and no worktree.
//! A client that looks at one change follows it, and gets what that change is [now](ChangeContent):
//! review tells each forge which pull requests someone looks at, and [reads](PullRequestContent) what it says of them in
//! full.
//! What a change holds is read in [review's own clones](Clones), which the edge fills too:
//! review says which head to [fetch](Output::Fetch) while someone follows its change, and holds its
//! [commits and files](ChangeFiles) once they are read.
//! What each forge last said is an aggregate root, [`KnownPullRequests`], which a [store](KnownPullRequestsStore) keeps
//! from one run to the next: review says when to [save](Output::SaveKnownPullRequests) one, and starts from
//! the roots that were [loaded](Input::KnownPullRequestsLoaded). [`ReviewStores`] is every store of review as one type.

mod asked;
mod change;
mod changes;
mod checkout;
mod commits;
mod content;
mod contracts;
mod drafts;
mod event;
mod files;
mod forge;
mod forge_content;
mod gone;
mod item;
mod kept_diff;
mod marks;
mod merging;
mod pull_request;
mod request;
mod review;
mod review_log;
mod source;
mod stamp;
mod stores;
mod vocabulary;
mod whole_file;

pub use asked::{AskOutcome, AskedBecause, ForgeAsked, ForgeQuestion, Points};
pub use change::ChangeId;
pub use changes::{StackPlace, StackedChange, StackedPullRequest};
pub use checkout::{BranchesStated, LocalHead, Looked, StatedBranch};
pub use commits::{BaseRead, ChangeDiff, Commit, CommitRange, FetchedHead, HeadToFetch, PatchUpTo};
pub use content::{
    ChangeContent, ChangeHeads, ChangeSummary, ChangeThreads, ChangeUpdate, HeadAt, ThreadNow,
    VerdictNow,
};
pub use contracts::{
    Clones, ContentError, FeedError, FetchError, PullRequestContent, PullRequestFeed,
    PullRequestMerge, ReadError,
};
pub use drafts::{
    DiffNotSaved, DraftAnswer, DraftError, DraftRequest, FileOf, FilesRead, KeptReviewLog,
    ListedReviewLog, ListedReviewLogs, ReviewLogNotLoaded, ReviewLogNotSaved, ReviewLogSummary,
};
pub use event::{ChangeHead, KnownSince, PullRequestNews, ReviewEvent};
pub use files::{ChangeFiles, ChangedFile, FilesAtHead};
pub use forge::{KnownMerges, KnownPullRequests};
pub use forge_content::{
    CheckState, ContentNow, ForgeCheck, ForgeChecks, ForgeContent, ForgeVerdict, Happened,
    KeptContent, KnownContent, LastSaid, LongText, Opened, Pushed, Shown, TextLimits, Timeline,
    TimelineEntry,
};
pub use item::{
    AskForge, Extent, ForgeItem, FoundTitles, IssueState, ItemKind, ItemText, ItemTextError,
    LookedUp, PullRequestState, TitleWords, TitlesKnown,
};
pub use kept_diff::{KeptDiff, KeptDiffError};
/// What happened to a file in a change, in the words of the diff: they are `komrade_review_diff`'s.
pub use komrade_review_diff::FileStatus;
/// What is new between two diffs, and by which lines: `komrade_review_diff`'s as well.
pub use komrade_review_diff::{FileSince, LineRange, NewLines, NewSince};
/// What a viewed mark keeps of the patch of a file, which is `komrade_review_diff`'s too.
pub use komrade_review_diff::{PatchHash, PatchHashError};
pub use marks::{
    ChangeMarks, CommitsSince, FileMarks, ReadState, SinceMark, SinceSeen, SinceVerdict, ViewState,
};
pub use merging::{
    CanMergeError, ChecksAtMerge, FailedChecks, MergeEnded, MergeError, MergeMethod, MergeStands,
    MergeWhat, Mergeable, MergeableError, NotMerged, ReviewsAtMerge, StopsMerge,
};
pub use pull_request::{
    CheckCounts, CheckedBranch, CheckedPullRequest, Checks, Concern, Delivery, FeedNews,
    FetchSource, ForgeStack, MergedAt, MergedBranch, MergedDetails, MergedPullRequest, MergesFound,
    PullRequestId, PullRequestSummary, Unmerged, UnmergedState,
};
pub use request::{
    Answer, MarkError, MarkMoves, MarkSeenError, MarkViewedError, MarkedRead, RefreshError,
    Request, Ticket,
};
pub use review::{Changes, FetchFrom, ForgeSwitch, Input, Output, Review, ReviewConfig};
pub use review_log::{
    Caller, Changed, Comment, CommentError, CommentId, DiffAtHead, EndError, Ended, FileHash,
    FileHashError, FinishError, FinishedReview, LastVerdict, NamedThread, NewComment, OldLines,
    OnThePlace, PlacedAt, Places, Reply, ReplyBy, ReplyWaits, Resolved, ResolvedBy, ReviewId,
    ReviewLog, ReviewLogError, ReviewLogParts, ReviewText, ReviewedDiff, Sending, SendingEnded,
    Sent, Sits, Stands, TakeError, Thread, ThreadId, ToSend, Verdict,
};
pub use source::{Source, SourceKind, SourceStatus};
pub use stamp::{
    Given, Says, SaysError, Stamp, StampError, StampKind, Suggestion, SuggestionError, Words,
    WordsError,
};
pub use stores::{
    ChangeMarksStore, ChangeMarksStoreError, DiffStore, DiffStoreError, KnownContentStore,
    KnownContentStoreError, KnownPullRequestsStore, KnownPullRequestsStoreError, LoadedChangeMarks,
    ReviewStore, ReviewStoreError, ReviewStores,
};
pub use vocabulary::{
    BranchName, BranchNameError, CommitId, CommitIdError, DiffState, DiffStateError, ForgeHost,
    ForgeHostError, PullRequestNumber, PullRequestNumberError, SourceId, Timestamp,
};
pub use whole_file::FileAtHead;
