//! `komrade session pick`: choose a session or worktree to open, or start a
//! session, from a terminal UI.

use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::local_daemon::LocalDaemon;
use clap::Args;
use komrade_api_client::{
    ApiClient, Overview, OverviewPullRequestState, OverviewWorktree, RefreshOverviewRequest,
    SessionId,
};
use komrade_dirs::KomradeDirs;
use komrade_machine::client::{
    DefaultContext, ListSessionsOpts, OpenMode, OpenSessionOpts, RemoveWorktreeOpts, SessionEntry,
    StartSessionOpts,
};
use komrade_machine::prelude::*;
use komrade_machine::workspace::{BuildDirs, Workspace, WorkspaceCache, WorkspaceWorktree};
use komrade_machine::worktree_kind::WorktreeKind;
use komrade_pty::PtyName;
use komrade_session_picker::{
    Choice, Cleaned, Directory, Picker, PickerActions, PickerBuildDir, PickerData, PickerProject,
    PickerPullRequest, PickerPullRequestState, PickerRecent, PickerSession, PickerSource,
    PickerTmuxSession, PickerTmuxWindow, PickerWorktree, PickerWorktreeKind, RecentlyOpened,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Args)]
pub struct PickArgs {
    #[command(flatten)]
    pub global: GlobalArgs,

    /// The daemon's Unix socket [default: $XDG_RUNTIME_DIR/komrade/daemon.sock]
    #[arg(long, env = "KOMRADE_SOCKET")]
    pub socket: Option<PathBuf>,

    /// Open on the dialog starting a session, in the project of the
    /// current directory; esc quits
    #[arg(long)]
    pub new: bool,
}

impl HasGlobalArgs for PickArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub async fn pick(args: PickArgs) -> Result<(), CmdError> {
    let client = Arc::new(
        args.client()
            .or_raise(|| CmdError::failed("Failed to create client"))?,
    );
    let current_worktree = client.git().ok().and_then(|git| git.repo_root().ok());
    let dirs = KomradeDirs::from_env()
        .or_raise(|| CmdError::failed("Failed to locate komrade's directories"))?;
    let recent = RecentlyOpened::new(dirs.recent());

    let source = MachineSource {
        client: Arc::clone(&client),
        recent: recent.clone(),
        global: args.global.clone(),
        socket: args.socket.clone(),
        current_worktree: current_worktree.clone(),
        runtime: tokio::runtime::Handle::current(),
    };
    let mut picker =
        Picker::new(source, current_worktree.clone()).recent(client.config().picker.recent);
    if args.new
        && let Some(here) = current_worktree.or_else(|| std::env::current_dir().ok())
    {
        picker = picker.new_session_in(here.canonicalize().unwrap_or(here));
    }
    let choice = picker
        .run()
        .or_raise(|| CmdError::failed("Failed to run the picker"))?;

