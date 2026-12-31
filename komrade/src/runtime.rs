//! What komrade runs on, put together: the archive and the machine of a daemon, and the seat of a command.
//!
//! No command speaks to tmux: it is put together here alone, and another terminal runtime would take its place here.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use komrade_agents::environment::OF_AN_AGENT;
use komrade_archive_sqlite::SqliteArchive;
use komrade_git::GitoxideBackend;
use komrade_machine::client::Context;
use komrade_machine::prelude::*;
use komrade_session::{Seat, SessionStores, SessionsEvent};
use komrade_tmux::{TmuxContext, TmuxEnvironment, TmuxPtyBackend, TmuxSeat};
use tokio::sync::mpsc;

/// The variables of my shell that say where my terminals are, which a service takes along to find the same ones.
pub const WHERE_TERMINALS_ARE: [&str; 1] = ["TMUX_TMPDIR"];

/// What to do for a daemon that finds no tmux.
const WITHOUT_TMUX: &str = "A daemon that runs as a service keeps the one of its install: once tmux is there, run \
                            `komrade daemon install` again";

/// What a daemon keeps on disk, for each of its parts.
pub type Archive = SqliteArchive;

/// The records of the sessions in it.
pub type SessionRecords = <Archive as SessionStores>::SessionStore;

/// The seat of whoever runs this command.
pub fn seat() -> impl Seat + 'static {
    seat_over(terminals())
}

/// The terminals on my default tmux server.
fn terminals() -> TmuxPtyBackend<TmuxContext> {
    TmuxPtyBackend::new(tmux())
}

/// The same, for a daemon.
fn terminals_of_a_daemon() -> TmuxPtyBackend<TmuxContext> {
    terminals().advising_when_missing(WITHOUT_TMUX)
}

/// My default tmux server. A process has one, so that all of it knows when tmux hangs, and asks it one thing alone.
fn tmux() -> Arc<TmuxContext> {
    static TMUX: LazyLock<Arc<TmuxContext>> =
        LazyLock::new(|| Arc::new(TmuxContext::new(&OF_AN_AGENT)));
    Arc::clone(&TMUX)
}

fn seat_over(terminals: TmuxPtyBackend<TmuxContext>) -> TmuxSeat<TmuxContext> {
    TmuxSeat::new(terminals, TmuxEnvironment::of_this_process())
}

/// The machine that a daemon runs sessions on: git, their records in its archive, and their terminals.
pub struct Machine {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: SessionRecords,
    terminals: TmuxPtyBackend<TmuxContext>,
    seat: TmuxSeat<TmuxContext>,
    /// Hears what happened to a session.
    told: mpsc::UnboundedSender<SessionsEvent>,
}

impl Machine {
    /// The machine for the repository around `worktree`, or around the directory that this runs in without one. Whoever
    /// is `told` hears each time that a session started or ended.
    pub fn new(
        config: Config,
        sessions: SessionRecords,
        told: mpsc::UnboundedSender<SessionsEvent>,
        worktree: Option<&Path>,
    ) -> Self {
        let worktree = worktree.map(PathBuf::from);
        Self {
            git: GitoxideBackend::open(worktree.as_ref(), config.git.options.clone()).ok(),
            config,
            sessions,
            terminals: terminals_of_a_daemon(),
            seat: seat_over(terminals()),
            told,
        }
    }
}

impl Context for Machine {
    type Git = GitoxideBackend;
    type Sessions = SessionRecords;
    type Pty = TmuxPtyBackend<TmuxContext>;
    type Seat = TmuxSeat<TmuxContext>;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or_else(|| GitUnavailable.into())
    }

    fn sessions(&self) -> &SessionRecords {
        &self.sessions
    }

    fn pty(&self) -> Option<&TmuxPtyBackend<TmuxContext>> {
        Some(&self.terminals)
    }

    fn seat(&self) -> &TmuxSeat<TmuxContext> {
        &self.seat
    }

    fn worktrees(&self) -> Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable> {
        let git = self.git().or_raise(|| WorktreesUnavailable)?;
        Ok(WorktreeManager::new(
            git,
            &self.config.worktree,
            &self.config.branch,
            self.config.config_dir.as_deref(),
        ))
    }

    fn tell(&self, event: SessionsEvent) {
        // Whoever heard them is gone when the daemon stops.
        let _ = self.told.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_a_process_asks_the_same_tmux() {
        assert!(Arc::ptr_eq(&tmux(), &tmux()));
    }

    #[test]
    fn a_tmux_server_that_komrade_starts_gets_nothing_of_an_agent() {
        assert_eq!(terminals().dropped(), OF_AN_AGENT);
    }

    #[test]
    fn a_daemon_that_finds_no_tmux_says_to_install_its_service_again() {
        let advice = terminals_of_a_daemon().when_missing();
        assert!(advice.contains("`komrade daemon install`"), "{advice}");
    }

    #[test]
    fn a_daemon_works_with_its_machine_from_every_thread() {
        fn shared<T: Send + Sync>() {}
        shared::<Client<Machine>>();
    }
}
