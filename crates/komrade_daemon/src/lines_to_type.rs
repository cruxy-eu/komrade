//! The lines that the daemon types in terminals, for which it waits when it is told to stop.

use std::sync::Arc;
use std::time::Duration;

use komrade_kernel::SessionId;
use tokio::sync::{Mutex, OwnedMutexGuard, watch};

/// The sessions that a line is still to be typed in, or whose agent did not say yet that it starts: its command asks the
/// daemon first. They are in memory alone, since the next daemon finds the terminal alive and types nothing in it.
#[derive(Clone, Default)]
pub(crate) struct LinesToType(Arc<watch::Sender<Vec<SessionId>>>);

/// A line is waited for until this is dropped, or its agent starts.
pub(crate) struct LineToType {
    lines: LinesToType,
    session: SessionId,
}

impl LinesToType {
    pub(crate) fn begin(&self, session: SessionId) -> LineToType {
        self.0.send_modify(|lines| lines.push(session.clone()));
        LineToType {
            lines: self.clone(),
            session,
        }
    }

    /// The agent of `session` starts, and its command asks nothing more.
    pub(crate) fn agent_starts(&self, session: &SessionId) {
        self.0.send_modify(|lines| lines.retain(|it| it != session));
    }

    async fn all_done(&self) {
        let mut lines = self.0.subscribe();
        // It fails only once nobody holds a line any more.
        let _ = lines.wait_for(Vec::is_empty).await;
    }
}

impl LineToType {
    /// Waits for the agent for `limit` at most: a command that failed says nothing.
    pub(crate) async fn until_its_agent_starts(self, limit: Duration) {
        tokio::time::sleep(limit).await;
    }
}

impl Drop for LineToType {
    fn drop(&mut self) {
        self.lines.0.send_modify(|lines| {
            if let Some(at) = lines.iter().position(|it| *it == self.session) {
                lines.swap_remove(at);
            }
        });
    }
}

/// What a daemon that is told to stop waits for while it still serves.
pub struct LastLines {
    pub(crate) lines: LinesToType,
    /// What whoever starts a terminal holds.
    pub(crate) changing: Arc<Mutex<()>>,
}

/// No terminal starts until this is dropped.
#[must_use]
pub struct NothingStarts(#[expect(dead_code, reason = "it is only held")] OwnedMutexGuard<()>);

impl LastLines {
    /// Waits until every line is typed and its agent starts, or could not, for `limit` at most. No terminal starts from
    /// then on, whose line would be lost. `None` when it took longer.
    pub async fn done(self, limit: Duration) -> Option<NothingStarts> {
        let done = async {
            let changing = self.changing.lock_owned().await;
            self.lines.all_done().await;
            NothingStarts(changing)
        };
        tokio::time::timeout(limit, done).await.ok()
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
        assert!(done(soon).await.is_none(), "one is still to be typed");
        lines.agent_starts(&other);
        assert!(done(Duration::from_secs(10)).await.is_some());
    }
}