    let mode = if std::env::var_os("TMUX").is_some() {
        OpenMode::Switch
    } else {
        OpenMode::Attach
    };
    match choice {
        Choice::Quit => Ok(()),
        Choice::Open(session) => {
            recent.remember(PickerRecent::Worktree(session.path.clone()));
            let opts = OpenSessionOpts {
                mode,
                ..OpenSessionOpts::default()
            };
            client
                .open_session(session.id.as_str(), opts)
                .await
                .or_raise(|| CmdError::failed("Failed to open the session"))?;
            Ok(())
        }
        Choice::OpenWorktree(worktree) => {
            let backend = client
                .pty()
                .ok_or_raise(|| CmdError::failed("No PTY backend available"))?;
            recent.remember(PickerRecent::Worktree(worktree.path.clone()));
            let name = client.config().projects.name_of(&worktree.path);
            let pty = WorkspaceWorktree::open_shell(backend, &worktree.path, name.as_deref())
                .or_raise(|| CmdError::failed("Failed to start a tmux session"))?;
            match mode {
                OpenMode::Switch => pty.switch_to(),
                OpenMode::Attach => pty.attach(),
            }
            .or_raise(|| CmdError::failed("Failed to open the worktree"))?;
            Ok(())
        }
        Choice::OpenTmux(name) => {
            let backend = client
                .pty()
                .ok_or_raise(|| CmdError::failed("No PTY backend available"))?;
            let pty = backend
                .connect(&PtyName::new(&name))
                .or_raise(|| CmdError::failed("The tmux session is gone"))?;
            recent.remember(PickerRecent::Tmux(name));
            match mode {
                OpenMode::Switch => pty.switch_to(),
                OpenMode::Attach => pty.attach(),
            }
            .or_raise(|| CmdError::failed("Failed to open the tmux session"))?;
            Ok(())
        }
        Choice::Create { cwd, prompt } => {
            let target = args
                .global
                .client_in(&cwd)
                .or_raise(|| CmdError::failed("Failed to create client"))?;
            let opts = StartSessionOpts::default()
                .cwd(cwd)
                .switch(mode == OpenMode::Switch);
            let output = target
                .start_session(&prompt, opts)
                .await
                .or_raise(|| CmdError::failed("Failed to start session"))?;
            recent.remember(PickerRecent::Worktree(output.session.path.clone()));
            if mode == OpenMode::Attach {
                let opts = OpenSessionOpts {
                    mode,
                    ..OpenSessionOpts::default()
                };
                target
                    .open_session(output.session.id.as_str(), opts)
                    .await
                    .or_raise(|| CmdError::failed("Failed to attach to the session"))?;
            }
            Ok(())
        }
    }
}

/// What is on this machine besides the registry's sessions: the worktrees,
/// the projects grouping them, and which sessions run.
struct MachineOverview {
    projects: Vec<PickerProject>,
    worktrees: Vec<PickerWorktree>,
    live_sessions: HashSet<SessionId>,
    /// The tmux sessions komrade did not start.
    tmux_sessions: Vec<PickerTmuxSession>,
}

impl MachineOverview {
    /// How long the daemon gets to answer before the picker scans itself.
    const DAEMON_TIMEOUT: Duration = Duration::from_secs(2);

    /// A client for the daemon on `socket`, or on the default socket.
    fn daemon(socket: Option<PathBuf>) -> Option<ApiClient> {
        LocalDaemon::at(socket).ok().map(|daemon| daemon.client)
    }

    /// The daemon's overview, or `None` when no daemon answers on `socket`.
    async fn from_daemon(socket: Option<PathBuf>) -> Option<Self> {
        let client = Self::daemon(socket)?;
        let overview = tokio::time::timeout(Self::DAEMON_TIMEOUT, client.overview().get())
            .await
            .ok()?
            .ok()?;
        Some(Self::from(overview))
    }

    /// Search the projects and the repository the picker runs in,
    /// and ask tmux which sessions run.
    fn scan(
        client: &Client<DefaultContext>,
        entries: &[SessionEntry],
        current_worktree: Option<&Path>,
    ) -> Self {
        let cache = WorkspaceCache::new(client.config());
        let also: Vec<PathBuf> = current_worktree
            .map(Path::to_path_buf)
            .into_iter()
            .collect();
        cache.refresh_worktrees(client.pty(), &also);
        let live_sessions = entries
            .iter()
            .map(|entry| &entry.session)
            .filter(|session| !session.is_stale() && client.pty_alive(&session.pty()))
            .map(|session| session.id.clone())
            .collect();
        let workspace = cache.workspace(Vec::new());
        let session_names: Vec<PtyName> = entries.iter().map(|entry| entry.session.pty()).collect();
        let all = client
            .pty()
            .and_then(|backend| backend.sessions().ok())
            .unwrap_or_default();
        let tmux_sessions = workspace
            .other_tmux_sessions(all, &session_names)
            .into_iter()
            .map(|session| PickerTmuxSession {
                name: session.name,
                attached: session.attached,
                windows: session
                    .windows
                    .into_iter()
                    .map(|window| PickerTmuxWindow {
                        index: window.index,
                        name: window.name,
                        active: window.active,
                    })
                    .collect(),
            })
            .collect();
        Self {
            live_sessions,
            tmux_sessions,
            ..Self::from(workspace)
        }
    }
}

