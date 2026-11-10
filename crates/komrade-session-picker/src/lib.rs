//! A terminal UI to pick a komrade session or worktree to open, or to start a
//! new session next to an existing worktree.

mod app;
mod rows;
mod ui;

pub use app::Choice;
pub use rows::{PickerData, PickerSession, PickerWorktree};

use app::App;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use thiserror::Error;

/// Where the picker reads what it lists. It is read on a background thread,
/// again and again while the picker is open, so a slow read never blocks
/// the keys.
pub trait PickerSource: Send + 'static {
    fn load(&self) -> PickerData;
}

#[derive(Debug, Error)]
pub enum PickerError {
    #[error("terminal error: {0}")]
    Terminal(#[from] std::io::Error),
}

pub struct Picker<S> {
    source: S,
    current_worktree: Option<PathBuf>,
}

impl<S: PickerSource> Picker<S> {
    /// How long the picker waits for a key before it looks for fresh data.
    const KEY_WAIT: Duration = Duration::from_millis(100);

    /// How long after a read the source is read again.
    const REFRESH_INTERVAL: Duration = Duration::from_secs(5);

    /// `current_worktree` is the worktree the picker was started from; its
    /// group is listed first and is where a new session goes by default.
    pub fn new(source: S, current_worktree: Option<PathBuf>) -> Self {
        Self {
            source,
            current_worktree,
        }
    }

    /// Take over the terminal until the user picks something or quits.
    pub fn run(self) -> Result<Choice, PickerError> {
        let mut app = App::new(self.current_worktree);
        let (data_tx, data_rx) = mpsc::channel();
        // Dropped when the picker returns, which ends the loader.
        let (_refresh_tx, refresh_rx) = mpsc::channel::<()>();
        let source = self.source;
        std::thread::spawn(move || Self::load_loop(&source, &data_tx, &refresh_rx));

        let mut terminal = ratatui::init();
        let result = Self::event_loop(&mut terminal, &mut app, &data_rx);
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
            if refresh.recv_timeout(Self::REFRESH_INTERVAL) == Err(RecvTimeoutError::Disconnected)
            {
                return;
            }
        }
    }

    fn event_loop(
        terminal: &mut DefaultTerminal,
        app: &mut App,
        data: &Receiver<PickerData>,
    ) -> Result<Choice, PickerError> {
        loop {
            while let Ok(fresh) = data.try_recv() {
                app.set_data(fresh);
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
            }
        }
    }
}
