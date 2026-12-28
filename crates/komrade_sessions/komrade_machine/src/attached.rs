//! A terminal that is attached to as a stream, for async code: [`AttachedPty`] over a stream of the PTY backend.

use std::io;
use std::sync::{Arc, OnceLock};
use std::thread;

use komrade_pty::{PtySize, PtyStream, StreamEnd, Streamed};
use komrade_session::{
    AttachEnd, AttachedTerminal, FromTerminal, ResizeTerminalError, SetSizingError, Sizing,
    TerminalSize, TypeBytesError,
};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::{Mutex, oneshot};

/// How many chunks wait between a thread and the async code. A thread that has more waits itself, so that a reader who
/// is slow holds the terminal back, and one who types does not run ahead of it.
const WAITING: usize = 1;

/// What the thread that types does, in the order in which it was asked.
#[derive(Debug)]
enum Typed {
    Bytes(Vec<u8>),
    Sizing(Sizing, oneshot::Sender<Result<(), SetSizingError>>),
}

/// A stream of the PTY backend, which waits on two threads of its own: one reads it, the other types in it.
#[derive(Debug)]
pub struct AttachedPty {
    /// Goes first when this is dropped: the thread that reads still holds it then, sees it end, and waits for that.
    stream: Arc<dyn PtyStream>,
    read: Mutex<Receiver<Streamed>>,
    typed: Sender<Typed>,
    ended: OnceLock<AttachEnd>,
}

impl AttachedPty {
    pub(crate) fn over(stream: impl PtyStream + 'static) -> io::Result<Self> {
        let stream: Arc<dyn PtyStream> = Arc::new(stream);
        let (reads, read) = channel(WAITING);
        let (typed, to_type) = channel(WAITING);
        let attached = Self {
            stream: Arc::clone(&stream),
            read: Mutex::new(read),
            typed,
            ended: OnceLock::new(),
        };
        let reader = Arc::clone(&stream);
        thread::Builder::new()
            .name("terminal-read".to_owned())
            .spawn(move || hand_out(&*reader, &reads))?;
        thread::Builder::new()
            .name("terminal-type".to_owned())
            .spawn(move || type_all(&*stream, to_type))?;
        Ok(attached)
    }
}

fn hand_out(stream: &dyn PtyStream, reads: &Sender<Streamed>) {
    loop {
        let next = stream.next();
        let is_end = matches!(next, Streamed::Ended(_));
        if reads.blocking_send(next).is_err() || is_end {
            return;
        }
    }
}

fn type_all(stream: &dyn PtyStream, mut to_type: Receiver<Typed>) {
    while let Some(typed) = to_type.blocking_recv() {
        let bytes = match typed {
            Typed::Bytes(bytes) => bytes,
            Typed::Sizing(sizing, set) => {
                let is_set = stream.set_sizing(pty_sizing(sizing));
                // Whoever asked may have given up.
                let _ = set.send(is_set.map_err(|error| SetSizingError {
                    reason: error.to_string(),
                }));
                continue;
            }
        };
        if let Err(error) = stream.write(&bytes) {
            tracing::debug!(%error, "nothing more is typed in an attached terminal");
            return;
        }
    }
}

impl AttachedTerminal for AttachedPty {
    async fn next(&self) -> FromTerminal {
        let mut read = self.read.lock().await;
        if let Some(end) = self.ended.get() {
            return FromTerminal::Ended(end.clone());
        }
        let end = match read.recv().await {
            Some(Streamed::Bytes(bytes)) => return FromTerminal::Bytes(bytes),
            Some(Streamed::Ended(end)) => attach_end(end),
            None => AttachEnd::Failed {
                reason: "nobody reads it any more".to_owned(),
            },
        };
        FromTerminal::Ended(self.ended.get_or_init(|| end).clone())
    }

    async fn type_bytes(&self, bytes: Vec<u8>) -> Result<(), TypeBytesError> {
        if self.ended.get().is_some() {
            return Err(TypeBytesError);
        }
        let typed = self.typed.send(Typed::Bytes(bytes)).await;
        typed.map_err(|_| TypeBytesError)
    }

    async fn set_sizing(&self, sizing: Sizing) -> Result<(), SetSizingError> {
        let (set, is_set) = oneshot::channel();
        if self.typed.send(Typed::Sizing(sizing, set)).await.is_err() {
            // The thread stops typing when the stream ended.
            return Ok(());
        }
        is_set.await.unwrap_or(Ok(()))
    }

    async fn resize(&self, size: TerminalSize) -> Result<(), ResizeTerminalError> {
        let resized = self.stream.resize(pty_size(size));
        resized.map_err(|error| ResizeTerminalError {
            reason: error.to_string(),
        })
    }
}

impl Drop for AttachedPty {
    fn drop(&mut self) {
        self.stream.detach();
    }
}

pub(crate) fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        columns: size.columns,
        rows: size.rows,
    }
}

pub(crate) fn pty_sizing(sizing: Sizing) -> komrade_pty::Sizing {
    match sizing {
        Sizing::Fits => komrade_pty::Sizing::Fits,
        Sizing::GivesWay => komrade_pty::Sizing::GivesWay,
    }
}

fn attach_end(end: StreamEnd) -> AttachEnd {
    match end {
        StreamEnd::SessionEnded => AttachEnd::TerminalEnded,
        StreamEnd::Detached => AttachEnd::Detached,
        StreamEnd::Failed { reason } => AttachEnd::Failed { reason },
    }
}