impl From<Overview> for MachineOverview {
    fn from(overview: Overview) -> Self {
        let projects = overview
            .projects
            .iter()
            .map(|project| PickerProject {
                path: PathBuf::from(&project.path),
                name: project.name.clone(),
                aliases: project.aliases.clone(),
            })
            .collect();
        let worktrees: Vec<OverviewWorktree> = overview
            .projects
            .into_iter()
            .flat_map(|project| project.worktrees)
            .chain(overview.ungrouped)
            .collect();
        let live_sessions = worktrees
            .iter()
            .flat_map(|worktree| &worktree.sessions)
            .filter(|session| session.live)
            .map(|session| session.id.clone())
            .collect();
        let tmux_sessions = overview
            .tmux_sessions
            .into_iter()
            .map(|session| PickerTmuxSession {
                name: session.name,
                attached: session.attached,
                windows: session
                    .windows
                    .into_iter()
                    .map(|window| PickerTmuxWindow {
                        index: window.index,
                        name: window.name,
                        active: window.active,
                    })
                    .collect(),
            })
            .collect();
        Self {
            tmux_sessions,
            projects,
            worktrees: worktrees
                .into_iter()
                .map(|worktree| PickerWorktree {
                    kind: kind_at(Path::new(&worktree.path)),
                    path: PathBuf::from(worktree.path),
                    branch: worktree.branch,
                    live: worktree.shell_live,
                    build_dirs: worktree.build_dirs.map(|build_dirs| {
                        build_dirs
                            .into_iter()
                            .map(|dir| PickerBuildDir {
                                path: PathBuf::from(dir.path),
                                bytes: dir.bytes,
                            })
                            .collect()
                    }),
                    pull_request: worktree.pull_request.map(|pull_request| PickerPullRequest {
                        number: pull_request.number,
                        title: pull_request.title,
                        state: match pull_request.state {
                            OverviewPullRequestState::Open => PickerPullRequestState::Open,
                            OverviewPullRequestState::Merged => PickerPullRequestState::Merged,
                            OverviewPullRequestState::Closed => PickerPullRequestState::Closed,
                        },
                        is_draft: pull_request.is_draft,
                        base: pull_request.base,
                        url: pull_request.url,
                    }),
                })
                .collect(),
            live_sessions,
        }
    }
}

impl From<Workspace> for MachineOverview {
    fn from(workspace: Workspace) -> Self {
        let projects = workspace
            .groups
            .iter()
            .map(|group| PickerProject {
                path: group.dir.path.clone(),
                name: group.dir.name(),
                aliases: workspace.aliases_of(&group.dir),
            })
            .collect();
        let worktrees = workspace
            .groups
            .into_iter()
            .flat_map(|group| group.worktrees)
            .chain(workspace.ungrouped)
            .map(|worktree: WorkspaceWorktree| PickerWorktree {
                kind: kind_at(&worktree.path),
                path: worktree.path,
                branch: worktree.branch,
                live: worktree.shell_live,
                build_dirs: worktree.build_dirs.map(|build_dirs| {
                    build_dirs
                        .iter()
                        .map(|dir| PickerBuildDir {
                            path: dir.path.clone(),
                            bytes: dir.bytes,
                        })
                        .collect()
                }),
                pull_request: None,
            })
            .collect();
        Self {
            projects,
            worktrees,
            live_sessions: HashSet::new(),
            tmux_sessions: Vec::new(),
        }
    }
}

/// What the worktree at `path` is, read on this machine, where the picker
/// and the worktrees it lists are.
fn kind_at(path: &Path) -> PickerWorktreeKind {
    match WorktreeKind::at(path) {
        WorktreeKind::Linked => PickerWorktreeKind::Linked,
        WorktreeKind::Clone => PickerWorktreeKind::Clone,
    }
}

/// Reads the sessions from the registry and the rest from the daemon, or
/// from a scan when no daemon answers.
struct MachineSource {
    client: Arc<Client<DefaultContext>>,
    recent: RecentlyOpened,
    /// To build a client for another repository.
    global: GlobalArgs,
    socket: Option<PathBuf>,
    current_worktree: Option<PathBuf>,
    /// The picker reads on its own thread, outside the runtime.
    runtime: tokio::runtime::Handle,
}

