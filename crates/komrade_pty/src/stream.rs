//! Attaching to a PTY session as a stream of bytes, instead of on the terminal of the caller.

use std::fmt::Debug;

use thiserror::Error;

/// How big a terminal is, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub columns: u16,
    pub rows: u16,
}

/// Whether the size of a stream counts for the size of the session, which the other clients that show it see too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeCounts {
    /// As that of any client: the backend decides between the clients of the session. tmux takes the size of the one
    /// that was used last, unless its option `window-size` says otherwise.
    Always,
    /// Only while every client that the backend has, of any session, is one of this kind. Next to any other one the
    /// session keeps its size, and the stream shows a part of it, or has room to spare.
    ///
    /// This is the flag `ignore-size` of tmux, which gives way to any normal client on the server, and not only to one
    /// that shows the same session: seen on tmux 3.8. So one terminal window that is open anywhere is enough.
    WhenAlone,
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
