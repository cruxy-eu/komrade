//! A terminal UI to pick a komrade session or worktree to open, or to start a
//! new session next to an existing worktree.

mod app;
mod recent;
mod rows;
mod search;
mod ui;

pub use app::Choice;
pub use recent::{PickerRecent, RecentError, RecentlyOpened};
pub use rows::{
    Directory, PickerBuildDir, PickerData, PickerProject, PickerPullRequest,
    PickerPullRequestState, PickerSession, PickerTmuxSession, PickerTmuxWindow, PickerWorktree,
    PickerWorktreeKind,
};

use app::{Action, App, Done};
use komrade_session::Session;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use thiserror::Error;

/// Where the picker reads what it lists. It is read on a background thread,
/// again and again while the picker is open, so a slow read never blocks
/// the keys.
pub trait PickerSource: Send + Sync + 'static {
    fn load(&self) -> PickerData;

    /// What the tmux session called `tmux_session` shows right now, or
    /// `None` when it cannot be read.
    fn preview(&self, tmux_session: &str) -> Option<String>;
}

/// What cleaning the build directories of a worktree did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// The bytes freed.
    pub bytes: u64,
    /// Those that stay, relative to the worktree, because a repository is in
    /// them, or may be.
    pub kept: Vec<PathBuf>,
}

/// What the picker does without closing. Each runs on a background thread;
/// an error is the message to show.
pub trait PickerActions: Send + Sync + 'static {
    /// Delete the build directories of `worktree`.
    fn clean(&self, worktree: &Path) -> Result<Cleaned, String>;

    /// Remove `session`: its worktree, its tmux session and its entry.
    /// Refuses when work would be lost, unless `force`.
    fn delete_session(&self, session: &Session, force: bool) -> Result<(), String>;

    /// Remove the worktree at `worktree`, one without a session, and its
    /// tmux session. Refuses when work would be lost, unless `force`.
    fn delete_worktree(&self, worktree: &Path, force: bool) -> Result<(), String>;

    /// Remove the clone at `clone`, the whole directory with its `.git`, and
    /// its tmux session. Nothing is checked first; the picker asks for its
    /// name before.
    fn delete_clone(&self, clone: &Path) -> Result<(), String>;

    /// Merge `pull_request`, the one of the worktree at `worktree`, on
    /// GitHub, then bring the local branch it merges into up to date.
    /// Returns why that local update failed, if it did; the merge stands.
    fn merge(
        &self,
        worktree: &Path,
        pull_request: &PickerPullRequest,
    ) -> Result<Option<String>, String>;
}

#[derive(Debug, Error)]
pub enum PickerError {
    #[error("terminal error: {0}")]
    Terminal(#[from] std::io::Error),
}

pub struct Picker<S> {
    source: Arc<S>,
    current_worktree: Option<PathBuf>,
    recent_count: usize,
    new_in: Option<PathBuf>,
}

impl<S: PickerSource + PickerActions> Picker<S> {
    /// How long the picker waits for a key before it looks for fresh data.
    const KEY_WAIT: Duration = Duration::from_millis(100);

    /// How long a tmux session's preview is shown before it is read again.
    const PREVIEW_INTERVAL: Duration = Duration::from_secs(1);

    /// How long after a read the source is read again.
    const REFRESH_INTERVAL: Duration = Duration::from_secs(5);

    /// `current_worktree` is the worktree the picker was started from; its
    /// group is listed first and is where a new session goes by default.
    pub fn new(source: S, current_worktree: Option<PathBuf>) -> Self {
        Self {
            source: Arc::new(source),
            current_worktree,
            recent_count: 0,
            new_in: None,
        }
    }

    /// Open on the dialog starting a session, in the project of `dir`, or
    /// the group it would be listed in; esc then quits.
    pub fn new_session_in(mut self, dir: PathBuf) -> Self {
        self.new_in = Some(dir);
        self
    }

