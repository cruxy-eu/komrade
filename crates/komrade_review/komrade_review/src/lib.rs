//! Review as a sans-IO state machine: the changes of my checkouts, what git and the forges know of each,
//! the stacks they make, which repositories are watched, and the inbox with the reason of every entry.
//!
//! Everything goes in through [`Review::handle`], with the time, and comes out as [`Output`]s.
//! Git and the forges reach review through [`LocalChanges`] and [`PullRequestFeed`], which the edge fills and runs.

mod change;
mod checkout;
mod contracts;
mod event;
mod inbox;
mod pull_request;
mod request;
mod review;
mod stack;
mod vocabulary;
mod watching;

pub use change::{Change, ChangeId};
pub use checkout::{Checkout, CheckoutId, CheckoutState, LocalChange, WatchedCheckout};
pub use contracts::{FeedError, LocalChanges, LocalChangesError, PullRequestFeed};
pub use event::ReviewEvent;
pub use inbox::{Entry, Group, Inbox, Reason};
pub use pull_request::{Checks, Delivery, PullRequestSummary};
pub use request::{Answer, RefreshError, Request, RequestId};
pub use review::{Input, Output, Review, ReviewConfig};
pub use vocabulary::{
    BranchName, BranchNameError, CommitId, CommitIdError, DiffState, DiffStateError, ProjectLabel,
    PullRequestNumber, PullRequestNumberError, Timestamp,
};
pub use watching::ForgeStatus;
