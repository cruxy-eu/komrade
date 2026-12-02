//! Review as a sans-IO state machine: the pull requests that concern me as changes, what the forge of each last said,
//! the stacks they make, and the inbox with the reason of every entry.
//!
//! Everything goes in through [`Review::handle`], with the time, and comes out as [`Output`]s.
//! The forges reach review through [`PullRequestFeed`], which the edge fills and runs.
//! Review knows no session, no worktree and no checkout: a change is a pull request.

mod change;
mod contracts;
mod event;
mod forge;
mod inbox;
mod pull_request;
mod request;
mod review;
mod stack;
mod vocabulary;

pub use change::{Change, ChangeId};
pub use contracts::{FeedError, PullRequestFeed};
pub use event::ReviewEvent;
pub use forge::ForgeStatus;
pub use inbox::{Entry, Group, Inbox, Reason};
pub use pull_request::{Checks, Concern, Delivery, FetchSource, PullRequestSummary};
pub use request::{Answer, RefreshError, Request, RequestId};
pub use review::{Input, Output, Review, ReviewConfig};
pub use vocabulary::{
    BranchName, BranchNameError, CommitId, CommitIdError, DiffState, DiffStateError, ForgeHost,
    ForgeHostError, PullRequestNumber, PullRequestNumberError, Timestamp,
};
