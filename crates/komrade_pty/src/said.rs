//! What a command says, within the time that it has for that: one that waits for a disk that hangs says nothing.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

/// How often it is looked whether a command that said everything is gone.
const LOOKED_AT_EVERY: Duration = Duration::from_millis(1);

/// How long a command that was killed has until it is gone. That takes no time, unless it waits in the kernel for a disk
/// that hangs: then it goes only once the disk answers.
const GONE_WITHIN: Duration = Duration::from_millis(100);

/// The commands that were killed and are not gone.
static NOT_GONE: NotGone = NotGone(Mutex::new(Vec::new()));

/// Commands that were killed and are not gone yet. Nobody waits for them, and none has a thread: whoever runs the next
/// command looks whether they went, so that they do not stay listed as processes that ended.
struct NotGone(Mutex<Vec<Child>>);

impl NotGone {
    /// Lets go of those that are gone.
    fn look(&self) {
        let mut children = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        children.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }

    /// Waits a moment for `child`, which was killed, and keeps it when it is not gone by then.
    fn see_off(&self, mut child: Child) {
        let gives_up_at = Instant::now() + GONE_WITHIN;
        while let Ok(None) = child.try_wait() {
            if Instant::now() >= gives_up_at {
                let mut children = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                children.push(child);
                return;
            }
            std::thread::sleep(LOOKED_AT_EVERY);
        }
    }
}

/// Why it is not known what a command says.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SaidError {
    /// It was killed, and may have done its work all the same. One that waits for a disk that hangs is gone only later.
    #[error("it did not end within {} seconds", within.as_secs_f32())]
    Late { within: Duration },
    #[error("what it said could not be read: {reason}")]
    NotRead { reason: String },
}

fn not_read(error: std::io::Error) -> SaidError {
    SaidError::NotRead {
        reason: error.to_string(),
    }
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

/// `child`, which ended, with what it said on its output and on its errors. It is ended when that takes longer than
/// `within`.
///
/// # Errors
///
/// [`SaidError`] when not everything it said is known. What came until then is let go, so that nobody takes a part for
/// the whole.
pub fn said_by(mut child: Child, within: Duration) -> Result<(Child, [Vec<u8>; 2]), SaidError> {
    NOT_GONE.look();
    match said(&mut child, within) {
        Ok(said) => Ok((child, said)),
        Err(error) => {
            // It alone, and not its group: a server that it started may be in there.
            let killed = child.kill().map_err(not_read);
            NOT_GONE.see_off(child);
            killed.and(Err(error))
        }
    }
}

/// Why it is not known what a command lists.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{program}`: {reason}")]
pub struct ListedError {
    program: String,
    reason: String,
}

/// What `command` lists on its output, once it ended well within `within`.
///
/// # Errors
///
/// [`ListedError`] also when it listed something and then failed: a part is not taken for the whole.
pub fn listed_by(command: Command, within: Duration) -> Result<String, ListedError> {
    let program = command.get_program().to_string_lossy().into_owned();
    listed(command, within).map_err(|reason| ListedError { program, reason })
}

fn listed(mut command: Command, within: Duration) -> Result<String, String> {
    let child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let child = child.map_err(|error| error.to_string())?;
    let (mut child, [listed, _]) = said_by(child, within).map_err(|error| error.to_string())?;
    // It ended, so this waits for nothing.
    let ended = child.wait().map_err(|error| error.to_string())?;
    if !ended.success() {
        return Err(ended.to_string());
    }
    Ok(String::from_utf8_lossy(&listed).into_owned())
}

fn said(child: &mut Child, within: Duration) -> Result<[Vec<u8>; 2], SaidError> {
    let gives_up_at = Instant::now() + within;
    let left = || match gives_up_at.saturating_duration_since(Instant::now()) {
        Duration::ZERO => Err(SaidError::Late { within }),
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
        let ready = ready(&open, left()?).map_err(not_read)?;
        for pipe in open
            .iter_mut()
            .zip(ready)
            .filter_map(|(it, is_ready)| is_ready.then_some(it))
        {
            pipe.read_some().map_err(not_read)?;
        }
    }
    while child.try_wait().map_err(not_read)?.is_none() {
        std::thread::sleep(left()?.min(LOOKED_AT_EVERY));
    }
    Ok(pipes.map(|it| it.said))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_that_is_not_gone_holds_nobody_up_and_is_let_go_of_once_it_is() {
        let not_gone = NotGone(Mutex::new(Vec::new()));
        let still_there = || not_gone.0.lock().unwrap().len();
        // Nothing killed it, so it stays as one that waits in the kernel does.
        let stays = Command::new("sleep").arg("60").spawn().unwrap();
        let began = Instant::now();

        not_gone.see_off(stays);

        assert!(began.elapsed() < Duration::from_secs(30));
        assert_eq!(still_there(), 1);
        not_gone.look();
        assert_eq!(still_there(), 1, "it still runs");
        not_gone.0.lock().unwrap()[0].kill().unwrap();
        let gives_up_at = Instant::now() + Duration::from_secs(30);
        while still_there() > 0 {
            assert!(Instant::now() < gives_up_at, "it was killed");
            std::thread::sleep(LOOKED_AT_EVERY);
            not_gone.look();
        }
    }

    #[test]
    fn a_list_that_does_not_come_in_time_or_whole_is_not_known_also_when_some_of_it_came() {
        let listed = |script: &str| {
            let mut sh = Command::new("sh");
            sh.args(["-c", script]);
            listed_by(sh, Duration::from_millis(300)).map_err(|error| error.to_string())
        };
        let late = "`sh`: it did not end within 0.3 seconds".to_owned();
        assert_eq!(listed("echo 40 1; exec sleep 3"), Err(late));
        let failed = "`sh`: exit status: 1".to_owned();
        assert_eq!(listed("echo 40 1; exit 1"), Err(failed));
        let nowhere = listed_by(Command::new("/no/such/ps"), Duration::from_secs(1));
        assert!(nowhere.is_err());
    }

    #[test]
    fn a_command_that_is_killed_in_time_is_not_kept() {
        let not_gone = NotGone(Mutex::new(Vec::new()));
        let mut ends = Command::new("sleep").arg("60").spawn().unwrap();
        ends.kill().unwrap();
        ends.wait().unwrap();

        not_gone.see_off(ends);

        assert_eq!(not_gone.0.lock().unwrap().len(), 0);
    }
}
