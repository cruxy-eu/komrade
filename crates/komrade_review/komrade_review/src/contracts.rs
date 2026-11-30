//! What review needs from outside, as contracts that the edge fills and runs.
//!
//! Review runs none of these methods: `komrade_review_server` awaits them,
//! and hands what they return to [`Review::handle`](crate::Review::handle) as an [`Input`](crate::Input).
//! A failure reaches review as the error on top, a value; the edge logs the tree below it.

use std::collections::BTreeSet;

use exn::Exn;
use komrade_kernel::Repository;

use crate::checkout::{CheckoutId, LocalChange, WatchedCheckout};
use crate::pull_request::Delivery;
use crate::vocabulary::Timestamp;

/// Git's side of review: what the checkouts hold, read through git on the machine of each.
pub trait LocalChanges: Send + Sync {
    /// Look at these checkouts from now on, and at no other, and read each of them now.
    ///
    /// Review hands the same set again when a client asks it to look again.
    fn watch(&self, checkouts: Vec<WatchedCheckout>) -> impl Future<Output = ()> + Send;

    /// The state of the next checkout that changed, or why it could not be read.
    fn next(&self) -> impl Future<Output = Result<LocalChange, Exn<LocalChangesError>>> + Send;
}

/// Why git's side could not read a checkout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LocalChangesError {
    /// The worktree is not there any more. Review forgets what git said of it.
    #[error("the worktree of `{checkout}` is gone")]
    WorktreeGone { checkout: CheckoutId },
    /// The worktree is there, and git could not read it. Review keeps what git said last.
    #[error("the worktree of `{checkout}` could not be read")]
    Unreadable { checkout: CheckoutId },
}

impl LocalChangesError {
    pub fn checkout(&self) -> &CheckoutId {
        match self {
            Self::WorktreeGone { checkout } | Self::Unreadable { checkout } => checkout,
        }
    }
}

/// The feed of one forge: the open pull requests of the repositories review watches there.
///
/// A feed rests until it is told to work.
/// How it knows, by polling or by being told, is its own matter: it hands over whole repositories either way.
pub trait PullRequestFeed: Send + Sync {
    /// Follow these repositories from now on, and no other.
    fn follow(&self, repositories: BTreeSet<Repository>) -> impl Future<Output = ()> + Send;

    /// Someone follows review: bring every followed repository up to date, and keep it so.
    fn work(&self) -> impl Future<Output = ()> + Send;

    /// Nobody follows review: ask the forge nothing until told to work.
    fn rest(&self) -> impl Future<Output = ()> + Send;

    /// Ask for this repository at once.
    fn ask_now(&self, repository: Repository) -> impl Future<Output = ()> + Send;

    /// The next delivery, or why a repository could not be asked.
    fn next(&self) -> impl Future<Output = Result<Delivery, Exn<FeedError>>> + Send;
}

/// Why a feed could not bring a repository. Each leaves what was known in place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FeedError {
    #[error("not signed in to the forge of `{repository}`")]
    NotSignedIn { repository: Repository },
    #[error("`{repository}` is not there, or not mine to read")]
    NotFound { repository: Repository },
    #[error("the forge of `{repository}` asks to wait until {until}")]
    AskedToWait {
        repository: Repository,
        until: Timestamp,
    },
    #[error("the forge of `{repository}` cannot be reached: {reason}")]
    Unreachable {
        repository: Repository,
        reason: String,
    },
}

impl FeedError {
    pub fn repository(&self) -> &Repository {
        match self {
            Self::NotSignedIn { repository }
            | Self::NotFound { repository }
            | Self::AskedToWait { repository, .. }
            | Self::Unreachable { repository, .. } => repository,
        }
    }
}
