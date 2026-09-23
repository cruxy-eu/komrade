//! Issue-number allocation: a generator function over a generic counter.
//!
//! Minting an issue number is a domain decision, kept out of storage: it draws
//! the next value from the `"issue"` counter and wraps it as an [`IssueNumber`].

use komrade_counter::{Counter, CounterError, Counters};
use komrade_kernel::IssueNumber;

/// The counter name issues draw their numbers from.
const ISSUE_COUNTER: &str = "issue";

/// An error raised while allocating an issue number.
#[derive(Debug, thiserror::Error)]
pub enum NumberError {
    /// The underlying counter failed.
    #[error("number generator backend error: {0}")]
    Backend(String),
}

/// Allocates issue numbers from a counter registry.
///
/// An extension trait on [`IssueNumber`] so callers write `IssueNumber::next(&counters)`
/// rather than importing a free function.
pub trait NextIssueNumber {
    /// The next unused issue number, drawn from the `"issue"` counter.
    fn next(
        counters: &impl Counters,
    ) -> impl std::future::Future<Output = Result<IssueNumber, NumberError>> + Send;
}

impl NextIssueNumber for IssueNumber {
    async fn next(counters: &impl Counters) -> Result<IssueNumber, NumberError> {
        let value = counters
            .get(ISSUE_COUNTER)
            .next()
            .await
            .map_err(|e: CounterError| NumberError::Backend(e.to_string()))?;
        Ok(IssueNumber::from(value))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use komrade_counter::{Counter, CounterError, Counters};

    use super::*;

    #[derive(Clone, Default)]
    struct MemCounters {
        value: Arc<AtomicU64>,
    }
    struct MemCounter {
        value: Arc<AtomicU64>,
    }
    impl Counters for MemCounters {
        type Counter = MemCounter;
        fn get(&self, _name: &str) -> MemCounter {
            MemCounter {
                value: self.value.clone(),
            }
        }
    }
    impl Counter for MemCounter {
        async fn next(&self) -> Result<u64, CounterError> {
            Ok(self.value.fetch_add(1, Ordering::Relaxed) + 1)
        }
    }

    #[tokio::test]
    async fn maps_counter_values_to_issue_numbers() {
        let counters = MemCounters::default();
        assert_eq!(
            IssueNumber::next(&counters).await.unwrap(),
            IssueNumber::from(1)
        );
        assert_eq!(
            IssueNumber::next(&counters).await.unwrap(),
            IssueNumber::from(2)
        );
    }
}
