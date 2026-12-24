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
    /// Nobody does, and somebody started it lately, to be kept current with nothing open.
    Started,
    /// Nobody does: somebody did lately, or the daemon itself began.
    Lingering,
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
    /// When somebody last started it. A look in between takes nothing from it.
    started: Option<Instant>,
}

impl Activity {
    /// Active as of now, unless `stopped`, with nobody looking.
    pub(crate) fn new(idle_after: Duration, stopped: bool) -> Self {
        Self {
            state: Mutex::new(State {
                is_looked_at: false,
                last: (!stopped).then(Instant::now),
                started: None,
            }),
            idle_after,
        }
    }

    /// Be active from now on, because somebody asks for it.
    pub(crate) fn start(&self) -> Before {
        let before = self.wake();
        self.state().started = Some(Instant::now());
        before
    }

    fn wake(&self) -> Before {
        let attention = self.attention();
        self.state().last = Some(Instant::now());
        Before {
            was_idle: matches!(attention, Attention::Idle | Attention::Stopped),
            was_stopped: attention == Attention::Stopped,
        }
    }

    /// Go idle now, also while somebody looks.
    pub(crate) fn stop(&self) {
        let mut state = self.state();
        state.last = None;
        state.started = None;
    }

    /// Somebody looks from now on, which makes it active.
    pub(crate) fn looked_at(&self) -> Before {
        let before = self.wake();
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
            Some(_) if self.is_recent(state.started) => Attention::Started,
            last if self.is_recent(last) => Attention::Lingering,
            Some(_) => Attention::Idle,
        }
    }

    fn is_recent(&self, moment: Option<Instant>) -> bool {
        moment.is_some_and(|moment| moment.elapsed() < self.idle_after)
    }

    /// When its [`attention`](Self::attention) is another one by itself, while nothing else happens. `None` when it
    /// stays.
    pub(crate) fn other_at(&self) -> Option<Instant> {
        let since = match self.attention() {
            Attention::Started => self.state().started,
            Attention::Lingering => self.state().last,
            Attention::LookedAt | Attention::Idle | Attention::Stopped => None,
        };
        since.map(|since| since + self.idle_after)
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
        assert_eq!(activity.other_at(), None);

        activity.left();
        assert_eq!(activity.attention(), Attention::Lingering);
        tokio::time::advance(IDLE_AFTER).await;
        assert_eq!(activity.attention(), Attention::Idle);
    }

    #[tokio::test(start_paused = true)]
    async fn a_start_counts_for_its_own_time_whoever_looks_in_between() {
        let activity = Activity::new(IDLE_AFTER, false);
        assert_eq!(activity.attention(), Attention::Lingering);

        activity.start();
        let start_ends = Instant::now() + IDLE_AFTER;
        activity.looked_at();
        tokio::time::advance(IDLE_AFTER / 2).await;
        activity.left();
        assert_eq!(activity.attention(), Attention::Started);
        assert_eq!(activity.other_at(), Some(start_ends));

        tokio::time::advance(IDLE_AFTER / 2).await;
        assert_eq!(activity.attention(), Attention::Lingering);
        assert_eq!(activity.other_at(), Some(start_ends + IDLE_AFTER / 2));

        activity.start();
        activity.stop();
        activity.looked_at();
        activity.left();
        assert_eq!(activity.attention(), Attention::Lingering);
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
