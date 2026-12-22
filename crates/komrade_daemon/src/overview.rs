//! The machine overview: the adapter behind `GET /api/overview` and the
//! background task that keeps its workspace cache fresh.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use komrade_api_server::{OverviewOps, ServerError};
use komrade_api_spec::{
    Event, Overview, OverviewBuildDir, OverviewProject, OverviewPullRequest,
    OverviewPullRequestState, OverviewSession, OverviewTmuxSession, OverviewTmuxWindow,
    OverviewWorktree, RefreshOverviewRequest,
};
use komrade_github::{GhCli, PullRequest, PullRequestSource, PullRequestState, PullRequests};
use komrade_machine::workspace::{Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_machine::{
    Client, DefaultContext, ListSessionsOpts, Pty, PtyBackend, SessionEntry, SessionOnMachine,
};
use komrade_tmux::TmuxSession;

use crate::error::IntoServerError;
use crate::events::EventBus;
use crate::ops::session_summary;
use crate::polling::Polling;

/// The overview, read from the session registry and the workspace cache.
pub struct CoreOverview {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    pull_requests: Arc<PullRequests>,
    polling: Arc<Polling>,
    events: EventBus,
}

/// The sessions of each worktree, by the worktree's path.
type SessionsByPath = HashMap<PathBuf, Vec<OverviewSession>>;

impl CoreOverview {
    pub(crate) fn new(
        client: Arc<Client<DefaultContext>>,
        cache: Arc<WorkspaceCache>,
        pull_requests: Arc<PullRequests>,
        polling: Arc<Polling>,
        events: EventBus,
    ) -> Self {
        Self {
            client,
            cache,
            pull_requests,
            polling,
            events,
        }
    }

    /// Search the projects and the sessions' repositories again.
    /// Returns whether anything changed.
    async fn refresh_worktrees(
        client: &Arc<Client<DefaultContext>>,
        cache: &Arc<WorkspaceCache>,
    ) -> Result<bool, tokio::task::JoinError> {
        let session_paths = Self::session_paths(client).await;
        let client = Arc::clone(client);
        let cache = Arc::clone(cache);
        tokio::task::spawn_blocking(move || cache.refresh_worktrees(client.pty(), &session_paths))
            .await
    }

    /// Where the sessions live, so their repositories are searched even
    /// outside the projects.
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
            branch: (session.made_worktree() && !session.is_stale())
                .then(|| session.branch.clone()),
            shell_live: false,
            build_dirs: None,
            repository: None,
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

    fn pull_request(pull_request: PullRequest) -> OverviewPullRequest {
        OverviewPullRequest {
            number: pull_request.number,
            title: pull_request.title,
            state: match pull_request.state {
                PullRequestState::Open => OverviewPullRequestState::Open,
                PullRequestState::Merged => OverviewPullRequestState::Merged,
                PullRequestState::Closed => OverviewPullRequestState::Closed,
            },
            is_draft: pull_request.is_draft,
            base: pull_request.base,
            url: pull_request.url,
        }
    }

    /// Read the pull requests of the repositories of the worktrees at
    /// `paths` again. Returns whether anything changed.
    fn refresh_pull_requests_of<S: PullRequestSource>(
        workspace: &Workspace,
        paths: &[String],
        pull_requests: &PullRequests,
        source: &S,
    ) -> bool {
        let mut changed = false;
        let worktrees = workspace
            .groups
            .iter()
            .flat_map(|group| &group.worktrees)
            .chain(&workspace.ungrouped);
        for worktree in worktrees {
            let asked = paths
                .iter()
                .any(|path| std::path::Path::new(path) == worktree.path);
            if let (true, Some(repository)) = (asked, &worktree.repository) {
                changed |= pull_requests.refresh(source, repository, &worktree.path);
            }
        }
        changed
    }

    fn worktree(
        worktree: WorkspaceWorktree,
        sessions: &mut SessionsByPath,
        pull_requests: &PullRequests,
    ) -> OverviewWorktree {
        let pull_request = worktree
            .repository
            .as_deref()
            .zip(worktree.branch.as_deref())
            .and_then(|(repository, branch)| pull_requests.find(repository, branch))
            .map(Self::pull_request);
        OverviewWorktree {
            pull_request,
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

    fn tmux_session(session: TmuxSession) -> OverviewTmuxSession {
        OverviewTmuxSession {
            name: session.name,
            attached: session.attached,
            windows: session
                .windows
                .into_iter()
                .map(|window| OverviewTmuxWindow {
                    index: window.index,
                    name: window.name,
                    active: window.active,
                })
                .collect(),
        }
    }

    fn overview(
        mut workspace: Workspace,
        mut sessions: SessionsByPath,
        pull_requests: &PullRequests,
        tmux_sessions: Vec<TmuxSession>,
    ) -> Overview {
        let groups = std::mem::take(&mut workspace.groups);
        Overview {
            tmux_sessions: tmux_sessions.into_iter().map(Self::tmux_session).collect(),
            projects: groups
                .into_iter()
                .map(|group| OverviewProject {
                    path: group.dir.path.to_string_lossy().into_owned(),
                    name: group.dir.name(),
                    aliases: workspace.aliases_of(&group.dir),
                    worktrees: group
                        .worktrees
                        .into_iter()
                        .map(|worktree| Self::worktree(worktree, &mut sessions, pull_requests))
                        .collect(),
                })
                .collect(),
            ungrouped: workspace
                .ungrouped
                .into_iter()
                .map(|worktree| Self::worktree(worktree, &mut sessions, pull_requests))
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
        let pull_requests = Arc::clone(&self.pull_requests);
        let events = self.events.clone();
        let read = self.polling.read();
        // Not polled, so asked when someone starts looking.
        let ask_github = !self.polling.github() && (read.was_idle || read.after_a_pause);
        async move {
            // Nothing refreshed while the daemon was idle: look before
            // answering, so the first read is not an old one.
            if read.was_idle
                && Self::refresh_worktrees(&client, &cache)
                    .await
                    .map_err(IntoServerError::into_server_error)?
            {
                events.emit(Event::OverviewChanged);
            }
            if ask_github {
                // GitHub is slow: this read answers with what is known,
                // and a later one has the news.
                let cache = Arc::clone(&cache);
                let pull_requests = Arc::clone(&pull_requests);
                let events = events.clone();
                tokio::task::spawn_blocking(move || {
                    let workspace = cache.workspace(Vec::new());
                    if OverviewRefresher::refresh_pull_requests(&workspace, &pull_requests, &GhCli)
                    {
                        events.emit(Event::OverviewChanged);
                    }
                });
            }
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
                let mut session_names = Vec::new();
                for entry in entries {
                    let session = &entry.session;
                    session_names.push(session.pty());
                    let live = !session.is_stale()
                        && client
                            .pty()
                            .and_then(|backend| backend.connect(&session.pty()).ok())
                            .is_some_and(|pty| pty.is_alive().unwrap_or(false));
                    unscanned.push(Self::session_worktree(&entry));
                    sessions
                        .entry(Self::session_path(&entry))
                        .or_default()
                        .push(Self::session(entry, live));
                }
                let workspace = cache.workspace(unscanned);
                let all = client
                    .pty()
                    .and_then(|backend| backend.sessions().ok())
                    .unwrap_or_default();
                let tmux_sessions = workspace.other_tmux_sessions(all, &session_names);
                Self::overview(workspace, sessions, &pull_requests, tmux_sessions)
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
        let pull_requests = Arc::clone(&self.pull_requests);
        let events = self.events.clone();
        self.polling.read();
        async move {
            let session_paths = Self::session_paths(&client).await;
            let changed = tokio::task::spawn_blocking(move || {
                let worktrees: Vec<PathBuf> = request.worktrees.iter().map(PathBuf::from).collect();
                let listed = cache.refresh_worktrees(client.pty(), &session_paths);
                let measured = cache.refresh_build_dirs_of(&worktrees);
                let asked = Self::refresh_pull_requests_of(
                    &cache.workspace(Vec::new()),
                    &request.pull_requests,
                    &pull_requests,
                    &GhCli,
                );
                listed || measured || asked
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

/// How often the projects are searched and tmux liveness is read.
const WORKTREES_INTERVAL: Duration = Duration::from_secs(10);

/// How often the build directories are measured; walking them is slow.
const BUILD_DIRS_INTERVAL: Duration = Duration::from_secs(300);

/// How often GitHub is asked for pull requests, while it is polled.
const PULL_REQUESTS_INTERVAL: Duration = Duration::from_secs(120);

/// Keeps the workspace cache fresh and announces changes on the event
/// stream, for as long as someone reads the overview. Once nobody has read
/// it for the configured `[daemon] idle_after`, or it is told to stop, it
/// goes idle and touches neither the disk, tmux nor GitHub until the next
/// read. GitHub is left alone as well while it is not to be polled.
pub struct OverviewRefresher {
    client: Arc<Client<DefaultContext>>,
    cache: Arc<WorkspaceCache>,
    pull_requests: Arc<PullRequests>,
    polling: Arc<Polling>,
    events: EventBus,
}

impl OverviewRefresher {
    pub(crate) fn new(
        client: Arc<Client<DefaultContext>>,
        cache: Arc<WorkspaceCache>,
        pull_requests: Arc<PullRequests>,
        polling: Arc<Polling>,
        events: EventBus,
    ) -> Self {
        Self {
            client,
            cache,
            pull_requests,
            polling,
            events,
        }
    }

    /// The repositories worth asking GitHub about, each with one of its
    /// worktrees to ask from: those with a worktree on a branch other than
    /// `main` or `master`.
    fn repositories(workspace: &Workspace) -> BTreeMap<PathBuf, PathBuf> {
        workspace
            .groups
            .iter()
            .flat_map(|group| &group.worktrees)
            .chain(&workspace.ungrouped)
            .filter(|worktree| {
                worktree
                    .branch
                    .as_deref()
                    .is_some_and(|branch| !matches!(branch, "main" | "master"))
            })
            .filter_map(|worktree| Some((worktree.repository.clone()?, worktree.path.clone())))
            .collect()
    }

    /// Read the pull requests of the workspace's repositories again.
    /// Returns whether anything changed.
    fn refresh_pull_requests<S: PullRequestSource>(
        workspace: &Workspace,
        pull_requests: &PullRequests,
        source: &S,
    ) -> bool {
        let repositories = Self::repositories(workspace);
        pull_requests.retain(&repositories.keys().cloned().collect::<Vec<_>>());
        let mut changed = false;
        for (repository, worktree) in &repositories {
            changed |= pull_requests.refresh(source, repository, worktree);
        }
        changed
    }

    async fn pull_requests_loop(&self) {
        loop {
            self.polling.wait_until_github().await;
            let cache = Arc::clone(&self.cache);
            let pull_requests = Arc::clone(&self.pull_requests);
            self.announce(
                tokio::task::spawn_blocking(move || {
                    Self::refresh_pull_requests(
                        &cache.workspace(Vec::new()),
                        &pull_requests,
                        &GhCli,
                    )
                })
                .await,
            );
            tokio::time::sleep(PULL_REQUESTS_INTERVAL).await;
        }
    }

    /// Refresh until the process ends, pausing while the daemon is idle.
    /// Worktrees, build directories and pull requests refresh on their own
    /// schedules, so a slow walk or a slow network never delays the
    /// worktree list.
    pub async fn run(self) {
        self.refresh_worktrees().await;
        tokio::join!(
            self.worktrees_loop(),
            self.build_dirs_loop(),
            self.pull_requests_loop()
        );
    }

    /// The read that ends an idle spell refreshes the worktrees itself, so
    /// this loop only has to follow up an interval later.
    async fn worktrees_loop(&self) {
        loop {
            self.polling.wait_until_active().await;
            tokio::time::sleep(WORKTREES_INTERVAL).await;
            if !self.polling.is_idle() {
                self.refresh_worktrees().await;
            }
        }
    }

    async fn build_dirs_loop(&self) {
        loop {
            self.polling.wait_until_active().await;
            let cache = Arc::clone(&self.cache);
            self.announce(tokio::task::spawn_blocking(move || cache.refresh_build_dirs()).await);
            tokio::time::sleep(BUILD_DIRS_INTERVAL).await;
        }
    }

    async fn refresh_worktrees(&self) {
        self.announce(CoreOverview::refresh_worktrees(&self.client, &self.cache).await);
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
    use komrade_machine::workspace::{
        BuildDir, BuildDirs, Project, ProjectDir, ProjectName, WorktreeGroup,
    };

    fn worktree(path: &str) -> WorkspaceWorktree {
        WorkspaceWorktree {
            path: PathBuf::from(path),
            branch: Some("main".to_string()),
            shell_live: false,
            build_dirs: None,
            repository: None,
        }
    }

    /// A workspace whose project `work`, at `/work`, holds `worktrees`.
    fn in_work(worktrees: Vec<WorkspaceWorktree>) -> Workspace {
        Workspace {
            projects: Project::by_name([Project {
                name: ProjectName::new("work"),
                aliases: Vec::new(),
            }]),
            groups: vec![WorktreeGroup {
                dir: ProjectDir {
                    project: ProjectName::new("work"),
                    path: PathBuf::from("/work"),
                    below: PathBuf::new(),
                },
                worktrees,
            }],
            ungrouped: Vec::new(),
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
            CoreOverview::worktree(
                worktree,
                &mut SessionsByPath::new(),
                &PullRequests::default()
            ),
            OverviewWorktree {
                path: "/work/app".to_string(),
                branch: Some("main".to_string()),
                shell_live: true,
                build_dirs: Some(vec![OverviewBuildDir {
                    path: "api/target".to_string(),
                    bytes: 2048,
                }]),
                pull_request: None,
                sessions: Vec::new(),
            }
        );
    }

    #[test]
    fn unmeasured_build_dirs_stay_absent_on_the_wire() {
        let mapped = CoreOverview::worktree(
            worktree("/work/app"),
            &mut SessionsByPath::new(),
            &PullRequests::default(),
        );

        assert_eq!(mapped.build_dirs, None);
    }

    #[test]
    fn sessions_land_in_their_worktree_grouped_or_not() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/elsewhere/tool")],
            ..in_work(vec![worktree("/work/app"), worktree("/work/lib")])
        };
        let sessions = SessionsByPath::from([
            (
                PathBuf::from("/work/app"),
                vec![session("a1"), session("b2")],
            ),
            (PathBuf::from("/elsewhere/tool"), vec![session("c3")]),
        ]);

        let tmux_sessions = vec![TmuxSession {
            name: "notes".to_string(),
            attached: true,
            ..TmuxSession::default()
        }];

        let overview =
            CoreOverview::overview(workspace, sessions, &PullRequests::default(), tmux_sessions);
        assert_eq!(overview.tmux_sessions[0].name, "notes");
        assert!(overview.tmux_sessions[0].attached);

        assert_eq!(overview.projects[0].path, "/work");
        assert_eq!(
            overview.projects[0].worktrees[0].sessions,
            vec![session("a1"), session("b2")]
        );
        assert!(overview.projects[0].worktrees[1].sessions.is_empty());
        assert_eq!(overview.ungrouped[0].sessions, vec![session("c3")]);
    }

    #[test]
    fn a_project_directory_goes_by_the_names_of_its_project_on_the_wire() {
        let workspace = Workspace {
            projects: Project::by_name([Project {
                name: ProjectName::new("acme"),
                aliases: vec!["ac".to_string()],
            }]),
            groups: vec![WorktreeGroup {
                dir: ProjectDir {
                    project: ProjectName::new("acme"),
                    path: PathBuf::from("/work/acme/webshop"),
                    below: PathBuf::from("webshop"),
                },
                worktrees: vec![worktree("/work/acme/webshop/main")],
            }],
            ungrouped: Vec::new(),
        };

        let overview = CoreOverview::overview(
            workspace,
            SessionsByPath::new(),
            &PullRequests::default(),
            Vec::new(),
        );

        assert_eq!(overview.projects[0].path, "/work/acme/webshop");
        assert_eq!(overview.projects[0].name, "acme/webshop");
        assert_eq!(overview.projects[0].aliases, vec!["ac/webshop"]);
    }

    struct OnePullRequest;

    impl PullRequestSource for OnePullRequest {
        fn pull_requests(
            &self,
            _worktree: &std::path::Path,
        ) -> Result<Vec<PullRequest>, komrade_github::GitHubError> {
            Ok(vec![PullRequest {
                number: 83,
                title: "add login".to_string(),
                state: PullRequestState::Merged,
                is_draft: false,
                base: "main".to_string(),
                head: "feat/login".to_string(),
                url: "https://github.com/acme/app/pull/83".to_string(),
            }])
        }
    }

    fn in_repository(path: &str, branch: &str, repository: &str) -> WorkspaceWorktree {
        WorkspaceWorktree {
            branch: Some(branch.to_string()),
            repository: Some(PathBuf::from(repository)),
            ..worktree(path)
        }
    }

    #[test]
    fn only_repositories_with_a_branch_besides_the_default_are_asked() {
        let workspace = Workspace {
            ungrouped: vec![worktree("/elsewhere/tool")],
            ..in_work(vec![
                in_repository("/work/app", "main", "/work/app/.git"),
                in_repository("/work/app-login", "feat/login", "/work/app/.git"),
                in_repository("/work/lib", "master", "/work/lib/.git"),
            ])
        };

        assert_eq!(
            OverviewRefresher::repositories(&workspace),
            BTreeMap::from([(
                PathBuf::from("/work/app/.git"),
                PathBuf::from("/work/app-login")
            )])
        );
    }

    #[test]
    fn a_worktree_carries_the_pull_request_of_its_branch() {
        let login = in_repository("/work/app-login", "feat/login", "/work/app/.git");
        let workspace = Workspace {
            ungrouped: vec![login.clone()],
            ..Workspace::default()
        };
        let pull_requests = PullRequests::default();

        assert!(OverviewRefresher::refresh_pull_requests(
            &workspace,
            &pull_requests,
            &OnePullRequest
        ));

        let mapped = CoreOverview::worktree(login, &mut SessionsByPath::new(), &pull_requests);
        assert_eq!(
            mapped.pull_request,
            Some(OverviewPullRequest {
                number: 83,
                title: "add login".to_string(),
                state: OverviewPullRequestState::Merged,
                is_draft: false,
                base: "main".to_string(),
                url: "https://github.com/acme/app/pull/83".to_string(),
            })
        );
        let asked_again = Workspace {
            ungrouped: vec![in_repository(
                "/work/app-login",
                "feat/login",
                "/work/app/.git",
            )],
            ..Workspace::default()
        };
        assert!(!CoreOverview::refresh_pull_requests_of(
            &asked_again,
            &["/work/app-login".to_string()],
            &pull_requests,
            &OnePullRequest
        ));
        let main = in_repository("/work/app", "main", "/work/app/.git");
        assert_eq!(
            CoreOverview::worktree(main, &mut SessionsByPath::new(), &pull_requests).pull_request,
            None
        );
    }
}
