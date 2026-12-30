//! What the commands share that print what a daemon says as it says it: `komrade radio listen` and
//! `komrade journal --follow`.

use std::future;
use std::io;
use std::os::fd::AsFd;
use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use clap::ValueEnum;
use komrade_control_client::{StreamError, SubjectStreamError};
use tokio::io::Interest;
use tokio::net::unix::pipe::Sender;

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

/// Prints with `print` until that stops, or until whatever reads `to` is gone, also while there is nothing to print.
pub async fn while_read(to: impl AsFd, print: impl Future<Output = Stopped>) -> Stopped {
    tokio::select! {
        stopped = print => stopped,
        () = reader_gone(to) => Stopped::NobodyReads,
    }
}

/// Waits until the other end of `to` is closed. That is never where nothing can say so, as of a file.
async fn reader_gone(to: impl AsFd) {
    let to = to.as_fd().try_clone_to_owned();
    // Unchecked, because the checked one has the pipe never block, and that also for whoever shares it.
    let Ok(to) = to.and_then(Sender::from_owned_fd_unchecked) else {
        return future::pending().await;
    };
    loop {
        match to.ready(Interest::WRITABLE).await {
            Ok(ready) if ready.is_write_closed() => return,
            Ok(_) => {}
            Err(_) => return future::pending().await,
        }
        // That it can be written to is no news until it changes.
        let _ = to.try_io(|| Err::<(), _>(io::ErrorKind::WouldBlock.into()));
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
            | StreamError::TooLarge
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
            | SubjectStreamError::TooLarge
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

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};

    use super::*;

    /// Something that prints nothing for now.
    async fn is_still_printing(to: impl AsFd) -> bool {
        let printing = while_read(to, future::pending());
        let stopped = tokio::time::timeout(Duration::from_millis(50), printing).await;
        stopped.is_err()
    }

    #[tokio::test]
    async fn it_stops_once_its_reader_is_gone_and_not_while_it_reads() {
        let (mut reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"one line").unwrap();
        assert!(is_still_printing(writer.try_clone().unwrap()).await);
        reader.read_exact(&mut [0; 8]).unwrap();
        assert!(is_still_printing(writer.try_clone().unwrap()).await);

        let printing = tokio::spawn(while_read(writer, future::pending()));
        tokio::task::yield_now().await;
        drop(reader);

        let stopped = tokio::time::timeout(Duration::from_secs(10), printing).await;
        assert!(matches!(stopped, Ok(Ok(Stopped::NobodyReads))));
    }

    #[tokio::test]
    async fn a_file_has_no_reader_that_goes() {
        assert!(is_still_printing(File::create("/dev/null").unwrap()).await);
        let file = tempfile::tempfile().unwrap();
        assert!(is_still_printing(file).await);
    }

    #[tokio::test]
    async fn what_ends_the_printing_is_said() {
        let (_reader, writer) = io::pipe().unwrap();
        let failed = async { Stopped::Failed(CmdError::failed("Listening ended.")) };
        let stopped = while_read(writer, failed).await;
        assert!(matches!(stopped, Stopped::Failed(_)));
    }
}
