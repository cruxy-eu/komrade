//! Whether anyone is looking at the machine overview. While nobody is, or
//! once it is told to stop, the daemon stops refreshing it.

use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

/// What a read of the overview found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Read {
    /// The daemon was idle, which means what it knows is old.
    pub(crate) was_idle: bool,
    /// The daemon had been told to stop.
    pub(crate) was_stopped: bool,
    /// Nobody read for longer than an open picker leaves between its
    /// reads: someone started looking.
    pub(crate) after_a_pause: bool,
}

/// When the overview was last read.
pub(crate) struct Activity {
    /// `None` once told to stop, until the next read.
    last_read: Mutex<Option<Instant>>,
    /// How long after the last read the daemon goes idle.
    idle_after: Duration,
    woken: Notify,
}

impl Activity {
    /// Longer than an open picker leaves between its reads.
    const PAUSE: Duration = Duration::from_secs(30);

    /// Active as of now, so a daemon that just started fills its caches;
    /// unless `stopped`, as it then waits for the first read.
    /// Idle once nothing was read for `idle_after`.
    pub(crate) fn new(idle_after: Duration, stopped: bool) -> Self {
        Self {
            last_read: Mutex::new((!stopped).then(Instant::now)),
            idle_after,
            woken: Notify::new(),
        }
    }

    /// Record a read, which makes the daemon active.
    pub(crate) fn touch(&self) -> Read {
        let previous = self.last_read.lock().unwrap().replace(Instant::now());
        self.woken.notify_waiters();
        let quiet_for = |time: Duration| previous.is_none_or(|read| read.elapsed() >= time);
        Read {
            was_idle: quiet_for(self.idle_after),
            was_stopped: previous.is_none(),
            after_a_pause: quiet_for(Self::PAUSE),
        }
    }

    /// Go idle now, until the next read.
    pub(crate) fn stop(&self) {
        *self.last_read.lock().unwrap() = None;
    }

    /// Whether it was told to stop and nothing was read since.
    pub(crate) fn is_stopped(&self) -> bool {
        self.last_read.lock().unwrap().is_none()
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.last_read
            .lock()
            .unwrap()
            .is_none_or(|read| read.elapsed() >= self.idle_after)
    }

    /// When the daemon goes idle, unless something is read before that.
    /// `None` while it is told to stop.
    pub(crate) fn idle_at(&self) -> Option<Instant> {
        (*self.last_read.lock().unwrap()).map(|read| read + self.idle_after)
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
        let activity = Activity::new(Duration::from_secs(60), false);
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.touch().was_idle);

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(activity.is_idle());
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_reports_that_the_daemon_was_idle_and_wakes_it() {
        let activity = Activity::new(Duration::from_secs(60), false);
        tokio::time::advance(Duration::from_secs(60)).await;

        assert!(activity.touch().was_idle);
        assert!(!activity.is_idle());
        assert!(!activity.touch().was_idle);
    }

    #[tokio::test(start_paused = true)]
    async fn stopped_is_idle_until_the_next_read() {
        let activity = Activity::new(Duration::from_secs(60), false);
        activity.stop();
        assert!(activity.is_idle());

        let read = activity.touch();
        assert!(read.was_idle && read.was_stopped && read.after_a_pause);
        assert!(!activity.is_idle());
        assert!(!activity.touch().was_stopped);

        assert!(Activity::new(Duration::from_secs(60), true).is_idle());
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_after_a_pause_is_someone_starting_to_look() {
        let activity = Activity::new(Duration::from_secs(600), false);
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(!activity.touch().after_a_pause);

        tokio::time::advance(Duration::from_secs(30)).await;
        let read = activity.touch();
        assert!(read.after_a_pause && !read.was_idle);
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_returns_at_once_while_active_and_on_a_read_while_idle() {
        let activity = Arc::new(Activity::new(Duration::from_secs(60), false));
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
