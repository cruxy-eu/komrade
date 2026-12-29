//! `komrade session pick`: choose a session or worktree to open, or start a session, in a terminal UI.
//!
//! What the picker lists and what each key asks for is `komrade_picker`. This opens it on the terminal, over the
//! control plane of the daemon, and does what I chose in it.

mod carry_out;
mod follow;
mod lobby;
mod recent;
mod screen;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Args;
use komrade_dirs::KomradeDirs;
use komrade_machine::prelude::*;
use komrade_picker::{Choice, Picker, PickerConfiguration, PickerRecent, RunsIn};
use komrade_session::{Seat, Sits};
use komrade_sessions_client::{
    OpenTerminal, Session, SessionId, StartSessionInWorktree, StartShell, StartTerminal,
    TerminalName, TerminalOf,
};

use crate::caller::name_of;
use crate::cmd::session::open::attach;
use crate::error::CmdError;
use crate::global::GlobalArgs;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use recent::RecentlyOpened;
use screen::Screen;

pub use lobby::lobby;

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

/// Opens the picker, and what I choose in it at `seat`.
pub async fn pick(args: PickArgs, seat: &impl Seat) -> Result<(), CmdError> {
    pick_in(args, seat, RunsIn::Command).await
}

/// Opens the picker in the lobby, which may be the last tmux session in my terminal.
pub async fn pick_in_lobby(args: PickArgs, seat: &impl Seat) -> Result<(), CmdError> {
    pick_in(args, seat, RunsIn::Lobby).await
}

/// When what I chose fails, the picker is there again as it was, and says why: a worktree that it listed may be gone.
async fn pick_in(args: PickArgs, seat: &impl Seat, runs_in: RunsIn) -> Result<(), CmdError> {
    let picking = Picking::new(args, seat).await?;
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
struct Picking<'a, S: Seat> {
    seat: &'a S,
    daemon: Arc<ControlPlane>,
    recent: RecentlyOpened,
    recent_count: usize,
    current_worktree: Option<PathBuf>,
    new_session_in: Option<PathBuf>,
}

impl<'a, S: Seat> Picking<'a, S> {
    async fn new(args: PickArgs, seat: &'a S) -> Result<Self, CmdError> {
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
            seat,
            daemon: Arc::new(as_proven(args.daemon).await?),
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
        if self.seat.sits() == Sits::Outside {
            return attach(self.seat, &name).await;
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

    /// Shows the session `id` where I am: in place of the terminal I am in, or right here when I am in none.
    async fn open_session(&self, id: SessionId) -> Result<(), CmdError> {
        if self.seat.sits() == Sits::InTerminal {
            return self.show(TerminalOf::Session { id }).await;
        }
        let started = self
            .daemon
            .sessions()
            .start_terminal(StartTerminal { id })
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match started {
            Ok(started) => attach(self.seat, &started.session.terminal).await,
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    /// Shows my shell in `directory` where I am, which is no session.
    async fn open_shell(&self, directory: PathBuf) -> Result<(), CmdError> {
        if self.seat.sits() == Sits::InTerminal {
            return self.show(TerminalOf::Shell { directory }).await;
        }
        let started = self
            .daemon
            .sessions()
            .start_shell(StartShell { directory })
            .await
            .map_err(|error| self.daemon.unsent(&error))?;
        match started {
            Ok(shell) => attach(self.seat, &shell.terminal).await,
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
    }

    async fn show(&self, of: TerminalOf) -> Result<(), CmdError> {
        let client = name_of(self.seat).await;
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

#[cfg(test)]
mod tests {
    use komrade_session::{MemorySeat, SeatCall, Show};
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::soon;

    /// Carries out `choice` for whoever sits at `seat`, and says what the daemon was asked for it.
    async fn chosen(seat: &MemorySeat, choice: Choice) -> Vec<String> {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let kept = tempfile::tempdir().unwrap();
        let picking = Picking {
            seat,
            daemon: Arc::new(daemon.plane.clone()),
            recent: RecentlyOpened::new(kept.path().join("recent.toml")),
            recent_count: 5,
            current_worktree: None,
            new_session_in: None,
        };
        let done = soon(picking.carry_out(choice)).await;
        assert!(done.is_ok(), "{:?}", daemon.asked());
        daemon.asked()
    }

    fn session() -> Choice {
        Choice::Open(Box::new(session_in(Place::Free)))
    }

    #[tokio::test]
    async fn from_inside_a_terminal_the_daemon_shows_what_i_chose_at_my_seat() {
        let seat = MemorySeat::in_terminal("komrade-lobby").called("/dev/ttys004");

        for (choice, asked) in [
            (session(), "show the session `a1b2c3d4` at `/dev/ttys004`"),
            (
                Choice::OpenTmux("notes".to_owned()),
                "show the terminal `notes` at `/dev/ttys004`",
            ),
            (
                Choice::OpenWorktree("/git/fix".into()),
                "show the shell in `/git/fix` at `/dev/ttys004`",
            ),
        ] {
            assert_eq!(chosen(&seat, choice).await, [asked]);
        }
        assert!(seat.calls().is_empty(), "{:?}", seat.calls());
    }

    #[tokio::test]
    async fn from_outside_i_attach_here_and_the_daemon_only_starts_a_session() {
        let shown = |terminal: &str| {
            let terminal = komrade_session::TerminalName::new(terminal);
            SeatCall::Show(terminal, Show::Here)
        };
        let seat = MemorySeat::outside();

        let started = chosen(&seat, session()).await;
        let attached = chosen(&seat, Choice::OpenTmux("notes".to_owned())).await;

        assert_eq!(started, ["start the terminal of `a1b2c3d4`"]);
        assert!(attached.is_empty(), "{attached:?}");
        assert_eq!(seat.calls(), [shown("login"), shown("notes")]);
    }
}
