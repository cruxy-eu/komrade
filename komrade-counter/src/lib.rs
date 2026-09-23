//! Generic monotonic counters and a registry of them by name.
//!
//! Nothing domain-specific: a [`Counters`] registry hands out named [`Counter`]s
//! (`counters.get("issue")`), each yielding strictly increasing `u64`s. Any
//! sequence (issue numbers, and later others) draws from its own named counter.

use std::future::Future;

/// An error raised while allocating a counter value.
#[derive(Debug, thiserror::Error)]
pub enum CounterError {
    /// The backing store failed.
    #[error("counter backend error: {0}")]
    Backend(String),
}

/// A single monotonic counter.
pub trait Counter: Send + Sync {
    /// The next value: strictly greater than every value returned before.
    fn next(&self) -> impl Future<Output = Result<u64, CounterError>> + Send;
}

/// A registry of named [`Counter`]s.
pub trait Counters: Send + Sync {
    type Counter: Counter;

    /// The counter registered under `name` (created on first use).
    fn get(&self, name: &str) -> Self::Counter;
}
