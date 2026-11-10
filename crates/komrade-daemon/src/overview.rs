//! The machine overview: the adapter behind `GET /api/overview` and the
//! background task that keeps its workspace cache fresh.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use komrade_api_server::{OverviewOps, ServerError};
use komrade_api_spec::{
    Event, Overview, OverviewBuildDir, OverviewGroup, OverviewSession, OverviewWorktree,
    RefreshOverviewRequest,
};
use komrade_machine::workspace::{Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_machine::{Client, DefaultContext, ListSessionsOpts, Pty, PtyBackend, SessionEntry};

use crate::error::IntoServerError;
use crate::events::EventBus;
use crate::ops::session_summary;

/// The overview, read from the session registry and the workspace cache.
pub struct CoreOverview {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    events: EventBus,
}

/// The sessions of each worktree, by the worktree's path.
type SessionsByPath = HashMap<PathBuf, Vec<OverviewSession>>;

impl CoreOverview {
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

    /// Where the sessions live, so their repositories are searched even
    /// outside the workspace groups.
    async fn session_paths(client: &Client<DefaultContext>) -> Vec<PathBuf> {
        let opts = ListSessionsOpts {
            skip_checks: true,
            ..ListSessionsOpts::default()
        };
        match client.list_sessions(opts).await {
            Ok(entries) => entries
                .into_iter()
                .map(|entry| entry.session.path)
                .collect(),
            Err(err) => {
                tracing::warn!("listing sessions for the overview failed: {err}");
                Vec::new()
            }
        }
    }

    /// The session's worktree as the workspace cache names it.
    fn session_path(entry: &SessionEntry) -> PathBuf {
        let path = &entry.session.path;
        path.canonicalize().unwrap_or_else(|_| path.clone())
    }

    /// The worktree a session lives in, for when no refresh has found it:
    /// the session is new, stale, or outside every repository.
    fn session_worktree(entry: &SessionEntry) -> WorkspaceWorktree {
        let session = &entry.session;
        WorkspaceWorktree {
            path: Self::session_path(entry),
            branch: (!session.is_stale()).then(|| session.branch.clone()),
            shell_live: false,
            build_dirs: None,
        }
    }

    fn session(entry: SessionEntry, live: bool) -> OverviewSession {
        let summary = session_summary(entry);
        OverviewSession {
            id: summary.id,
            branch: summary.branch,
            prompt: summary.prompt,
            created_at: summary.created_at,
            is_stale: summary.is_stale,
            live,
        }
    }

    fn worktree(worktree: WorkspaceWorktree, sessions: &mut SessionsByPath) -> OverviewWorktree {
        OverviewWorktree {
            sessions: sessions.remove(&worktree.path).unwrap_or_default(),
            path: worktree.path.to_string_lossy().into_owned(),
            branch: worktree.branch,
            shell_live: worktree.shell_live,
            build_dirs: worktree.build_dirs.map(|build_dirs| {
                build_dirs
                    .iter()
                    .map(|build_dir| OverviewBuildDir {
                        path: build_dir.path.to_string_lossy().into_owned(),
                        bytes: build_dir.bytes,
                    })
                    .collect()
            }),
        }
    }

    fn overview(workspace: Workspace, mut sessions: SessionsByPath) -> Overview {
        Overview {
            groups: workspace
                .groups
                .into_iter()
                .map(|group| OverviewGroup {
                    path: group.path.to_string_lossy().into_owned(),
                    worktrees: group
                        .worktrees
                        .into_iter()
                        .map(|worktree| Self::worktree(worktree, &mut sessions))
                        .collect(),
                })
                .collect(),
            ungrouped: workspace
                .ungrouped
                .into_iter()
                .map(|worktree| Self::worktree(worktree, &mut sessions))
                .collect(),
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
                let mut unscanned = Vec::new();
                let mut sessions = SessionsByPath::new();
                for entry in entries {
                    let session = &entry.session;
                    let live = !session.is_stale()
                        && client
                            .pty()
                            .and_then(|backend| backend.connect(&session.pty_name()).ok())
                            .is_some_and(|pty| pty.is_alive().unwrap_or(false));
                    unscanned.push(Self::session_worktree(&entry));
                    sessions
                        .entry(Self::session_path(&entry))
                        .or_default()
                        .push(Self::session(entry, live));
                }
                Self::overview(cache.workspace(unscanned), sessions)
            })
            .await
            .map_err(IntoServerError::into_server_error)
        }
    }

    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn refresh(
        &self,
        request: RefreshOverviewRequest,
    ) -> impl Future<Output = Result<Overview, ServerError>> + Send {
        let client = Arc::clone(&self.client);
        let cache = Arc::clone(&self.cache);
        let events = self.events.clone();
        async move {
            let session_paths = Self::session_paths(&client).await;
            let changed = tokio::task::spawn_blocking(move || {
                let worktrees: Vec<PathBuf> =
                    request.worktrees.iter().map(PathBuf::from).collect();
                let listed = cache.refresh_worktrees(client.pty(), &session_paths);
                let measured = cache.refresh_build_dirs_of(&worktrees);
                listed || measured
            })
            .await
            .map_err(IntoServerError::into_server_error)?;
            if changed {
                events.emit(Event::OverviewChanged);
            }
            self.get().await
        }
    }
}

