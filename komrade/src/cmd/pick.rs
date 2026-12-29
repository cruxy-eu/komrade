//! `komrade session pick`: choose a session or worktree to open, or start a session, in a terminal UI.
//!
//! What the picker lists and what each key asks for is `komrade_picker`. This opens it on the terminal, over the
//! control plane of the daemon, and does what I chose in it.

mod carry_out;
mod follow;
mod recent;
mod screen;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;
use komrade_picker::{Choice, Picker, PickerConfiguration, PickerRecent, RunsIn};
use komrade_sessions_client::{
    OpenTerminal, Session, SessionId, StartSessionInWorktree, StartShell, StartTerminal,
    TerminalName, TerminalOf,
};

use crate::cmd::CmdError;
use crate::cmd::global::GlobalArgs;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::open::attach;
use crate::cmd::tmux;
use recent::RecentlyOpened;
use screen::Screen;

#[derive(Args, Clone)]
pub struct PickArgs {
    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(flatten)]
    pub daemon: SocketArgs,

    /// Open on the dialog starting a session, in the project of the
    /// current directory; esc quits
    #[arg(long)]
    pub new: bool,
}

/// Opens the picker, and what I choose in it.
pub async fn pick(args: PickArgs) -> Result<(), CmdError> {
    pick_in(args, RunsIn::Command).await
}

/// Opens the picker in the lobby, which may be the last tmux session in my terminal.
pub async fn pick_in_lobby(args: PickArgs) -> Result<(), CmdError> {
    pick_in(args, RunsIn::Lobby).await
}

/// When what I chose fails, the picker is there again as it was, and says why: a worktree that it listed may be gone.
async fn pick_in(args: PickArgs, runs_in: RunsIn) -> Result<(), CmdError> {
    let picking = Picking::new(args)?;
    let mut screen = Screen::new(picking.picker(runs_in), Arc::clone(&picking.daemon));
    loop {
        let choice = screen
            .choose()
            .or_raise(|| CmdError::failed("The picker lost its terminal"))?;
        if let Choice::NoDaemon { reason } = choice {
            bail!(CmdError::failed(reason));
        }
        match picking.carry_out(choice).await {
            Ok(()) => return Ok(()),
            Err(NotDone::Failed { reason }) => screen.failed(reason),
            Err(NotDone::NotOpened { session, reason }) => screen.made(*session, reason),
        }
    }
}

/// Why what I chose did not happen.
enum NotDone {
    Failed {
        reason: String,
    },
    /// A new session was made, and is there.
    NotOpened {
        session: Box<Session>,
        reason: String,
    },
}

impl NotDone {
    fn failed(error: Exn<CmdError>) -> Self {
        Self::Failed {
            reason: error.to_string(),
        }
    }
}

/// What the picker is opened with, and what a choice is carried out through.
struct Picking {
    daemon: Arc<ControlPlane>,
    recent: RecentlyOpened,
    recent_count: usize,
    current_worktree: Option<PathBuf>,
    new_session_in: Option<PathBuf>,
}

impl Picking {
    fn new(args: PickArgs) -> Result<Self, CmdError> {
        let dirs = KomradeDirs::from_env()
            .or_raise(|| CmdError::failed("Failed to locate komrade's directories"))?;
        let config = args
            .global
            .config_here(&dirs)
            .or_raise(|| CmdError::failed("Failed to read the configuration"))?;
        let here = std::env::current_dir().ok();
        let current_worktree = here.as_deref().and_then(checkout_around);
        let new_session_in = args.new.then(|| current_worktree.clone().or(here));
        Ok(Self {
            daemon: Arc::new(ControlPlane::at(args.daemon)?),
            recent: RecentlyOpened::new(dirs.recent()),
            recent_count: config.picker.recent,
            current_worktree,
            new_session_in: new_session_in.flatten(),
        })
    }

    fn picker(&self, runs_in: RunsIn) -> Picker {
        Picker::new(PickerConfiguration {
            current_worktree: self.current_worktree.clone(),
            home: std::env::home_dir(),
            recent: self.recent.list(),
            recent_count: self.recent_count,
            new_session_in: self.new_session_in.clone(),
            runs_in,
        })
    }

