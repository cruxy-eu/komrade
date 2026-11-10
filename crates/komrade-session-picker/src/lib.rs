//! A terminal UI to pick a komrade session or worktree to open, or to start a
//! new session next to an existing worktree.

mod app;
mod rows;
mod ui;

pub use app::Choice;
pub use rows::{PickerSession, PickerWorktree};

use app::App;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::path::PathBuf;
use thiserror::Error;

/// Where the picker gets worktrees that have no komrade session.
pub trait WorktreeSource {
    fn worktrees(&self) -> Vec<PickerWorktree>;

    /// The directories that group worktrees and sessions. One outside every
    /// group is grouped by its parent directory.
    fn groups(&self) -> Vec<PathBuf>;
}

#[derive(Debug, Error)]
pub enum PickerError {
    #[error("terminal error: {0}")]
    Terminal(#[from] std::io::Error),
}

pub struct Picker {
    sessions: Vec<PickerSession>,
    worktrees: Vec<PickerWorktree>,
    groups: Vec<PathBuf>,
    current_worktree: Option<PathBuf>,
}

impl Picker {
    /// `current_worktree` is the worktree the picker was started from; its
    /// group is listed first and is where a new session goes by default.
    pub fn new(sessions: Vec<PickerSession>, current_worktree: Option<PathBuf>) -> Self {
        Self {
            sessions,
            worktrees: Vec::new(),
            groups: Vec::new(),
            current_worktree,
        }
    }

    /// Also list the worktrees `source` knows about, in its groups.
    pub fn with_worktrees(mut self, source: &dyn WorktreeSource) -> Self {
        self.worktrees = source.worktrees();
        self.groups = source.groups();
        self
    }

    /// Take over the terminal until the user picks something or quits.
    pub fn run(self) -> Result<Choice, PickerError> {
        let mut app = App::new(
            self.sessions,
            self.worktrees,
            &self.groups,
            self.current_worktree,
        );
        let mut terminal = ratatui::init();
        let result = Self::event_loop(&mut terminal, &mut app);
        ratatui::restore();
        result
    }

    fn event_loop(terminal: &mut DefaultTerminal, app: &mut App) -> Result<Choice, PickerError> {
        loop {
            terminal.draw(|frame| app.render(frame))?;
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if let Some(choice) = app.handle_key(key) {
                    return Ok(choice);
                }
            }
        }
    }
}