impl PickerSource for MachineSource {
    fn load(&self) -> PickerData {
        self.runtime.block_on(async {
            let opts = ListSessionsOpts {
                skip_checks: true,
                ..ListSessionsOpts::default()
            };
            let entries = match self.client.list_sessions(opts).await {
                Ok(entries) => entries,
                Err(err) => {
                    tracing::warn!("failed to list sessions: {err:?}");
                    Vec::new()
                }
            };
            let machine = match MachineOverview::from_daemon(self.socket.clone()).await {
                Some(machine) => machine,
                None => {
                    MachineOverview::scan(&self.client, &entries, self.current_worktree.as_deref())
                }
            };
            PickerData {
                sessions: entries
                    .into_iter()
                    .map(|entry| PickerSession {
                        live: machine.live_sessions.contains(&entry.session.id),
                        directory: directory_of(&entry.session),
                        session: entry.session,
                    })
                    .collect(),
                worktrees: machine.worktrees,
                projects: machine.projects,
                tmux_sessions: machine.tmux_sessions,
                recent: self.recent.list(),
            }
        })
    }

    fn preview(&self, tmux_session: &str) -> Option<String> {
        self.client.pty()?.preview(&PtyName::new(tmux_session)).ok()
    }
}

impl MachineSource {
    /// Have the daemon look at the machine now, and measure the build
    /// directories of `worktrees` again. Without a daemon the picker's next
    /// read scans the disk anyway.
    fn refresh_daemon(&self, worktrees: Vec<String>, pull_requests: Vec<String>) {
        self.runtime.block_on(async {
            let Some(daemon) = MachineOverview::daemon(self.socket.clone()) else {
                return;
            };
            let request = RefreshOverviewRequest {
                worktrees,
                pull_requests,
            };
            let _ = tokio::time::timeout(
                MachineOverview::DAEMON_TIMEOUT,
                daemon.overview().refresh(&request),
            )
            .await;
        });
    }

    /// Remove `session` with `client`, unless work would be lost and not
    /// `force`. None is when its directory stays.
    fn remove_session(
        &self,
        client: &Client<DefaultContext>,
        session: &Session,
        force: bool,
    ) -> std::result::Result<(), String> {
        if !force {
            refuse_lost_work(session, || client.git().map_err(|err| err.to_string()))?;
        }
        self.runtime
            .block_on(client.remove_session(
                session.id.as_str(),
                RemoveSessionOpts::default().force(force),
            ))
            .map_err(|err| err.to_string())?;
        Ok(())
    }
}

impl PickerActions for MachineSource {
    fn clean(&self, worktree: &Path) -> std::result::Result<Cleaned, String> {
        let git_options = self.client.config().git.options.clone();
        let cleaned = BuildDirs::clean(worktree, git_options).map_err(|err| err.to_string())?;
        self.refresh_daemon(vec![worktree.to_string_lossy().into_owned()], Vec::new());
        Ok(Cleaned {
            bytes: cleaned.bytes,
            kept: cleaned.kept,
        })
    }

    fn delete_session(&self, session: &Session, force: bool) -> std::result::Result<(), String> {
        if !session.reaches_directory() {
            self.remove_session(&self.client, session, force)?;
        } else {
            let client = self
                .global
                .client_in(&session.path)
                .map_err(|err| (*err).to_string())?;
            self.remove_session(&client, session, force)?;
        }
        self.refresh_daemon(Vec::new(), Vec::new());
        Ok(())
    }

    fn merge(
        &self,
        worktree: &Path,
        pull_request: &PickerPullRequest,
    ) -> std::result::Result<Option<String>, String> {
        komrade_github::GhCli
            .merge(worktree, pull_request.number)
            .map_err(|err| err.to_string())?;
        let local_problem = match self.global.client_in(worktree) {
            Ok(client) => client
                .fast_forward_branch(&pull_request.base)
                .err()
                .map(|err| err.to_string()),
            Err(err) => Some((*err).to_string()),
        };
        self.refresh_daemon(Vec::new(), vec![worktree.to_string_lossy().into_owned()]);
        Ok(local_problem)
    }

