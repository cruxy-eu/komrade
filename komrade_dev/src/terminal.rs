//! The terminal of a session of `komrade-dev`, in memory: a prompt that echoes what I type, below a line that says how
//! large the terminal is and whether that counts.
//!
//! `exit` ends it as a session that ended, and `detach` as one that goes on without this follower. Each follower has a
//! prompt of its own.

use std::sync::{Mutex, MutexGuard, PoisonError};

use komrade_control_server::Output;
use komrade_sessions_api::{Sizing, TerminalEnd, TerminalSize, TerminalView};
use komrade_sessions_server::AttachedTerminal;
use tokio::sync::Notify;

const CLEAR: &str = "\x1b[H\x1b[2J";
const PROMPT: &str = "\x1b[32m$\x1b[0m ";

pub struct DevTerminal {
    prompt: Mutex<Prompt>,
    /// Told when there is something to draw, or the end.
    drawn: Notify,
}

impl DevTerminal {
    pub fn of(session: &str, view: TerminalView) -> Self {
        Self {
            prompt: Mutex::new(Prompt::new(session, view)),
            drawn: Notify::new(),
        }
    }

    fn prompt(&self) -> MutexGuard<'_, Prompt> {
        self.prompt.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Prompt)) {
        change(&mut self.prompt());
        self.drawn.notify_one();
    }
}

impl AttachedTerminal for DevTerminal {
    async fn next(&self) -> Output<TerminalEnd> {
        loop {
            if let Some(next) = self.prompt().take() {
                return next;
            }
            self.drawn.notified().await;
        }
    }

    async fn type_bytes(&self, bytes: Vec<u8>) {
        self.change(|prompt| prompt.type_bytes(&bytes));
    }

    async fn resize(&self, size: TerminalSize) {
        self.change(|prompt| {
            prompt.view.size = size;
            prompt.draw();
        });
    }

    async fn set_sizing(&self, sizing: Sizing) {
        self.change(|prompt| {
            prompt.view.sizing = sizing;
            prompt.draw();
        });
    }
}

/// Where the bytes of a key that sends more than one are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Plain,
    /// After an escape.
    Escaped,
    /// In the parameters after `ESC [` or `ESC O`, up to a letter or `~`.
    Sequence,
}

struct Prompt {
    session: String,
    view: TerminalView,
    lines: Vec<String>,
    typed: Vec<u8>,
    key: Key,
    /// What was drawn and not handed out yet.
    out: Vec<u8>,
    end: Option<TerminalEnd>,
}

impl Prompt {
    fn new(session: &str, view: TerminalView) -> Self {
        let mut prompt = Self {
            session: session.to_owned(),
            view,
            lines: vec!["komrade-dev echoes what you type; try `exit` and `detach`".to_owned()],
            typed: Vec::new(),
            key: Key::Plain,
            out: Vec::new(),
            end: None,
        };
        prompt.draw();
        prompt
    }

    fn take(&mut self) -> Option<Output<TerminalEnd>> {
        if self.out.is_empty() {
            return self.end.clone().map(Output::Ended);
        }
        Some(Output::Bytes(std::mem::take(&mut self.out)))
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.end.is_some() {
                return;
            }
            self.type_byte(byte);
        }
    }

    fn type_byte(&mut self, byte: u8) {
        match (self.key, byte) {
            (Key::Escaped, b'[' | b'O') => self.key = Key::Sequence,
            (Key::Escaped, _) | (Key::Sequence, 0x40..=0x7e) => self.key = Key::Plain,
            (Key::Sequence, _) => {}
            (Key::Plain, 0x1b) => self.key = Key::Escaped,
            (Key::Plain, b'\r') => self.enter(),
            (Key::Plain, 0x03) => {
                self.typed.clear();
                self.draw();
            }
            (Key::Plain, 0x7f) => {
                let mut typed = String::from_utf8_lossy(&self.typed).into_owned();
                typed.pop();
                self.typed = typed.into_bytes();
                self.draw();
            }
            (Key::Plain, 0x00..=0x1f) => {}
            (Key::Plain, _) => {
                self.typed.push(byte);
                self.out.push(byte);
            }
        }
    }

    fn enter(&mut self) {
        let typed = String::from_utf8_lossy(&std::mem::take(&mut self.typed)).into_owned();
        match typed.trim() {
            "exit" => self.end = Some(TerminalEnd::SessionEnded),
            "detach" => self.end = Some(TerminalEnd::Detached),
            _ => {}
        }
        self.lines.push(format!("$ {typed}"));
        if !typed.is_empty() {
            self.lines.push(typed);
        }
        self.draw();
    }

    /// Draws the whole screen anew: the line on top, as wide as the terminal, the last lines that fit, and the prompt.
    fn draw(&mut self) {
        let columns = usize::from(self.view.size.columns());
        let rows = usize::from(self.view.size.rows());
        let sizing = match self.view.sizing {
            Sizing::Fits => "fits",
            Sizing::GivesWay => "gives way",
        };
        let top = format!(" {}  {columns}x{rows}  {sizing}", self.session);
        let mut screen = format!("{CLEAR}\x1b[7m{top:<columns$.columns$}\x1b[0m");
        let fitting = rows.saturating_sub(2);
        for line in &self.lines[self.lines.len().saturating_sub(fitting)..] {
            screen.push_str(&format!("\r\n{line:.columns$}"));
        }
        if rows > 1 {
            screen.push_str("\r\n");
            screen.push_str(PROMPT);
        }
        // What was drawn before is cleared by this, so nobody needs it any more.
        self.out = screen.into_bytes();
        self.out.extend_from_slice(&self.typed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(columns: u16, rows: u16, sizing: Sizing) -> TerminalView {
        TerminalView {
            size: TerminalSize::new(columns, rows).unwrap(),
            sizing,
        }
    }

    async fn drawn(terminal: &DevTerminal) -> String {
        match terminal.next().await {
            Output::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
            Output::Ended(end) => panic!("it ended: {end:?}"),
        }
    }

    #[tokio::test]
    async fn it_shows_its_size_echoes_what_is_typed_and_draws_itself_anew_at_another_size() {
        let terminal = DevTerminal::of("a1b2c3d4", view(40, 10, Sizing::GivesWay));

        assert!(
            drawn(&terminal)
                .await
                .contains("a1b2c3d4  40x10  gives way")
        );
        // An arrow and a letter, whose bytes come apart.
        terminal.type_bytes(b"l\x1b[".to_vec()).await;
        terminal.type_bytes(b"As".to_vec()).await;
        assert_eq!(drawn(&terminal).await, "ls");
        terminal.resize(TerminalSize::new(30, 5).unwrap()).await;
        terminal.set_sizing(Sizing::Fits).await;
        let anew = drawn(&terminal).await;

        assert!(anew.contains("a1b2c3d4  30x5  fits"), "{anew:?}");
        assert!(anew.ends_with("ls"), "{anew:?}");
        assert_eq!(anew.matches("\r\n").count(), 2);
    }

    #[tokio::test]
    async fn it_ends_as_i_tell_it_to() {
        for (typed, end) in [
            ("exit\r", TerminalEnd::SessionEnded),
            ("detach\r", TerminalEnd::Detached),
        ] {
            let terminal = DevTerminal::of("a1b2c3d4", view(40, 10, Sizing::Fits));
            terminal.type_bytes(typed.into()).await;

            drawn(&terminal).await;
            assert_eq!(terminal.next().await, Output::Ended(end));
        }
    }
}