    async fn carry_out(&self, choice: Choice) -> std::result::Result<(), NotDone> {
        let done = match choice {
            Choice::Quit => Ok(()),
            Choice::NoDaemon { reason } => Err(CmdError::failed(reason).into()),
            Choice::Shell => Err(become_shell().into()),
            Choice::Open(session) => {
                self.remember(PickerRecent::Worktree(session.directory));
                self.open_session(session.id).await
            }
            Choice::OpenWorktree(directory) => {
                self.remember(PickerRecent::Worktree(directory.clone()));
                self.open_shell(directory).await
            }
            Choice::OpenTmux(name) => {
                self.remember(PickerRecent::Tmux(name.clone()));
                self.open_terminal(name).await
            }
            Choice::Create { cwd, prompt } => {
                let session = self.start(cwd, prompt).await.map_err(NotDone::failed)?;
                let opened = self.open_session(session.id.clone()).await;
                return opened.map_err(|error| NotDone::NotOpened {
                    session: Box::new(session),
                    reason: error.to_string(),
                });
            }
        };
        done.map_err(NotDone::failed)
    }

    /// Shows the tmux session `name`, which is no session of komrade's, where I am.
    async fn open_terminal(&self, name: String) -> Result<(), CmdError> {
        if !in_tmux() {
            return attach(&name).await;
        }
        let name = TerminalName::new(name)
            .or_raise(|| CmdError::failed("tmux has no session of that name"))?;
        self.show(TerminalOf::Terminal { name }).await
    }

    /// Starts a session described by `prompt`, in a worktree next to the one at `cwd`.
    async fn start(&self, cwd: PathBuf, prompt: String) -> Result<Session, CmdError> {
        let start = StartSessionInWorktree {
            directory: cwd,
            prompt: Some(prompt),
            branch: None,
        };
        let sessions = self.daemon.patient_sessions();
        let started = sessions
            .start_session_in_worktree(start)
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match started {
            Ok(session) => {
                self.remember(PickerRecent::Worktree(session.directory.clone()));
                Ok(session)
            }
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    /// Shows the session `id` where I am: in this tmux client, or attached to this terminal.
    async fn open_session(&self, id: SessionId) -> Result<(), CmdError> {
        if in_tmux() {
            return self.show(TerminalOf::Session { id }).await;
        }
        let started = self
            .daemon
            .sessions()
            .start_terminal(StartTerminal { id })
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match started {
            Ok(started) => attach(&started.session.terminal).await,
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    /// Shows my shell in `directory` where I am, which is no session.
    async fn open_shell(&self, directory: PathBuf) -> Result<(), CmdError> {
        if in_tmux() {
            return self.show(TerminalOf::Shell { directory }).await;
        }
        let started = self
            .daemon
            .sessions()
            .start_shell(StartShell { directory })
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match started {
            Ok(shell) => attach(&shell.terminal).await,
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    async fn show(&self, of: TerminalOf) -> Result<(), CmdError> {
        let client = tmux::client();
        let opened = self
            .daemon
            .sessions()
            .open_terminal(OpenTerminal { of, client })
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match opened {
            Ok(_) => Ok(()),
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    /// Remembering what was opened never keeps it from opening.
    fn remember(&self, opened: PickerRecent) {
        if let Err(error) = self.recent.record(opened) {
            tracing::warn!(%error, "what was opened is not remembered");
        }
    }
}

fn in_tmux() -> bool {
    std::env::var_os("TMUX").is_some()
}

/// The checkout that `directory` is in. A bare clone is none, and neither is the directory around one.
fn checkout_around(directory: &Path) -> Option<PathBuf> {
    let around = komrade_git::repository_around(directory)?;
    komrade_git::is_checkout(around).then(|| around.to_path_buf())
}

/// Becomes my shell, in my home. It returns only why that failed.
fn become_shell() -> CmdError {
    use std::os::unix::process::CommandExt;

    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    let mut command = std::process::Command::new(&shell);
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    let error = command.exec();
    CmdError::failed(format!("{} did not start: {error}", shell.display()))
}
