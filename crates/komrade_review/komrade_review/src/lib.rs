//! Review as a sans-IO state machine: my checkouts as changes, the pull request that the forge of each last delivered,
//! the stacks they make, and the inbox with the sources it is built from.
//!
//! Everything goes in through [`Review::handle`], with the time, and comes out as [`Output`]s.
//! A checkout of mine makes a row, and a forge's pull request is attached to the row of its repository and branch.
//! The sessions state my checkouts as an event that the composition root routes in,
//! and the forges reach review through [`PullRequestFeed`], which the edge fills and runs.
//! Review reads no worktree: what git knows of a checkout is not here.

mod change;
mod checkout;
mod contracts;
mod event;
mod forge;
mod inbox;
mod pull_request;
mod request;
mod review;
mod source;
mod stack;
mod vocabulary;

pub use change::{Change, ChangeId};
pub use checkout::Checkout;
pub use contracts::{FeedError, PullRequestFeed};
pub use event::ReviewEvent;
pub use inbox::{Entry, Group, Inbox};
pub use pull_request::{Checks, Concern, Delivery, FetchSource, PullRequestSummary};
pub use request::{Answer, RefreshError, Request, RequestId};
pub use review::{Input, Output, Review, ReviewConfig};
pub use source::{Source, SourceKind, SourceStatus};
pub use vocabulary::{
    BranchName, BranchNameError, CommitId, CommitIdError, DiffState, DiffStateError, ForgeHost,
    ForgeHostError, ProjectLabel, PullRequestNumber, PullRequestNumberError, Timestamp,
};
