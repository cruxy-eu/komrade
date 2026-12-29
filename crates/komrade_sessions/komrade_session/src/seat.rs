//! Where I sit, as a contract next to [`Terminals`](crate::Terminals): terminals run, whether I look at them or not, and
//! at a seat I look at one of them and type in it.
//!
//! It says what I want and not how a runtime does it, so that each of them can fill it with what it has.

use crate::terminal::TerminalName;

/// The screen and the keyboard that I sit at, which have one terminal at a time.
///
/// Whoever holds one runs at my seat, as a command that I type does, or at none, as a daemon does. A daemon still shows
/// me a terminal: at the seat that I used last, or at the one that a command named.
pub trait Seat: Send + Sync {
    /// Whether this runs in a terminal of this machine.
    fn sits(&self) -> Sits;

    /// The terminal that this runs in, or `None` when it runs in none.
    fn terminal(&self) -> impl Future<Output = Result<Option<TerminalName>, SeatError>> + Send;

    /// What the seat is called that this runs at, for a daemon that is to show something there. `None` when nobody sits
    /// at one, as `MemorySeat` says it: that of tmux names the one that was used last then, and `None` without any.
    fn name(&self) -> impl Future<Output = Result<Option<SeatName>, SeatError>> + Send;

    /// Shows `terminal`, where `how` says.
    fn show(
        &self,
        terminal: &TerminalName,
        how: Show,
    ) -> impl Future<Output = Result<(), SeatError>> + Send;

    /// Shows `to` at every seat that shows `from`, so that ending `from` leaves nobody with nothing. Whoever is
    /// [attached](crate::Terminals::attach) to `from` as a stream sits at none, and stays.
    fn move_all(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> impl Future<Output = Result<(), SeatError>> + Send;

    /// Shows `lines` next to `terminal`, the first one stressed, to everybody who looks at it.
    fn announce(
        &self,
        terminal: &TerminalName,
        lines: &[String],
    ) -> impl Future<Output = Result<(), SeatError>> + Send;

    /// Asks `question` where `terminal` is shown, at the seat that was used last of several, and waits for the answer.
    /// Whoever is [attached](crate::Terminals::attach) to it as a stream, such as a tab of HQ, is asked as well.
    fn ask(
        &self,
        terminal: &TerminalName,
        question: &Question,
    ) -> impl Future<Output = Result<QuestionAnswer, SeatError>> + Send;

    /// Shows `line` above what this draws, in place of the one before, or none.
    fn say_above(&self, line: Option<&str>) -> impl Future<Output = Result<(), SeatError>> + Send;
}

/// Where whoever runs something sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sits {
    /// In a terminal of this machine, so another one is shown in its place.
    InTerminal,
    /// In none, so one is shown right here: [`Show::Here`].
    Outside,
}

/// Where a terminal is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Show {
    /// At the seat that I used last. The call returns at once.
    LastUsed,
    /// At the seat `seat`. The call returns at once.
    At { seat: SeatName },
    /// Right here, for whoever sits [outside](Sits::Outside). The call returns when I leave the terminal.
    Here,
}

/// What the terminal runtime calls a seat, as `/dev/ttys004`.
///
/// Whoever runs at one can ask for it, and the runtime finds the seat by it. It checks nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeatName(String);

impl SeatName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A question that a program asks me, in front of what I look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    /// The program that asks, as a line for a shell. It exits with [`QuestionAnswer::YES`] or [`QuestionAnswer::NO`].
    pub program: String,
    /// How many lines it needs, of [`COLUMNS`](Self::COLUMNS) each.
    pub rows: u16,
}

impl Question {
    /// How wide the program can write.
    pub const COLUMNS: u16 = 74;
}

/// What a question came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionAnswer {
    Yes,
    No,
    /// The terminal is shown nowhere, so nobody saw the question.
    NobodyToAsk,
    /// The program gave no answer: it was never shown, as when another question is, or it was closed.
    NotAnswered,
}

impl QuestionAnswer {
    /// What the program that asks exits with for a yes. No runtime and no shell exits with this one or
    /// [`NO`](Self::NO) by itself.
    pub const YES: u8 = 87;
    /// What it exits with for a no.
    pub const NO: u8 = 88;

    /// The answer of a program that exited with `code`, or that has none.
    pub fn from_exit(code: Option<i32>) -> Self {
        match code.and_then(|code| u8::try_from(code).ok()) {
            Some(Self::YES) => Self::Yes,
            Some(Self::NO) => Self::No,
            _ => Self::NotAnswered,
        }
    }
}

/// Why something was not done at a seat.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeatError {
    /// No terminal has the name that was given.
    #[error("session not found")]
    NotThere,
    /// Whether the terminal is there is not known.
    #[error("the PTY sessions could not be listed: {reason}")]
    NotListed { reason: String },
    /// I sit nowhere, so there is no seat that I used last.
    #[error("no terminal client is there to show it in")]
    NobodyThere,
    #[error("{reason}")]
    Failed { reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exit_codes_of_an_answer_are_one() {
        assert_eq!(QuestionAnswer::from_exit(Some(87)), QuestionAnswer::Yes);
        assert_eq!(QuestionAnswer::from_exit(Some(88)), QuestionAnswer::No);
        // Another question is there, the runtime fails, a wrong argument, no such program, an interrupt.
        for other in [0, 1, 2, 127, 130, 87 + 256] {
            let answer = QuestionAnswer::from_exit(Some(other));
            assert_eq!(answer, QuestionAnswer::NotAnswered, "{other}");
        }
        assert_eq!(QuestionAnswer::from_exit(None), QuestionAnswer::NotAnswered);
    }
}
