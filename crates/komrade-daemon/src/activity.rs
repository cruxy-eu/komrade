//! Whether anyone is looking at the machine overview. While nobody is, the
//! daemon stops refreshing it.

use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

/// When the overview was last read.
pub(crate) struct Activity {
    last_read: Mutex<Instant>,
    /// How long after the last read the daemon goes idle.
    idle_after: Duration,
    woken: Notify,
}

impl Activity {
    /// Active as of now, so a daemon that just started fills its caches.
    /// Idle once nothing was read for `idle_after`.
    pub(crate) fn new(idle_after: Duration) -> Self {
        Self {
            last_read: Mutex::new(Instant::now()),
            idle_after,
            woken: Notify::new(),
        }
    }

    /// Record a read. Returns whether the daemon was idle, which means what
    /// it knows is old.
    pub(crate) fn touch(&self) -> bool {
        let was_idle = self.is_idle();
        *self.last_read.lock().unwrap() = Instant::now();
        self.woken.notify_waiters();
        was_idle
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.last_read.lock().unwrap().elapsed() >= self.idle_after
    }

    /// Return at once while active; while idle, wait for the next read.
    pub(crate) async fn wait_until_active(&self) {
        loop {
            let woken = self.woken.notified();
            tokio::pin!(woken);
            // Registered before the check, so a read in between is not missed.
            woken.as_mut().enable();
            if !self.is_idle() {
                return;
            }
            woken.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test(start_paused = true)]
    async fn idle_once_nothing_was_read_for_the_configured_time() {
        let activity = Activity::new(Duration::from_secs(60));
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.touch());

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(activity.is_idle());
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_reports_that_the_daemon_was_idle_and_wakes_it() {
        let activity = Activity::new(Duration::from_secs(60));
        tokio::time::advance(Duration::from_secs(60)).await;

        assert!(activity.touch());
        assert!(!activity.is_idle());
        assert!(!activity.touch());
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_returns_at_once_while_active_and_on_a_read_while_idle() {
        let activity = Arc::new(Activity::new(Duration::from_secs(60)));
        activity.wait_until_active().await;

        tokio::time::advance(Duration::from_secs(60)).await;
        let waiting = tokio::spawn({
            let activity = Arc::clone(&activity);
            async move { activity.wait_until_active().await }
        });
        tokio::time::advance(Duration::from_secs(600)).await;
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        activity.touch();
        waiting.await.unwrap();
    }
}
