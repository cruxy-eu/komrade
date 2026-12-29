//! [`Seat`] in memory, for tests: it says what it is told to, and writes down what it is asked.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::seat::{Question, QuestionAnswer, Seat, SeatError, SeatName, Show, Sits};
use crate::terminal::TerminalName;

/// What [`MemorySeat`] was asked, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeatCall {
    Show(TerminalName, Show),
    MoveAll {
        from: TerminalName,
        to: TerminalName,
    },
    Announce(TerminalName, Vec<String>),
    Ask(TerminalName, Question),
    SayAbove(Option<String>),
}

type Hears = Arc<dyn Fn(&SeatCall) + Send + Sync>;

/// [`Seat`] in memory. Clones are the same seat.
///
/// It knows no terminals, so it shows each that it is told to: whether one runs is for [`Terminals`](crate::Terminals).
#[derive(Clone)]
pub struct MemorySeat {
    terminal: Option<TerminalName>,
    name: Option<SeatName>,
    /// The seats that a terminal can be shown at by name.
    known: Vec<SeatName>,
    answer: QuestionAnswer,
    refuses: Option<SeatError>,
    hears: Option<Hears>,
    calls: Arc<Mutex<Vec<SeatCall>>>,
}

impl MemorySeat {
    /// A seat with no terminal of this machine, as that of a daemon, or of a command in a plain terminal.
    pub fn outside() -> Self {
        Self {
            terminal: None,
            name: None,
            known: Vec::new(),
            answer: QuestionAnswer::NobodyToAsk,
            refuses: None,
            hears: None,
            calls: Arc::default(),
        }
    }

    /// The seat of a command that runs in `terminal`.
    pub fn in_terminal(terminal: impl Into<TerminalName>) -> Self {
        Self {
            terminal: Some(terminal.into()),
            ..Self::outside()
        }
    }

    /// This one is called `name`.
    #[must_use]
    pub fn called(mut self, name: &str) -> Self {
        self.name = Some(SeatName::new(name));
        self.with_seat(name)
    }

    /// There is a seat called `name`.
    #[must_use]
    pub fn with_seat(mut self, name: &str) -> Self {
        self.known.push(SeatName::new(name));
        self
    }

    /// Every question comes to `answer`.
    #[must_use]
    pub fn answering(mut self, answer: QuestionAnswer) -> Self {
        self.answer = answer;
        self
    }

    /// Everything that it is asked to do fails with `error`.
    #[must_use]
    pub fn refusing(mut self, error: SeatError) -> Self {
        self.refuses = Some(error);
        self
    }

    /// `hears` is told each call as it comes, when it can still look at what was done before it.
    #[must_use]
    pub fn telling(mut self, hears: impl Fn(&SeatCall) + Send + Sync + 'static) -> Self {
        self.hears = Some(Arc::new(hears));
        self
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<SeatCall> {
        self.written().clone()
    }

    /// The terminals that were to be shown, each with where.
    pub fn shown(&self) -> Vec<(TerminalName, Show)> {
        let shown = |call| match call {
            SeatCall::Show(terminal, how) => Some((terminal, how)),
            _ => None,
        };
        self.calls().into_iter().filter_map(shown).collect()
    }

    /// The terminals that everybody was to leave, each with the one to go to.
    pub fn moved(&self) -> Vec<(TerminalName, TerminalName)> {
        let moved = |call| match call {
            SeatCall::MoveAll { from, to } => Some((from, to)),
            _ => None,
        };
        self.calls().into_iter().filter_map(moved).collect()
    }

    fn written(&self) -> MutexGuard<'_, Vec<SeatCall>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, call: SeatCall) -> Result<(), SeatError> {
        if let Some(hears) = &self.hears {
            hears(&call);
        }
        self.written().push(call);
        match &self.refuses {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for MemorySeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemorySeat")
            .field("terminal", &self.terminal)
            .field("name", &self.name)
            .field("calls", &self.calls())
            .finish_non_exhaustive()
    }
}

impl Seat for MemorySeat {
    fn sits(&self) -> Sits {
        match self.terminal {
            Some(_) => Sits::InTerminal,
            None => Sits::Outside,
        }
    }

    async fn terminal(&self) -> Result<Option<TerminalName>, SeatError> {
        Ok(self.terminal.clone())
    }

    async fn name(&self) -> Result<Option<SeatName>, SeatError> {
        Ok(self.name.clone())
    }

    async fn show(&self, terminal: &TerminalName, how: Show) -> Result<(), SeatError> {
        self.take(SeatCall::Show(terminal.clone(), how.clone()))?;
        match how {
            Show::At { seat } if !self.known.contains(&seat) => Err(SeatError::Failed {
                reason: format!("there is no seat `{}`", seat.as_str()),
            }),
            Show::At { .. } | Show::LastUsed | Show::Here => Ok(()),
        }
    }

    async fn move_all(&self, from: &TerminalName, to: &TerminalName) -> Result<(), SeatError> {
        self.take(SeatCall::MoveAll {
            from: from.clone(),
            to: to.clone(),
        })
    }

    async fn announce(&self, terminal: &TerminalName, lines: &[String]) -> Result<(), SeatError> {
        self.take(SeatCall::Announce(terminal.clone(), lines.to_vec()))
    }

    async fn ask(
        &self,
        terminal: &TerminalName,
        question: &Question,
    ) -> Result<QuestionAnswer, SeatError> {
        self.take(SeatCall::Ask(terminal.clone(), question.clone()))?;
        Ok(self.answer)
    }

    async fn say_above(&self, line: Option<&str>) -> Result<(), SeatError> {
        self.take(SeatCall::SayAbove(line.map(str::to_owned)))
    }
}
