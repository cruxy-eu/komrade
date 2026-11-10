//! The machine overview: the adapter behind `GET /api/overview` and the
//! background task that keeps its workspace cache fresh.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use komrade_api_server::{OverviewOps, ServerError};
use komrade_api_spec::{Event, Overview, OverviewSession, OverviewSizes, OverviewWorktree};
use komrade_machine::workspace::{WorkspaceCache, WorkspaceWorktree};
use komrade_machine::{Client, DefaultContext, ListSessionsOpts, Pty, PtyBackend};

use crate::error::IntoServerError;
use crate::events::EventBus;
use crate::ops::session_summary;

/// The overview, read from the session registry and the workspace cache.
pub struct CoreOverview {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
}

impl CoreOverview {
    pub(crate) fn new(client: Arc<Client<DefaultContext>>, cache: Arc<WorkspaceCache>) -> Self {
        Self { client, cache }
    }

    fn worktree(worktree: WorkspaceWorktree) -> OverviewWorktree {
        OverviewWorktree {
            path: worktree.path.to_string_lossy().into_owned(),
            branch: worktree.branch,
            live: worktree.live,
            sizes: worktree.sizes.map(|sizes| OverviewSizes {
                target_bytes: sizes.target,
                node_modules_bytes: sizes.node_modules,
            }),
        }
    }
}

impl OverviewOps for CoreOverview {
    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<Overview, ServerError>> + Send {
        let client = Arc::clone(&self.client);
        let cache = Arc::clone(&self.cache);
        async move {
            let opts = ListSessionsOpts {
                skip_checks: true,
                ..ListSessionsOpts::default()
            };
            let entries = client
                .list_sessions(opts)
                .await
                .map_err(IntoServerError::into_server_error)?;
            // Session liveness shells out to tmux (blocking).
            tokio::task::spawn_blocking(move || {
                let sessions = entries
                    .into_iter()
                    .map(|entry| {
                        let session = &entry.session;
                        let live = !session.is_stale()
                            && client
                                .pty()
                                .and_then(|backend| backend.connect(&session.pty_name()).ok())
                                .is_some_and(|pty| pty.is_alive().unwrap_or(false));
                        OverviewSession {
                            path: session.path.to_string_lossy().into_owned(),
                            live,
                            summary: session_summary(entry),
                        }
                    })
                    .collect();
                Overview {
                    sessions,
                    worktrees: cache.worktrees().into_iter().map(Self::worktree).collect(),
                }
            })
            .await
            .map_err(IntoServerError::into_server_error)
        }
    }
}

/// How often the workspace roots are searched and tmux liveness is read.
const WORKTREES_INTERVAL: Duration = Duration::from_secs(10);

/// How often `target/` and `node_modules/` are measured; walking them is slow.
const SIZES_INTERVAL: Duration = Duration::from_secs(300);

/// Keeps the workspace cache fresh and announces changes on the event stream.
pub struct OverviewRefresher {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    events: EventBus,
}

impl OverviewRefresher {
    pub(crate) fn new(
        client: Arc<Client<DefaultContext>>,
        cache: Arc<WorkspaceCache>,
        events: EventBus,
    ) -> Self {
        Self {
            client,
            cache,
            events,
        }
    }

    /// Refresh until the process ends. Worktrees and sizes refresh on their
    /// own schedules, so a slow size walk never delays the worktree list.
    pub async fn run(self) {
        self.refresh_worktrees().await;
        tokio::join!(self.worktrees_loop(), self.sizes_loop());
    }

    async fn worktrees_loop(&self) {
        loop {
            tokio::time::sleep(WORKTREES_INTERVAL).await;
            self.refresh_worktrees().await;
        }
    }

    async fn sizes_loop(&self) {
        loop {
            let cache = Arc::clone(&self.cache);
            self.announce(tokio::task::spawn_blocking(move || cache.refresh_sizes()).await);
            tokio::time::sleep(SIZES_INTERVAL).await;
        }
    }

    async fn refresh_worktrees(&self) {
        let cache = Arc::clone(&self.cache);
        let client = Arc::clone(&self.client);
        self.announce(
            tokio::task::spawn_blocking(move || cache.refresh_worktrees(client.pty())).await,
        );
    }

    fn announce(&self, changed: Result<bool, tokio::task::JoinError>) {
        match changed {
            Ok(true) => self.events.emit(Event::OverviewChanged),
            Ok(false) => {}
            Err(err) => tracing::warn!("overview refresh failed: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_machine::workspace::WorktreeSizes;
    use std::path::PathBuf;

    #[test]
    fn a_workspace_worktree_maps_onto_the_wire() {
        let worktree = WorkspaceWorktree {
            path: PathBuf::from("/work/app"),
            branch: Some("main".to_string()),
            live: true,
            sizes: Some(WorktreeSizes {
                target: Some(2048),
                node_modules: None,
            }),
        };

        assert_eq!(
            CoreOverview::worktree(worktree),
            OverviewWorktree {
                path: "/work/app".to_string(),
                branch: Some("main".to_string()),
                live: true,
                sizes: Some(OverviewSizes {
                    target_bytes: Some(2048),
                    node_modules_bytes: None,
                }),
            }
        );
    }

    #[test]
    fn unmeasured_sizes_stay_absent_on_the_wire() {
        let worktree = WorkspaceWorktree {
            path: PathBuf::from("/work/app"),
            branch: None,
            live: false,
            sizes: None,
        };

        assert_eq!(CoreOverview::worktree(worktree).sizes, None);
    }
}
