//! What the commands share that print what a daemon says as it says it: `komrade radio listen` and
//! `komrade journal --follow`.

use std::io;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use clap::ValueEnum;
use komrade_control_client::{StreamError, SubjectStreamError};

use crate::error::CmdError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TextOrJson {
    Text,
    /// What the daemon says, as JSON
    Json,
}

/// Why nothing is printed any more.
#[derive(Debug)]
pub enum Stopped {
    /// Whatever read the lines is gone, as `head` is after its last one.
    NobodyReads,
    Failed(CmdError),
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::BrokenPipe => Self::NobodyReads,
            _ => Self::Failed(CmdError::failed(format!(
                "Nothing more can be printed: {error}"
            ))),
        }
    }
}

/// Why a daemon is not heard now, when it may be back later.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Lost {
    #[error("the daemon does not answer")]
    NoAnswer,
    #[error("the daemon stopped")]
    Stopped,
    #[error("the daemon ended the stream: {reason}")]
    Closed { reason: String },
}

impl Lost {
    /// `None` when following it again would end in the same way.
    pub fn of_stream(error: &StreamError) -> Option<Self> {
        match error {
            StreamError::Unreachable | StreamError::Unanswered => Some(Self::NoAnswer),
            StreamError::Stopped => Some(Self::Stopped),
            StreamError::Closed { reason } => Some(Self::Closed {
                reason: reason.clone(),
            }),
            StreamError::NotServed { .. }
            | StreamError::NotProven
            | StreamError::NotAllowed
            | StreamError::Unreadable => None,
        }
    }

    /// The same of the stream of a subject.
    pub fn of_subject(error: &SubjectStreamError) -> Option<Self> {
        match error {
            SubjectStreamError::Unreachable => Some(Self::NoAnswer),
            SubjectStreamError::Stopped => Some(Self::Stopped),
            SubjectStreamError::Closed { reason } => Some(Self::Closed {
                reason: reason.clone(),
            }),
            SubjectStreamError::NotServed { .. }
            | SubjectStreamError::NotProven
            | SubjectStreamError::NotAllowed
            | SubjectStreamError::NotKnown
            | SubjectStreamError::Unreadable => None,
        }
    }
}

/// How long a daemon that went away is left alone before each try: ever longer, until it is heard.
pub struct Pauses(ExponentialBackoff);

impl Pauses {
    const LONGEST: Duration = Duration::from_secs(5);
    const SHORTEST: Duration = Duration::from_millis(250);

    pub fn new() -> Self {
        let pauses = ExponentialBuilder::default()
            .with_min_delay(Self::SHORTEST)
            .with_max_delay(Self::LONGEST)
            .without_max_times();
        Self(pauses.build())
    }

    /// The daemon was heard: the next pause is the shortest again.
    pub fn begin_again(&mut self) {
        *self = Self::new();
    }

    pub async fn pause(&mut self) {
        tokio::time::sleep(self.0.next().unwrap_or(Self::LONGEST)).await;
    }
}
