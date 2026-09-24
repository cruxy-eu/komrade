//! A Kubernetes-like controller runtime: how controllers run.
//!
//! A [`Controller`] brings actual state towards desired state in one pass over
//! everything it manages. [`run`] repeats that pass forever: periodically, and
//! sooner when a [`Nudge`] says something changed. Passes are level-triggered,
//! so a lost nudge only delays the next pass.

mod nudge;

use std::future::Future;
use std::time::Duration;

pub use nudge::Nudge;

/// Brings actual state towards desired state.
pub trait Controller: Send + Sync {
    /// One pass over everything the controller manages.
    fn reconcile_all(&self) -> impl Future<Output = ()> + Send;
}

/// Reconcile every `interval`, or sooner when `nudge`d; forever.
pub async fn run<C: Controller>(controller: C, nudge: Nudge, interval: Duration) {
    loop {
        controller.reconcile_all().await;
        nudge.wait(interval).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Clone, Default)]
    struct Counting(Arc<AtomicUsize>);

    impl Controller for Counting {
        async fn reconcile_all(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reconciles_at_once_then_when_nudged_or_the_interval_passes() {
        let passes = Counting::default();
        let nudge = Nudge::new();
        let interval = Duration::from_secs(60);
        tokio::spawn(run(passes.clone(), nudge.clone(), interval));
        let count = || passes.0.load(Ordering::SeqCst);

        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(count(), 1);

        nudge.nudge();
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(count(), 2);

        tokio::time::sleep(interval).await;
        assert_eq!(count(), 3);
    }
}
