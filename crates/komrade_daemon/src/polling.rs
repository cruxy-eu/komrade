//! Whether the daemon works, and whether it asks GitHub, as it was last told. Kept in a file, so a daemon that starts
//! again does the same.
//!
//! [`upkeep`](crate::upkeep) has the features do as it says.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::activity::{Activity, Attention};

/// What the file keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// Told to stop, and not to start since, and nobody began to look.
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
    github: AtomicBool,
    /// Told when it is active for another reason or idle, otherwise than by
    /// the time that passed, and when GitHub is polled or no longer is.
    changed: Notify,
    file: PathBuf,
}

impl Polling {
    /// Polling as `file` says it was last told, or everything when there is
    /// no such file. Idle once `idle_after` has passed since it started.
    pub(crate) fn restore(idle_after: Duration, file: PathBuf) -> Self {
        let kept = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| toml::from_str::<Kept>(&text).ok())
            .unwrap_or_default();
        Self {
            activity: Activity::new(idle_after, kept.stopped),
            github: AtomicBool::new(kept.github),
            changed: Notify::new(),
            file,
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
        let kept = Kept {
            stopped: self.attention() == Attention::Stopped,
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

        restarted.start();
        restarted.set_github(true);
        let restarted = Polling::restore(IDLE_AFTER, file);
        assert!(!restarted.is_idle());
        assert!(restarted.github());
    }
}
