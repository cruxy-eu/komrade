//! Whether anyone is looking at the machine overview. While nobody is, the
//! daemon stops refreshing it.

use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

/// When the overview was last read.
pub(crate) struct Activity {
    last_read: Mutex<Instant>,
    woken: Notify,
}

impl Activity {
    /// How long after the last read the daemon goes idle.
    const IDLE_AFTER: Duration = Duration::from_secs(60);

    /// Active as of now, so a daemon that just started fills its caches.
    pub(crate) fn new() -> Self {
        Self {
            last_read: Mutex::new(Instant::now()),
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
        self.last_read.lock().unwrap().elapsed() >= Self::IDLE_AFTER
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
    async fn idle_after_a_minute_without_a_read() {
        let activity = Activity::new();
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
        let activity = Activity::new();
        tokio::time::advance(Duration::from_secs(60)).await;

        assert!(activity.touch());
        assert!(!activity.is_idle());
        assert!(!activity.touch());
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_returns_at_once_while_active_and_on_a_read_while_idle() {
        let activity = Arc::new(Activity::new());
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