/// How often the workspace groups are searched and tmux liveness is read.
const WORKTREES_INTERVAL: Duration = Duration::from_secs(10);

/// How often the build directories are measured; walking them is slow.
const BUILD_DIRS_INTERVAL: Duration = Duration::from_secs(300);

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

    /// Refresh until the process ends. Worktrees and build directories
    /// refresh on their own schedules, so a slow walk never delays the
    /// worktree list.
    pub async fn run(self) {
        self.refresh_worktrees().await;
        tokio::join!(self.worktrees_loop(), self.build_dirs_loop());
    }

    async fn worktrees_loop(&self) {
        loop {
            tokio::time::sleep(WORKTREES_INTERVAL).await;
            self.refresh_worktrees().await;
        }
    }

    async fn build_dirs_loop(&self) {
        loop {
            let cache = Arc::clone(&self.cache);
            self.announce(tokio::task::spawn_blocking(move || cache.refresh_build_dirs()).await);
            tokio::time::sleep(BUILD_DIRS_INTERVAL).await;
        }
    }

    async fn refresh_worktrees(&self) {
        let cache = Arc::clone(&self.cache);
        let client = Arc::clone(&self.client);
        let session_paths = CoreOverview::session_paths(&self.client).await;
        self.announce(
            tokio::task::spawn_blocking(move || {
                cache.refresh_worktrees(client.pty(), &session_paths)
            })
            .await,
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
    use komrade_api_spec::SessionId;
    use komrade_machine::workspace::{BuildDir, BuildDirs, WorkspaceGroup};

    fn worktree(path: &str) -> WorkspaceWorktree {
        WorkspaceWorktree {
            path: PathBuf::from(path),
            branch: Some("main".to_string()),
            shell_live: false,
            build_dirs: None,
        }
    }

    fn session(id: &str) -> OverviewSession {
        OverviewSession {
            id: SessionId::from(id),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
            live: true,
        }
    }

    #[test]
    fn a_workspace_worktree_maps_onto_the_wire() {
        let worktree = WorkspaceWorktree {
            shell_live: true,
            build_dirs: Some(BuildDirs::new(vec![BuildDir {
                path: PathBuf::from("api/target"),
                bytes: 2048,
            }])),
            ..worktree("/work/app")
        };

        assert_eq!(
            CoreOverview::worktree(worktree, &mut SessionsByPath::new()),
            OverviewWorktree {
                path: "/work/app".to_string(),
                branch: Some("main".to_string()),
                shell_live: true,
                build_dirs: Some(vec![OverviewBuildDir {
                    path: "api/target".to_string(),
                    bytes: 2048,
                }]),
                sessions: Vec::new(),
            }
        );
    }

    #[test]
    fn unmeasured_build_dirs_stay_absent_on_the_wire() {
        let mapped = CoreOverview::worktree(worktree("/work/app"), &mut SessionsByPath::new());

        assert_eq!(mapped.build_dirs, None);
    }

    #[test]
    fn sessions_land_in_their_worktree_grouped_or_not() {
        let workspace = Workspace {
            groups: vec![WorkspaceGroup {
                path: PathBuf::from("/work"),
                worktrees: vec![worktree("/work/app"), worktree("/work/lib")],
            }],
            ungrouped: vec![worktree("/elsewhere/tool")],
        };
        let sessions = SessionsByPath::from([
            (PathBuf::from("/work/app"), vec![session("a1"), session("b2")]),
            (PathBuf::from("/elsewhere/tool"), vec![session("c3")]),
        ]);

        let overview = CoreOverview::overview(workspace, sessions);

        assert_eq!(overview.groups[0].path, "/work");
        assert_eq!(
            overview.groups[0].worktrees[0].sessions,
            vec![session("a1"), session("b2")]
        );
        assert!(overview.groups[0].worktrees[1].sessions.is_empty());
        assert_eq!(overview.ungrouped[0].sessions, vec![session("c3")]);
    }
}
