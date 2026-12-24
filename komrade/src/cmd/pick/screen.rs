//! The picker on this terminal: it draws, reads the keys, and does what the picker asks for until that closes.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use komrade_picker::{Choice, Effect, Input, Picker, ui};
use komrade_sessions_client::Session;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};
use tokio::runtime::Handle;

use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::pick::carry_out::{carry_out, preview};
use crate::cmd::pick::follow::Following;

/// How long the picker waits for a key before it looks at what the daemon said.
const KEY_WAIT: Duration = Duration::from_millis(100);

/// How long the screen of a tmux session is shown before it is read again.
const PREVIEW_INTERVAL: Duration = Duration::from_secs(1);

/// Drops what was typed so far: it was meant for no picker.
fn forget_typed() -> io::Result<()> {
    while event::poll(Duration::ZERO)? {
        event::read()?;
    }
    Ok(())
}

/// An open picker. It follows the daemon for as long as it is held, also while what I chose is carried out.
pub struct Screen {
    picker: Picker,
    inputs: Receiver<Input>,
    following: Following,
    daemon: Arc<ControlPlane>,
    sender: Sender<Input>,
    /// The tmux session whose screen was asked for last, and when.
    previewed: Option<(String, Instant)>,
    /// Whether keys may wait that I typed while no picker was there to see.
    was_away: bool,
}

impl Screen {
    pub fn new(picker: Picker, daemon: Arc<ControlPlane>) -> Self {
        let (sender, inputs) = mpsc::channel();
        Self {
            picker,
            inputs,
            following: Following::start(Arc::clone(&daemon), sender.clone()),
            daemon,
            sender,
            previewed: None,
            was_away: false,
        }
    }

    /// Takes over the terminal until I pick something or quit.
    pub fn choose(&mut self) -> io::Result<Choice> {
        let mut terminal = ratatui::init();
        let forgotten = match std::mem::replace(&mut self.was_away, true) {
            true => forget_typed(),
            false => Ok(()),
        };
        let choice = forgotten.and_then(|()| self.until_closed(&mut terminal));
        ratatui::restore();
        choice
    }

    /// What I chose failed, for this reason, which it says when it is there [again](Self::choose).
    pub fn failed(&mut self, reason: String) {
        self.picker.failed(reason);
    }

    /// The session that I described was made, and did not open for this reason.
    pub fn made(&mut self, session: Session, reason: String) {
        self.picker.made(session, reason);
    }

    fn until_closed(&mut self, terminal: &mut DefaultTerminal) -> io::Result<Choice> {
        loop {
            while let Ok(input) = self.inputs.try_recv() {
                if let Some(choice) = self.take(input) {
                    return Ok(choice);
                }
            }
            self.preview();
            terminal.draw(|frame| ui::render(&self.picker, frame))?;
            if !event::poll(KEY_WAIT)? {
                continue;
            }
            if let Event::Key(pressed) = event::read()?
                && let Some(key) = ui::key_of(pressed)
                && let Some(choice) = self.take(Input::Key(key))
            {
                return Ok(choice);
            }
        }
    }

    /// Hands `input` to the picker, and does what it asks for. What I chose, once the picker closes.
    fn take(&mut self, input: Input) -> Option<Choice> {
        for effect in self.picker.handle(input) {
            match effect {
                Effect::Close(choice) => return Some(choice),
                Effect::Measure(of) => self.following.measure(of),
                Effect::Ask { ticket, request } => {
                    let daemon = Arc::clone(&self.daemon);
                    let sender = self.sender.clone();
                    // It is no task of the picker's: it goes on when the picker closes and this process does not.
                    Handle::current().spawn(async move {
                        let answer = carry_out(&daemon, request).await;
                        // A picker that is gone needs no input.
                        let _ = sender.send(Input::Answered { ticket, answer });
                    });
                }
            }
        }
        None
    }

    /// Asks for the screen of the tmux session that is selected, when what is shown of it is old.
    fn preview(&mut self) {
        let Some(terminal) = self.picker.previewed() else {
            return;
        };
        let is_fresh = self
            .previewed
            .as_ref()
            .is_some_and(|(shown, at)| shown == terminal && at.elapsed() < PREVIEW_INTERVAL);
        if is_fresh {
            return;
        }
        let terminal = terminal.to_owned();
        self.previewed = Some((terminal.clone(), Instant::now()));
        let daemon = Arc::clone(&self.daemon);
        let sender = self.sender.clone();
        Handle::current().spawn(async move {
            if let Some(text) = preview(&daemon, &terminal).await {
                let _ = sender.send(Input::Preview { terminal, text });
            }
        });
    }
}
