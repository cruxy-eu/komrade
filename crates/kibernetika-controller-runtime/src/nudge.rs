//! Nudges: a hint that something changed, so the next pass should not wait.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

/// Wakes the reconcile loop early.
///
/// Nudges only make reconciliation faster: a lost one is caught by the next
/// periodic sweep.
#[derive(Debug, Clone, Default)]
pub struct Nudge(Arc<Notify>);

impl Nudge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask for a pass soon; a nudge while a pass runs triggers one more.
    pub fn nudge(&self) {
        self.0.notify_one();
    }

    /// Wait for a nudge, or at most `timeout`.
    pub(crate) async fn wait(&self, timeout: Duration) {
        let _ = tokio::time::timeout(timeout, self.0.notified()).await;
    }
}
