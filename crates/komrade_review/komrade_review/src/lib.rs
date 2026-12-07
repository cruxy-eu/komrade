//! Review as a sans-IO state machine: the rows its sources state, the pull requests its forges deliver,
//! the stacks their branches make, and the inbox.
//!
//! Everything goes in through [`Review::handle`], with the time, and comes out as [`Output`]s.
//! The [inbox](Inbox) is what a screen is built from, and it is generic: groups of [rows](Row),
//! each with a name, a title and whatever is [attached](Attachment) to it, and the sources with their status.
//! A [`RowSource`] states rows, in whatever shape it has them, and a [`PullRequestFeed`] delivers pull requests;
//! the edge fills and runs both.
//! Where a row names a branch, a [change](ChangeId), review hangs its pull request and its stack on it.
//! A client that looks at one change follows it, and gets what that change is [now](ChangeContent):
//! review tells each forge which pull requests someone looks at.
//! Review reads no worktree, and knows a session as something attached to a row.
//! What a change holds is read in [review's own clones](Clones), which the edge fills too:
//! review says which head to [fetch](Output::Fetch) while someone follows its change, and holds its
//! [commits and files](ChangeFiles) once they are read.
//! What each forge last said is an aggregate root, [`KnownPullRequests`], which a [store](KnownPullRequestsStore) keeps
//! from one run to the next: review says when to [save](Output::SaveKnownPullRequests) one, and starts from
//! the roots that were [loaded](Input::KnownPullRequestsLoaded). [`ReviewStores`] is every store of review as one type.

mod change;
mod commits;
mod content;
mod contracts;
mod event;
mod files;
mod forge;
mod inbox;
mod pull_request;
mod request;
mod review;
mod row;
mod source;
mod stack;
mod stores;
mod vocabulary;

pub use change::ChangeId;
pub use commits::{ChangeDiff, Commit, CommitRange, HeadToFetch};
pub use content::{ChangeContent, ChangeSummary, ChangeUpdate};
pub use contracts::{Clones, FeedError, FetchError, PullRequestFeed, ReadError, RowSource};
pub use event::ReviewEvent;
pub use files::{ChangeFiles, ChangedFile, FilesAtHead};
pub use forge::KnownPullRequests;
pub use inbox::{Group, Inbox, Row};
/// What happened to a file in a change, in the words of the diff: they are `komrade_review_diff`'s.
pub use komrade_review_diff::FileStatus;
pub use pull_request::{
    Checks, Concern, Delivery, FetchSource, ForgeStack, PullRequestId, PullRequestSummary,
};
pub use request::{Answer, RefreshError, Request, RequestId};
pub use review::{Input, Output, Review, ReviewConfig};
pub use row::{Attachment, RowsStated, StackPlace, StatedGroup, StatedRow};
pub use source::{Source, SourceStatus};
pub use stores::{KnownPullRequestsStore, KnownPullRequestsStoreError, ReviewStores};
pub use vocabulary::{
    BranchName, BranchNameError, CommitId, CommitIdError, DiffState, DiffStateError, ForgeHost,
    ForgeHostError, GroupId, PullRequestNumber, PullRequestNumberError, RowId, SourceId, Timestamp,
};
