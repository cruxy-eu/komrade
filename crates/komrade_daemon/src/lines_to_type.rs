//! The lines that the daemon types in terminals, for which it waits when it is told to stop.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use komrade_kernel::SessionId;
use tokio::sync::{Mutex, OwnedMutexGuard, watch};

/// The lines that are still to be typed, or whose agent did not say yet that it starts: its command asks the daemon first.
/// They are in memory alone, since the next daemon finds the terminal alive and types nothing in it.
#[derive(Clone, Default)]
pub(crate) struct LinesToType(Arc<watch::Sender<Lines>>);

#[derive(Default)]
struct Lines {
    open: BTreeMap<u64, SessionId>,
    begun: u64,
    starts: Starts,
}

/// Whether terminals start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Starts {
    #[default]
    Go,
    /// For good: whoever still asks as the daemon goes gets a terminal whose line nobody types.
    Stopped,
}

/// What whoever changes a session holds, and whoever starts a terminal.
#[derive(Default)]
pub(crate) struct Changing;

#[derive(Debug, thiserror::Error)]
#[error("the daemon stops, so it starts no terminal")]
pub(crate) struct DaemonStops;

/// A line is waited for until this is dropped, or its agent starts.
pub(crate) struct LineToType {
    lines: LinesToType,
    number: u64,
}

impl LinesToType {
    pub(crate) fn begin(&self, session: SessionId) -> LineToType {
        let mut number = 0;
        self.0.send_modify(|lines| {
            lines.begun += 1;
            number = lines.begun;
            lines.open.insert(number, session);
        });
        LineToType {
            lines: self.clone(),
            number,
        }
    }

    /// A daemon that stops waits for the lock that `_changing` holds, so no terminal starts after that.
    pub(crate) fn may_start(
        &self,
        _changing: &OwnedMutexGuard<Changing>,
    ) -> Result<(), DaemonStops> {
        match self.0.borrow().starts {
            Starts::Go => Ok(()),
            Starts::Stopped => Err(DaemonStops),
        }
    }

    /// The agent of `session` starts, and its command asks nothing more.
    pub(crate) fn agent_starts(&self, session: &SessionId) {
        self.0
            .send_modify(|lines| lines.open.retain(|_, it| it != session));
    }

    async fn all_done(&self) {
        let mut lines = self.0.subscribe();
        // It fails only once nobody holds a line any more.
        let _ = lines.wait_for(|lines| lines.open.is_empty()).await;
    }
}

impl LineToType {
    /// Has the line waited for `limit` longer, unless its agent starts before: a command that failed says nothing.
    pub(crate) async fn stays_for(self, limit: Duration) {
        tokio::time::sleep(limit).await;
    }
}

impl Drop for LineToType {
    fn drop(&mut self) {
        self.lines
            .0
            .send_modify(|lines| drop(lines.open.remove(&self.number)));
    }
}

/// What a daemon that is told to stop waits for while it still serves.
pub struct LastLines {
    pub(crate) lines: LinesToType,
    pub(crate) changing: Arc<Mutex<Changing>>,
}

/// Some agent did not start in time.
#[derive(Debug, thiserror::Error)]
#[error("an agent may not have started before the daemon stopped")]
pub struct StillStarting;

impl LastLines {
    /// Has no terminal start any more, and waits until every line is typed and its agent starts, or could not.
    ///
    /// # Errors
    ///
    /// [`StillStarting`] when that takes longer than `limit`.
    pub async fn done(self, limit: Duration) -> Result<(), StillStarting> {
        self.lines
            .0
            .send_modify(|lines| lines.starts = Starts::Stopped);
        let done = async {
            // Whoever starts a terminal now asked whether it may before that.
            drop(self.changing.lock().await);
            self.lines.all_done().await;
        };
        let done = tokio::time::timeout(limit, done).await;
        done.map_err(|_| StillStarting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_daemon_waits_for_every_line_and_no_longer_than_it_may() {
        let lines = LinesToType::default();
        let [one, other] = ["one", "other"].map(SessionId::from);
        let [first, _second] = [&one, &other].map(|id| lines.begin(id.clone()));
        let done = |limit| {
            let changing = Arc::default();
            let lines = lines.clone();
            LastLines { lines, changing }.done(limit)
        };

        drop(first);
        let soon = Duration::from_millis(20);
        assert!(done(soon).await.is_err(), "one is still to be typed");
        lines.agent_starts(&other);
        assert!(done(Duration::from_secs(10)).await.is_ok());
    }

    #[test]
    fn the_line_of_a_session_that_started_again_is_not_the_one_before() {
        let lines = LinesToType::default();
        let id = SessionId::from("one");
        let before = lines.begin(id.clone());
        lines.agent_starts(&id);
        let _again = lines.begin(id);

        drop(before);

        assert_eq!(lines.0.borrow().open.len(), 1);
    }
}