    fn delete_worktree(&self, worktree: &Path, force: bool) -> std::result::Result<(), String> {
        let client = self
            .global
            .client_in(worktree)
            .map_err(|err| (*err).to_string())?;
        self.runtime
            .block_on(client.remove_worktree(worktree, RemoveWorktreeOpts::default().force(force)))
            .map_err(|err| (*err).to_string())?;
        self.refresh_daemon(Vec::new(), Vec::new());
        Ok(())
    }

    fn delete_clone(&self, clone: &Path) -> std::result::Result<(), String> {
        self.runtime
            .block_on(self.client.remove_clone(clone))
            .map_err(|err| causes(&err))?;
        self.refresh_daemon(Vec::new(), Vec::new());
        Ok(())
    }
}

/// What the picker says of the directory of `session`.
fn directory_of(session: &Session) -> Directory {
    match session.directory() {
        komrade_machine::Directory::There => Directory::Present,
        komrade_machine::Directory::Gone => Directory::Gone,
        komrade_machine::Directory::Unreachable { .. } => Directory::Unreachable,
    }
}

/// Says what removing `session` would lose, unless its directory stays, is gone or cannot be reached: `git` is not opened then.
fn refuse_lost_work<'a, G: GitBackend + 'a>(
    session: &Session,
    git: impl FnOnce() -> std::result::Result<&'a G, String>,
) -> std::result::Result<(), String> {
    if !session.takes_worktree_along() || !session.reaches_directory() {
        return Ok(());
    }
    let git = git()?;
    if git
        .has_uncommitted_changes(&session.path)
        .map_err(|err| err.to_string())?
    {
        return Err("it has uncommitted changes".to_string());
    }
    if git
        .has_unpushed_commits(&session.path)
        .map_err(|err| err.to_string())?
    {
        return Err("it has unpushed commits".to_string());
    }
    Ok(())
}

/// `err` followed by what caused it, as one message for the picker:
/// `Failed to remove the clone: Permission denied (os error 13)`.
fn causes<E: std::error::Error + Send + Sync + 'static>(err: &Exn<E>) -> String {
    let mut message = err.to_string();
    let mut below = err.frame().children().first();
    while let Some(cause) = below {
        message.push_str(": ");
        message.push_str(&cause.error().to_string());
        below = cause.children().first();
    }
    message
}

/// Remembering what was opened must never keep it from opening.
trait Remember {
    fn remember(&self, opened: PickerRecent);
}

impl Remember for RecentlyOpened {
    fn remember(&self, opened: PickerRecent) {
        if let Err(err) = self.record(opened) {
            tracing::warn!("failed to remember what was opened: {err:?}");
        }
    }
}

trait PtyAlive {
    fn pty_alive(&self, name: &PtyName) -> bool;
}

impl PtyAlive for Client<DefaultContext> {
    fn pty_alive(&self, name: &PtyName) -> bool {
        self.pty()
            .and_then(|backend| backend.connect(name).ok())
            .is_some_and(|pty| pty.is_alive().unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_api_client::{
        OverviewProject, OverviewSession, OverviewTmuxSession, OverviewTmuxWindow,
    };
    use komrade_machine::workspace::{Project, ProjectDir, ProjectName, WorktreeGroup};

    fn session(id: &str, live: bool) -> OverviewSession {
        OverviewSession {
            id: SessionId::from(id),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
            live,
        }
    }

    #[test]
    fn git_is_asked_of_a_worktree_that_goes_with_its_session_and_not_of_a_directory_that_stays() {
        let no_git = || Err::<&komrade_git::MockGitBackend, _>("no repository".to_string());
        let made = Session::builder()
            .id("a1b2c3d4")
            .path(std::env::temp_dir())
            .branch("feat/login")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .build();
        let handed = Session {
            branch: String::new(),
            ..made.clone()
        };
        let adopted = Session {
            place: komrade_session::Place::Workspace {
                workspace: komrade_kernel::WorkspaceAddress {
                    factory: "kp".parse().unwrap(),
                    folders: Vec::new(),
                    name: "login".parse().unwrap(),
                },
            },
            ..made.clone()
        };

        assert_eq!(
            refuse_lost_work(&made, no_git),
            Err("no repository".to_string())
        );
        assert_eq!(refuse_lost_work(&handed, no_git), Ok(()));
        assert_eq!(refuse_lost_work(&adopted, no_git), Ok(()));
        let out_of_reach = Session {
            path: "/no-disk/feat-login".into(),
            ..made
        };
        assert_eq!(directory_of(&out_of_reach), Directory::Unreachable);
        assert_eq!(refuse_lost_work(&out_of_reach, no_git), Ok(()));
    }

    fn worktree(path: &str, shell_live: bool, sessions: Vec<OverviewSession>) -> OverviewWorktree {
        OverviewWorktree {
            path: path.to_string(),
            branch: Some("main".to_string()),
            shell_live,
            build_dirs: None,
            pull_request: None,
            sessions,
        }
    }

    #[test]
    fn a_scanned_workspace_gives_each_project_directory_under_the_names_of_its_project() {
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
                worktrees: vec![WorkspaceWorktree {
                    path: PathBuf::from("/work/acme/webshop/main"),
                    branch: Some("main".to_string()),
                    shell_live: false,
                    build_dirs: None,
                    repository: None,
                }],
            }],
            ungrouped: Vec::new(),
        };

