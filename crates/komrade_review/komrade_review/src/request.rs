//! What a client asks of review, and what review answers.

use komrade_kernel::Repository;

/// One request of a client, as the edge numbers it: the [`Answer`](crate::Output::Answer) that ends it names the same.
///
/// The edge hands out the numbers, and review keeps them only until it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn number(self) -> u64 {
        self.0
    }
}

/// What a client asks of review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Look at the checkouts again, and ask the forge of `repository` now, or of every watched repository.
    Refresh { repository: Option<Repository> },
}

/// What review answers a [`Request`] with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Refreshed(Result<(), RefreshError>),
}

/// Why review did not refresh.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefreshError {
    /// No checkout names the repository, so review holds nothing of it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}