    /// List up to `count` of what was opened last on top.
    pub fn recent(mut self, count: usize) -> Self {
        self.recent_count = count;
        self
    }

    /// Take over the terminal until the user picks something or quits.
    pub fn run(self) -> Result<Choice, PickerError> {
        let mut app = App::new(self.current_worktree, self.recent_count);
        if let Some(dir) = self.new_in {
            app = app.new_session_in(dir);
        }
        let (data_tx, data_rx) = mpsc::channel();
        // Dropped when the picker returns, which ends the loader.
        let (refresh_tx, refresh_rx) = mpsc::channel::<()>();
        let source = Arc::clone(&self.source);
        std::thread::spawn(move || Self::load_loop(&source, &data_tx, &refresh_rx));

        let mut terminal = ratatui::init();
        let result = Self::event_loop(&mut terminal, &mut app, &self.source, &data_rx, &refresh_tx);
        ratatui::restore();
        result
    }

    /// Read the source now, then again after every interval or request,
    /// until the picker is gone.
    fn load_loop(source: &S, data: &Sender<PickerData>, refresh: &Receiver<()>) {
        loop {
            if data.send(source.load()).is_err() {
                return;
            }
            if refresh.recv_timeout(Self::REFRESH_INTERVAL) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
        }
    }

    fn event_loop(
        terminal: &mut DefaultTerminal,
        app: &mut App,
        actions: &Arc<S>,
        data: &Receiver<PickerData>,
        refresh: &Sender<()>,
    ) -> Result<Choice, PickerError> {
        let (done_tx, done_rx) = mpsc::channel();
        let (preview_tx, preview_rx) = mpsc::channel();
        let mut previewed: Option<(String, Instant)> = None;
        loop {
            while let Ok(fresh) = data.try_recv() {
                app.set_data(fresh);
            }
            while let Ok((name, text)) = preview_rx.try_recv() {
                app.set_preview(name, text);
            }
            if let Some(name) = app.selected_tmux() {
                let fresh = previewed.as_ref().is_some_and(|(shown, at)| {
                    shown == name && at.elapsed() < Self::PREVIEW_INTERVAL
                });
                if !fresh {
                    previewed = Some((name.to_string(), Instant::now()));
                    let source = Arc::clone(actions);
                    let preview = preview_tx.clone();
                    let name = name.to_string();
                    std::thread::spawn(move || {
                        if let Some(text) = source.preview(&name) {
                            let _ = preview.send((name, text));
                        }
                    });
                }
            }
            while let Ok((action, result)) = done_rx.try_recv() {
                app.finish(&action, result);
                // The loader has gone when the picker is closing.
                let _ = refresh.send(());
            }
            terminal.draw(|frame| app.render(frame))?;
            if !event::poll(Self::KEY_WAIT)? {
                continue;
            }
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if let Some(choice) = app.handle_key(key) {
                    return Ok(choice);
                }
                for action in app.take_actions() {
                    let actions = Arc::clone(actions);
                    let done = done_tx.clone();
                    std::thread::spawn(move || {
                        let result = Self::perform(&actions, &action);
                        let _ = done.send((action, result));
                    });
                }
            }
        }
    }

    fn perform(actions: &S, action: &Action) -> Result<Done, String> {
        match action {
            Action::Clean { worktree, .. } => actions.clean(worktree).map(Done::Freed),
            Action::DeleteSession { session, force, .. } => actions
                .delete_session(session, *force)
                .map(|()| Done::Deleted),
            Action::DeleteWorktree { worktree, force } => actions
                .delete_worktree(&worktree.path, *force)
                .map(|()| Done::Deleted),
            Action::DeleteClone { clone } => {
                actions.delete_clone(&clone.path).map(|()| Done::Deleted)
            }
            Action::Merge {
                worktree,
                pull_request,
                ..
            } => actions
                .merge(worktree, pull_request)
                .map(|local_problem| Done::Merged { local_problem }),
        }
    }
}
