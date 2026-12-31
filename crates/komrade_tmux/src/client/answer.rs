//! What a tmux command says, within the time that it has for that.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::process::Child;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

use super::CmdProcess;
use crate::TmuxError;

/// How often it is looked whether a command that said everything is gone.
const LOOKED_AT_EVERY: Duration = Duration::from_millis(1);

/// Whom a command waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsFor {
    /// It is given up when tmux does not answer in time.
    Tmux,
    /// So is this one, but the server that it may start reads my configuration first.
    TmuxThatStarts,
    /// I answer when I like.
    Me,
}

/// One of the two on which a command says something.
struct Pipe {
    /// None once it is closed.
    from: Option<File>,
    said: Vec<u8>,
}

impl Pipe {
    fn of(from: Option<OwnedFd>) -> Self {
        Self {
            from: from.map(File::from),
            said: Vec::new(),
        }
    }

    /// Reads what is there, once it is ready.
    fn read_some(&mut self) -> std::io::Result<()> {
        let Some(from) = &mut self.from else {
            return Ok(());
        };
        let mut chunk = [0; 16 * 1024];
        match from.read(&mut chunk) {
            Ok(0) => self.from = None,
            Ok(read) => self.said.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }
}

/// Which of `pipes` have something to read, or closed, after `within` at the latest.
fn ready(pipes: &[&mut Pipe], within: Duration) -> std::io::Result<Vec<bool>> {
    let within = Timespec::try_from(within).map_err(std::io::Error::other)?;
    let open = pipes.iter().filter_map(|it| it.from.as_ref());
    let mut open: Vec<_> = open.map(|it| PollFd::new(it, PollFlags::IN)).collect();
    match poll(&mut open, Some(&within)) {
        Ok(_) => Ok(open.iter().map(|it| !it.revents().is_empty()).collect()),
        Err(Errno::INTR) => Ok(vec![false; open.len()]),
        Err(error) => Err(error.into()),
    }
}

/// Reads all that `child` says, and waits for its end. It is ended when that takes longer than `within`.
pub(super) fn answered(child: Child, within: Duration) -> Result<CmdProcess, TmuxError> {
    let (child, [stdout, stderr]) = said_by(child, within)?;
    Ok(CmdProcess {
        stdout: Box::new(std::io::Cursor::new(stdout)),
        stderr: Box::new(std::io::Cursor::new(stderr)),
        child: Some(child),
    })
}

/// `child`, which ended, with what it said on its output and on its errors, for [`answered`] and for a command that is
/// not tmux.
pub(crate) fn said_by(
    mut child: Child,
    within: Duration,
) -> Result<(Child, [Vec<u8>; 2]), TmuxError> {
    match said(&mut child, within) {
        Ok(said) => Ok((child, said)),
        Err(error) => {
            // The client alone, and not its group: a server that it started may be in there.
            child.kill()?;
            child.wait()?;
            Err(error)
        }
    }
}

fn said(child: &mut Child, within: Duration) -> Result<[Vec<u8>; 2], TmuxError> {
    let gives_up_at = Instant::now() + within;
    let left = || match gives_up_at.saturating_duration_since(Instant::now()) {
        Duration::ZERO => Err(TmuxError::NoAnswer { within }),
        left => Ok(left),
    };
    let mut pipes = [
        Pipe::of(child.stdout.take().map(OwnedFd::from)),
        Pipe::of(child.stderr.take().map(OwnedFd::from)),
    ];
    loop {
        let open = pipes.iter_mut().filter(|it| it.from.is_some());
        let mut open: Vec<_> = open.collect();
        if open.is_empty() {
            break;
        }
        let ready = ready(&open, left()?)?;
        for pipe in open
            .iter_mut()
            .zip(ready)
            .filter_map(|(it, is_ready)| is_ready.then_some(it))
        {
            pipe.read_some()?;
        }
    }
    while child.try_wait()?.is_none() {
        std::thread::sleep(left()?.min(LOOKED_AT_EVERY));
    }
    Ok(pipes.map(|it| it.said))
}
