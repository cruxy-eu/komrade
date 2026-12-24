//! Whether the daemon is active or idle: active while somebody looks and for some time after that or after it was
//! started, and idle after that and once it is told to stop.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// What the daemon was when something made it active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Before {
    pub(crate) was_idle: bool,
    /// It had been told to stop.
    pub(crate) was_stopped: bool,
}

/// Why the daemon is active, or that it is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attention {
    /// Somebody looks.
    LookedAt,
    /// Nobody does: somebody did, or started it, lately.
    Started,
    /// That was a while ago.
    Idle,
    /// It was told to stop, and nobody began to look since. Somebody who looked already may still do.
    Stopped,
}

pub(crate) struct Activity {
    state: Mutex<State>,
    /// How long the daemon stays active with nobody looking.
    idle_after: Duration,
}

struct State {
    is_looked_at: bool,
    /// When somebody last looked or started it. `None` once told to stop.
    last: Option<Instant>,
}

impl Activity {
    /// Active as of now, unless `stopped`, with nobody looking.
    pub(crate) fn new(idle_after: Duration, stopped: bool) -> Self {
        Self {
            state: Mutex::new(State {
                is_looked_at: false,
                last: (!stopped).then(Instant::now),
            }),
            idle_after,
        }
    }

    /// Be active from now on.
    pub(crate) fn start(&self) -> Before {
        let attention = self.attention();
        self.state().last = Some(Instant::now());
        Before {
            was_idle: matches!(attention, Attention::Idle | Attention::Stopped),
            was_stopped: attention == Attention::Stopped,
        }
    }

    /// Go idle now, also while somebody looks.
    pub(crate) fn stop(&self) {
        self.state().last = None;
    }

    /// Somebody looks from now on, which starts it.
    pub(crate) fn looked_at(&self) -> Before {
        let before = self.start();
        self.state().is_looked_at = true;
        before
    }

    /// Nobody looks any more.
    pub(crate) fn left(&self) {
        let mut state = self.state();
        state.is_looked_at = false;
        // One that was stopped stays so.
        state.last = state.last.map(|_| Instant::now());
    }

    pub(crate) fn attention(&self) -> Attention {
        let state = self.state();
        match state.last {
            None => Attention::Stopped,
            Some(_) if state.is_looked_at => Attention::LookedAt,
            Some(last) if last.elapsed() < self.idle_after => Attention::Started,
            Some(_) => Attention::Idle,
        }
    }

    /// When the daemon goes idle by itself, while nothing else happens. `None` when it does not.
    pub(crate) fn idle_at(&self) -> Option<Instant> {
        if self.attention() != Attention::Started {
            return None;
        }
        self.state().last.map(|last| last + self.idle_after)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE_AFTER: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn idle_once_the_configured_time_has_passed_since_it_started() {
        let activity = Activity::new(IDLE_AFTER, false);
        tokio::time::advance(IDLE_AFTER / 2).await;
        assert!(!activity.start().was_idle);

        tokio::time::advance(IDLE_AFTER / 2).await;
        assert_eq!(activity.attention(), Attention::Started);

        tokio::time::advance(IDLE_AFTER / 2).await;
        assert_eq!(activity.attention(), Attention::Idle);
        assert!(activity.start().was_idle);
        assert_eq!(activity.attention(), Attention::Started);
    }

    #[tokio::test(start_paused = true)]
    async fn active_for_as_long_as_somebody_looks_and_for_a_while_after() {
        let activity = Activity::new(IDLE_AFTER, false);
        activity.looked_at();

        tokio::time::advance(IDLE_AFTER * 5).await;
        assert_eq!(activity.attention(), Attention::LookedAt);
        assert_eq!(activity.idle_at(), None);

        activity.left();
        assert_eq!(activity.attention(), Attention::Started);
        tokio::time::advance(IDLE_AFTER).await;
        assert_eq!(activity.attention(), Attention::Idle);
    }

    #[tokio::test(start_paused = true)]
    async fn stopped_until_it_is_started_or_somebody_begins_to_look() {
        let activity = Activity::new(IDLE_AFTER, false);
        activity.looked_at();

        activity.stop();
        assert_eq!(activity.attention(), Attention::Stopped);
        activity.left();
        assert_eq!(activity.attention(), Attention::Stopped);

        let before = activity.looked_at();
        assert!(before.was_idle && before.was_stopped);
        assert_eq!(activity.attention(), Attention::LookedAt);

        activity.stop();
        assert!(activity.start().was_stopped);
        assert_eq!(activity.attention(), Attention::LookedAt);
        assert_eq!(
            Activity::new(IDLE_AFTER, true).attention(),
            Attention::Stopped
        );
    }
}
