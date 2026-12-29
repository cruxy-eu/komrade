//! What I wrote about each change. There is no table for it yet, and no operation that writes any.

use komrade_review::{ChangeId, ReviewLog, ReviewStore, ReviewStoreError};

/// The store of the review logs until they have their table: it holds none, and says so when it is to keep one.
pub struct NoReviewLogs;

impl ReviewStore for NoReviewLogs {
    async fn load(&self, _: &ChangeId) -> Result<Option<ReviewLog>, ReviewStoreError> {
        Ok(None)
    }

    async fn save(&self, _: &ReviewLog) -> Result<(), ReviewStoreError> {
        Err(ReviewStoreError::Failed {
            reason: "the archive has no table for it yet".to_owned(),
        })
    }

    async fn remove(&self, _: &ChangeId) -> Result<(), ReviewStoreError> {
        Ok(())
    }
}
