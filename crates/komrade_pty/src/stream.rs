//! Attaching to a PTY session as a stream of bytes, instead of on the terminal of the caller.

use std::fmt::Debug;

use thiserror::Error;

/// How big a terminal is, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub columns: u16,
    pub rows: u16,
}

/// Whose size a session takes, of a stream and the other clients that show it: it looks the same in all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sizing {
    /// The session fits the stream, until another client is used. tmux does so while its option `window-size` is
    /// `latest`, as it is by default.
    Fits,
    /// The stream gives way to any normal client of the backend: the session has the size of those that show it, or
    /// keeps the one that it has when none does, and the stream shows a part of it, or has room to spare.
    ///
    /// This is the flag `ignore-size` of tmux, for which a normal client on any session is enough: seen on tmux 3.8.
    /// While there is none, the stream decides after all.
    GivesWay,
}

/// A session that is attached to as a stream: a client of its own, whose screen is bytes.
///
/// Every method takes `&self`, so that one thread reads while another writes. Dropping it detaches the client, and
/// never ends the session.
pub trait PtyStream: Debug + Send + Sync {
    /// Waits for what comes next. The bytes are those that a terminal draws, in chunks that end anywhere.
    ///
    /// Nothing is read ahead: while nobody asks, the bytes wait in the PTY, and then the backend holds back.
    /// Once it ended, it says so again each time.
    fn next(&self) -> Streamed;

    /// Types `bytes`, as a terminal sends them. Waits while the session does not take them.
    fn write(&self, bytes: &[u8]) -> Result<(), WriteStreamError>;

    /// Gives the client another size. Does nothing once it ended.
    fn resize(&self, size: PtySize) -> Result<(), ResizeStreamError>;

    /// Changes whether its size counts, from now on. [`Sizing::Fits`] takes effect also when another client was used
    /// since, and saying it again takes the size back from one. Does nothing once it ended.
    fn set_sizing(&self, sizing: Sizing) -> Result<(), SetSizingError>;

    /// Detaches the client. Waits for nothing: [`next`](Self::next) hands out what is left, and then says that it ended.
    fn detach(&self);
}

/// What a stream hands out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Streamed {
    Bytes(Vec<u8>),
    Ended(StreamEnd),
}

/// Why a stream ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEnd {
    /// The session is there no more.
    SessionEnded,
    /// The client shows the session no more, and the session goes on: it was detached, from here or from inside the
    /// session, or it was sent to another session, which a stream does not follow.
    Detached,
    /// The client failed, and the session goes on.
    Failed { reason: String },
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    #[error("no stream of it could be opened: {reason}")]
    NotOpened { reason: String },
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum WriteStreamError {
    #[error("the stream ended")]
    Ended,
    #[error("nothing could be typed in it: {reason}")]
    NotWritten { reason: String },
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ResizeStreamError {
    #[error("the stream could not be resized: {reason}")]
    NotResized { reason: String },
}

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum SetSizingError {
    #[error("whether the size of the stream counts could not be changed: {reason}")]
    NotSet { reason: String },
}
