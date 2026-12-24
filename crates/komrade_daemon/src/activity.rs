//! Whether the daemon counts as active or as idle.
//!
//! The daemon looks at nothing by the clock any more, so this is only what the menu bar item shows and sets.

use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

/// What the daemon was when it was told to be active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Before {
    pub(crate) was_idle: bool,
    /// It had been told to stop.
    pub(crate) was_stopped: bool,
}

/// When the daemon was last told to be active.
pub(crate) struct Activity {
    /// `None` once told to stop, until it is told to start.
    started: Mutex<Option<Instant>>,
    /// How long after that the daemon goes idle.
    idle_after: Duration,
}

impl Activity {
    /// Active as of now, unless `stopped`. Idle once `idle_after` has passed.
    pub(crate) fn new(idle_after: Duration, stopped: bool) -> Self {
        Self {
            started: Mutex::new((!stopped).then(Instant::now)),
            idle_after,
        }
    }

    /// Be active from now on.
    pub(crate) fn start(&self) -> Before {
        let previous = self.started.lock().unwrap().replace(Instant::now());
        Before {
            was_idle: previous.is_none_or(|started| started.elapsed() >= self.idle_after),
            was_stopped: previous.is_none(),
        }
    }

    /// Go idle now, until it is started.
    pub(crate) fn stop(&self) {
        *self.started.lock().unwrap() = None;
    }

    /// Whether it was told to stop and not started since.
    pub(crate) fn is_stopped(&self) -> bool {
        self.started.lock().unwrap().is_none()
    }

    pub(crate) fn is_idle(&self) -> bool {
        let started = *self.started.lock().unwrap();
        started.is_none_or(|started| started.elapsed() >= self.idle_after)
    }

    /// When the daemon goes idle, unless it is started again before that. `None` while it is told to stop.
    pub(crate) fn idle_at(&self) -> Option<Instant> {
        (*self.started.lock().unwrap()).map(|started| started + self.idle_after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn idle_once_the_configured_time_has_passed_since_it_started() {
        let activity = Activity::new(Duration::from_secs(60), false);
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.start().was_idle);

        tokio::time::advance(Duration::from_secs(59)).await;
        assert!(!activity.is_idle());

        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(activity.is_idle());
        assert!(activity.start().was_idle);
        assert!(!activity.is_idle());
    }

    #[tokio::test(start_paused = true)]
    async fn stopped_is_idle_until_it_is_started() {
        let activity = Activity::new(Duration::from_secs(60), false);
        activity.stop();
        assert!(activity.is_idle());

        let before = activity.start();
        assert!(before.was_idle && before.was_stopped);
        assert!(!activity.is_idle());
        assert!(!activity.start().was_stopped);

        assert!(Activity::new(Duration::from_secs(60), true).is_idle());
    }
}
