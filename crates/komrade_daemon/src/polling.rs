//! What the daemon polls, as it was last told: whether it polls at all,
//! and whether it polls GitHub. Kept in a file, so a daemon that starts
//! again polls as before.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::activity::{Activity, Read};

/// What the file keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// Told to stop, and the overview was not read since.
    #[serde(default)]
    stopped: bool,
    #[serde(default = "Kept::default_github")]
    github: bool,
}

impl Kept {
    fn default_github() -> bool {
        true
    }
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            stopped: false,
            github: Self::default_github(),
        }
    }
}

pub(crate) struct Polling {
    activity: Activity,
    /// Whether GitHub is asked for pull requests on a schedule. When not,
    /// it is asked once each time someone starts reading the overview.
    github: AtomicBool,
    github_enabled: Notify,
    /// Told when the daemon stopped or started being idle otherwise than by
    /// the time that passed, and when GitHub is polled or no longer is.
    changed: Notify,
    file: PathBuf,
}

impl Polling {
    /// Polling as `file` says it was last told, or everything when there is
    /// no such file. Idle once the overview was not read for `idle_after`.
    pub(crate) fn restore(idle_after: Duration, file: PathBuf) -> Self {
        let kept = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| toml::from_str::<Kept>(&text).ok())
            .unwrap_or_default();
        Self {
            activity: Activity::new(idle_after, kept.stopped),
            github: AtomicBool::new(kept.github),
            github_enabled: Notify::new(),
            changed: Notify::new(),
            file,
        }
    }

    /// Record a read of the overview, which starts the polling.
    pub(crate) fn read(&self) -> Read {
        let read = self.activity.touch();
        if read.was_stopped {
            self.keep();
        }
        if read.was_idle {
            self.changed.notify_waiters();
        }
        read
    }

    /// Stop polling now, until the overview is read again.
    pub(crate) fn stop(&self) {
        self.activity.stop();
        self.changed.notify_waiters();
        self.keep();
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.activity.is_idle()
    }

    pub(crate) fn github(&self) -> bool {
        self.github.load(Ordering::Relaxed)
    }

    pub(crate) fn set_github(&self, github: bool) {
        self.github.store(github, Ordering::Relaxed);
        self.github_enabled.notify_waiters();
        self.changed.notify_waiters();
        self.keep();
    }

    /// What `ask` says of this once that is something else than `seen`,
    /// also when the daemon goes idle because nobody reads it.
    pub(crate) async fn once_other<T: PartialEq>(&self, seen: T, ask: impl Fn(&Self) -> T) -> T {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            // Registered before the check, so a change in between is not missed.
            changed.as_mut().enable();
            // Also before it, so a daemon that goes idle in between is asked again.
            let idle_at = self.activity.idle_at().filter(|_| !self.is_idle());
            let now = ask(self);
            if now != seen {
                return now;
            }
            match idle_at {
                Some(idle_at) => {
                    let _ = tokio::time::timeout_at(idle_at, changed).await;
                }
                None => changed.await,
            }
        }
    }

    /// Return at once while active; while idle, wait for the next read.
    pub(crate) async fn wait_until_active(&self) {
        self.activity.wait_until_active().await;
    }

    /// Return once the daemon is active and polls GitHub.
    pub(crate) async fn wait_until_github(&self) {
        loop {
            self.activity.wait_until_active().await;
            let enabled = self.github_enabled.notified();
            tokio::pin!(enabled);
            // Registered before the check, so a change in between is not missed.
            enabled.as_mut().enable();
            if self.github() {
                return;
            }
            enabled.await;
        }
    }

    fn keep(&self) {
        let kept = Kept {
            stopped: self.activity.is_stopped(),
            github: self.github(),
        };
        let written = toml::to_string(&kept)
            .map_err(|err| err.to_string())
            .and_then(|text| {
                if let Some(dir) = self.file.parent() {
                    std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
                }
                std::fs::write(&self.file, text).map_err(|err| err.to_string())
            });
        if let Err(err) = written {
            tracing::warn!("failed to keep the polling in {:?}: {err}", self.file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const IDLE_AFTER: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn polls_everything_until_told_otherwise() {
        let dir = tempfile::tempdir().unwrap();
        let polling = Polling::restore(IDLE_AFTER, dir.path().join("polling.toml"));

        assert!(!polling.is_idle());
        assert!(polling.github());
    }

    #[tokio::test(start_paused = true)]
    async fn what_it_was_told_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data/polling.toml");
        let polling = Polling::restore(IDLE_AFTER, file.clone());
        polling.stop();
        polling.set_github(false);

        let restarted = Polling::restore(IDLE_AFTER, file.clone());
        assert!(restarted.is_idle());
        assert!(!restarted.github());

        assert!(restarted.read().was_stopped);
        restarted.set_github(true);
        let restarted = Polling::restore(IDLE_AFTER, file);
        assert!(!restarted.is_idle());
        assert!(restarted.github());
    }

    #[tokio::test(start_paused = true)]
    async fn github_waits_for_polling_to_be_enabled_and_the_daemon_active() {
        let dir = tempfile::tempdir().unwrap();
        let polling = Arc::new(Polling::restore(
            IDLE_AFTER,
            dir.path().join("polling.toml"),
        ));
        polling.wait_until_github().await;

        polling.set_github(false);
        let waiting = tokio::spawn({
            let polling = Arc::clone(&polling);
            async move { polling.wait_until_github().await }
        });
        tokio::task::yield_now().await;
        polling.read();
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        polling.set_github(true);
        waiting.await.unwrap();
    }
}
