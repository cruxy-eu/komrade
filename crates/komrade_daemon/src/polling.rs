//! Whether the daemon works, and whether it asks GitHub, as it was last told. Kept in the archive, so a daemon that
//! starts again does the same.
//!
//! [`upkeep`](crate::upkeep) has the features do as it says.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use komrade_fleet::{PollingChoice, PollingStore};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::Instant;

use crate::activity::{Activity, Attention};

/// What the task that keeps the choices is handed, in this order.
enum ToKeep {
    Choice(PollingChoice),
    /// Answer once every choice before this one was kept, or could not be.
    Answer(oneshot::Sender<()>),
}

pub(crate) struct Polling {
    activity: Activity,
    github: AtomicBool,
    /// Told when it is active for another reason or idle, otherwise than by
    /// the time that passed, and when GitHub is polled or no longer is.
    changed: Notify,
    /// Locked while a choice is read and handed over, so the last one that is kept is how it is now.
    to_keep: Mutex<mpsc::UnboundedSender<ToKeep>>,
}

impl Polling {
    /// Polling as `store` says it was last told, or everything when it keeps no choice or cannot be read. Idle once
    /// `idle_after` has passed since it started. What it is told from now on is kept in `store`, on a task of its own.
    pub(crate) async fn restore(idle_after: Duration, store: impl PollingStore + 'static) -> Self {
        let choice = match store.load().await {
            Ok(choice) => choice.unwrap_or_default(),
            Err(error) => {
                tracing::warn!(%error, "the daemon polls everything until it is told otherwise");
                PollingChoice::default()
            }
        };
        let (to_keep, choices) = mpsc::unbounded_channel();
        tokio::spawn(keep_each(choices, store));
        Self {
            activity: Activity::new(idle_after, choice.stopped),
            github: AtomicBool::new(choice.github),
            changed: Notify::new(),
            to_keep: Mutex::new(to_keep),
        }
    }

    /// Be active from now on, because somebody asks for it.
    pub(crate) fn start(&self) {
        self.became_active(self.activity.start());
    }

    /// Somebody begins to look, which makes it active, and looks until they [`left`](Self::left).
    pub(crate) fn looked_at(&self) {
        self.became_active(self.activity.looked_at());
    }

    /// Nobody looks any more.
    pub(crate) fn left(&self) {
        self.activity.left();
        self.changed.notify_waiters();
    }

    fn became_active(&self, before: Attention) {
        if before == Attention::Stopped {
            self.keep();
        }
        self.changed.notify_waiters();
    }

    /// Be idle from now on, until it is told to start or somebody begins to look.
    pub(crate) fn stop(&self) {
        self.activity.stop();
        self.changed.notify_waiters();
        self.keep();
    }

    pub(crate) fn attention(&self) -> Attention {
        self.activity.attention()
    }

    /// When it was last told to start, unless it was told to stop since.
    pub(crate) fn started(&self) -> Option<Instant> {
        self.activity.started()
    }

    pub(crate) fn is_idle(&self) -> bool {
        matches!(self.attention(), Attention::Idle | Attention::Stopped)
    }

    pub(crate) fn github(&self) -> bool {
        self.github.load(Ordering::Relaxed)
    }

    pub(crate) fn set_github(&self, github: bool) {
        self.github.store(github, Ordering::Relaxed);
        self.changed.notify_waiters();
        self.keep();
    }

    /// What `ask` says of this once that is something else than `seen`,
    /// also when the daemon goes idle because of the time that passed.
    pub(crate) async fn once_other<T: PartialEq>(&self, seen: T, ask: impl Fn(&Self) -> T) -> T {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            // Registered before the check, so a change in between is not missed.
            changed.as_mut().enable();
            // Also before it, so a daemon that goes idle in between is asked again.
            let other_at = self.activity.other_at();
            let now = ask(self);
            if now != seen {
                return now;
            }
            match other_at {
                Some(other_at) => {
                    let _ = tokio::time::timeout_at(other_at, changed).await;
                }
                None => changed.await,
            }
        }
    }

    fn keep(&self) {
        let to_keep = self.to_keep.lock().unwrap_or_else(PoisonError::into_inner);
        let choice = PollingChoice {
            stopped: self.attention() == Attention::Stopped,
            github: self.github(),
        };
        if to_keep.send(ToKeep::Choice(choice)).is_err() {
            tracing::warn!("what the daemon was told to poll is forgotten with this daemon");
        }
    }

    /// Waits until everything it was told so far was kept, or could not be.
    pub(crate) async fn kept(&self) {
        let (answer, answered) = oneshot::channel();
        let asked = self
            .to_keep
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(ToKeep::Answer(answer));
        if asked.is_ok() {
            // Nothing is kept any more when nobody answers.
            let _ = answered.await;
        }
    }
}

/// Keeps each choice in `store`, until the polling is gone and nothing is left to keep.
async fn keep_each(mut choices: mpsc::UnboundedReceiver<ToKeep>, store: impl PollingStore) {
    while let Some(next) = choices.recv().await {
        match next {
            ToKeep::Choice(choice) => {
                if let Err(error) = store.save(choice).await {
                    tracing::warn!(%error, "what the daemon was told to poll is forgotten with this daemon");
                }
            }
            ToKeep::Answer(answer) => {
                // Whoever asked may have stopped waiting.
                let _ = answer.send(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::MemoryPollingStore;

    use super::*;

    const IDLE_AFTER: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn polls_everything_until_told_otherwise_also_when_the_store_fails() {
        for store in [
            MemoryPollingStore::default(),
            MemoryPollingStore::unavailable(),
        ] {
            let polling = Polling::restore(IDLE_AFTER, store).await;
            assert!(!polling.is_idle());
            assert!(polling.github());

            polling.stop();
            polling.kept().await;
            assert!(polling.is_idle());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_it_was_told_survives_a_restart() {
        let store = MemoryPollingStore::default();
        let polling = Polling::restore(IDLE_AFTER, store.clone()).await;
        polling.stop();
        polling.set_github(false);
        polling.kept().await;

        let restarted = Polling::restore(IDLE_AFTER, store.clone()).await;
        assert!(restarted.is_idle());
        assert!(!restarted.github());

        restarted.start();
        restarted.set_github(true);
        restarted.kept().await;
        let restarted = Polling::restore(IDLE_AFTER, store).await;
        assert!(!restarted.is_idle());
        assert!(restarted.github());
    }

    #[tokio::test(start_paused = true)]
    async fn a_look_that_ends_a_stop_is_kept_and_another_look_keeps_nothing() {
        let store = MemoryPollingStore::default();
        let polling = Polling::restore(IDLE_AFTER, store.clone()).await;
        polling.looked_at();
        polling.kept().await;
        assert_eq!(store.kept(), None);

        polling.stop();
        polling.looked_at();
        polling.kept().await;
        assert_eq!(store.kept(), Some(PollingChoice::default()));
    }
}