        let machine = MachineOverview::from(workspace);

        assert_eq!(
            machine.projects,
            vec![PickerProject {
                path: PathBuf::from("/work/acme/webshop"),
                name: "acme/webshop".to_string(),
                aliases: vec!["ac/webshop".to_string()],
            }]
        );
        assert_eq!(
            machine.worktrees,
            vec![PickerWorktree {
                path: PathBuf::from("/work/acme/webshop/main"),
                kind: PickerWorktreeKind::Linked,
                branch: Some("main".to_string()),
                live: false,
                build_dirs: None,
                pull_request: None,
            }]
        );
    }

    #[test]
    fn a_daemon_overview_gives_projects_worktrees_and_live_sessions() {
        let overview = Overview {
            projects: vec![OverviewProject {
                path: "/work".to_string(),
                name: "work".to_string(),
                aliases: vec!["job".to_string()],
                worktrees: vec![
                    worktree("/work/app", true, vec![session("a1", true)]),
                    worktree("/work/lib", false, vec![session("b2", false)]),
                ],
            }],
            ungrouped: vec![worktree(
                "/elsewhere/tool",
                false,
                vec![session("c3", true)],
            )],
            tmux_sessions: vec![OverviewTmuxSession {
                name: "notes".to_string(),
                attached: true,
                windows: vec![OverviewTmuxWindow {
                    index: 0,
                    name: "zsh".to_string(),
                    active: true,
                }],
            }],
        };

        let machine = MachineOverview::from(overview);

        assert_eq!(
            machine.projects,
            vec![PickerProject {
                path: PathBuf::from("/work"),
                name: "work".to_string(),
                aliases: vec!["job".to_string()],
            }]
        );
        assert_eq!(
            machine.worktrees,
            vec![
                PickerWorktree {
                    path: PathBuf::from("/work/app"),
                    kind: PickerWorktreeKind::Linked,
                    branch: Some("main".to_string()),
                    live: true,
                    build_dirs: None,
                    pull_request: None,
                },
                PickerWorktree {
                    path: PathBuf::from("/work/lib"),
                    kind: PickerWorktreeKind::Linked,
                    branch: Some("main".to_string()),
                    live: false,
                    build_dirs: None,
                    pull_request: None,
                },
                PickerWorktree {
                    path: PathBuf::from("/elsewhere/tool"),
                    kind: PickerWorktreeKind::Linked,
                    branch: Some("main".to_string()),
                    live: false,
                    build_dirs: None,
                    pull_request: None,
                },
            ]
        );
        assert_eq!(
            machine.live_sessions,
            HashSet::from([SessionId::from("a1"), SessionId::from("c3")])
        );
        assert_eq!(
            machine.tmux_sessions,
            vec![PickerTmuxSession {
                name: "notes".to_string(),
                attached: true,
                windows: vec![PickerTmuxWindow {
                    index: 0,
                    name: "zsh".to_string(),
                    active: true,
                }],
            }]
        );
    }
}
