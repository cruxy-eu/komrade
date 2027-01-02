//! A session as a stream of bytes: a tmux client in a PTY of its own.

use std::fmt;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use backon::{BlockingRetryable, ConstantBuilder};
use komrade_pty::{
    PtySize, PtyStream, ResizeStreamError, SetSizingError, Sizing, StreamEnd, StreamError,
    Streamed, WriteStreamError,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open};
use rustix::io::Errno;
use rustix::process::{Pid, Signal, kill_process_group};
use rustix::pty::{grantpt, ptsname, unlockpt};
use rustix::termios::{OptionalActions, OutputModes, Winsize, tcgetattr, tcsetattr, tcsetwinsize};

use crate::client::{Backend, Client, Execute, FollowSession, Operations, whole_line};
use crate::{Context, TmuxError};

use super::clients::{self, Draws};

/// The terminal that tmux draws for. Its description is on every machine, and says what terminal emulators have.
/// A daemon that the system starts has no `TERM` of its own.
const TERM: &str = "xterm-256color";

/// How much is read at once, at most.
const CHUNK: usize = 16 * 1024;

/// How often it is looked, while something is drawn or tmux does not say, whether the client still shows its session.
const LOOKED_AT_EVERY: Duration = Duration::from_millis(500);

/// How long something typed waits for room in the PTY, before it is looked whether the stream ended.
const ROOM_WITHIN: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 100_000_000,
};

/// Starts tmux as a child of its own, whose standing in between is all that it does. `detach-client -P` and
/// `attach-session -x` have the client send a `SIGHUP` to its parent, to close the terminal window it is in. That would
/// be the daemon, which would stop.
const BETWEEN: &str = r#"trap "" HUP; "$@"; exit $?"#;

/// What a terminal sends when it gets the focus. tmux takes the client for the one that was used last, and shows the
/// report to no program that did not ask for it. In tmux 3.6 it cancels a prefix key that waits for the next one.
const FOCUS_IN: &[u8] = b"\x1b[I";

/// What it sends when it loses the focus. The client does not become the one that was used last by it.
const FOCUS_OUT: &[u8] = b"\x1b[O";

/// A tmux client that shows one session, and draws in a PTY of its own.
pub struct TmuxStream<C: Context + 'static> {
    client: Arc<StreamClient<C>>,
}

struct StreamClient<C: Context> {
    /// The ID of the session it shows, as `$3`.
    session: String,
    /// Our side of the PTY. Reading and writing it never waits.
    pty: File,
    /// The other side of it, open for as long as this is there: macOS throws away what nobody read yet, soon after the
    /// last one closes. So the PTY never says that the client is gone, and `says` does.
    _terminal: OwnedFd,
    /// The name of the other side, by which tmux names the client: `/dev/ttys004`.
    tty: String,
    /// What the client says of itself. It closes when the client and the process between us are gone.
    says: ChildStderr,
    said: Mutex<Vec<u8>>,
    /// Held while something is typed, so that nothing else comes in the middle of it.
    types: Mutex<()>,
    /// Whether anything was read, which is drawn only by a client that is attached.
    has_drawn: AtomicBool,
    /// The process between us and the client, which leads the process group of both, until it was waited for.
    child: Mutex<Option<Child>>,
    /// Whether it was told to go from here.
    is_let_go: AtomicBool,
    ended: OnceLock<StreamEnd>,
    /// Told when something was drawn.
    drawn: SyncSender<()>,
    ctx: Arc<C>,
}

impl<C: Context + 'static> TmuxStream<C> {
    /// Attaches to the session at `target`.
    pub(super) fn open(
        target: &str,
        size: PtySize,
        sizing: Sizing,
        ctx: &Arc<C>,
    ) -> Result<Self, StreamError> {
        let tmux = Client::with_backend(ctx.backend());
        if let Err(error) = clients::strike_gone(&tmux) {
            tracing::debug!(%error, "could not strike the streams that are gone");
        }
        let session = whole_line("the session", "#{session_id}", |format| {
            tmux.display_message(format).target(target).execute()
        })
        .map_err(not_opened)?;
        if session.is_empty() {
            return Err(not_opened("tmux does not know the session any more"));
        }
        let follow = FollowSession::new(&format!("{session}:"), clients::STREAMS);
        let follow = match sizing {
            Sizing::Fits => follow,
            Sizing::GivesWay => follow.ignore_size(),
        };
        let Started {
            ours,
            terminal,
            tty,
            child,
            says,
        } = start_in_pty(ctx.backend().command(&follow), size).map_err(not_opened)?;
        let (drawn, was_drawn) = sync_channel(1);
        let client = Arc::new(StreamClient {
            session,
            pty: File::from(ours),
            _terminal: terminal,
            tty,
            says,
            said: Mutex::default(),
            types: Mutex::default(),
            has_drawn: AtomicBool::new(false),
            child: Mutex::new(Some(child)),
            is_let_go: AtomicBool::new(false),
            ended: OnceLock::new(),
            drawn,
            ctx: Arc::clone(ctx),
        });
        let stream = Self { client };
        if sizing == Sizing::GivesWay {
            // tmux takes a client that attaches for one that has the focus. This waits in the PTY until it is.
            let told = stream.client.write(FOCUS_OUT);
            told.map_err(not_opened)?;
        }
        let watched = Arc::downgrade(&stream.client);
        std::thread::Builder::new()
            .name("tmux-stream-watch".to_owned())
            .spawn(move || let_go_when_elsewhere(&watched, &was_drawn))
            .map_err(not_opened)?;
        Ok(stream)
    }
}

fn not_opened(error: impl fmt::Display) -> StreamError {
    StreamError::NotOpened {
        reason: error.to_string(),
    }
}

/// A client in a PTY.
struct Started {
    ours: OwnedFd,
    terminal: OwnedFd,
    tty: String,
    child: Child,
    says: ChildStderr,
}

/// Starts `client` in a new PTY of `size`.
///
/// The PTY is not made the controlling terminal of the client, which takes `unsafe` code. All that is lost is that the
/// system tells the client of a new size, so [`StreamClient::resize`] does.
fn start_in_pty(client: Command, size: PtySize) -> io::Result<Started> {
    // No process that is started meanwhile may hold either side: the client sees that we are gone when ours closes.
    // `openpt` takes no `CLOEXEC` on macOS, and opens this file.
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    let ours = open("/dev/ptmx", flags, Mode::empty())?;
    grantpt(&ours)?;
    unlockpt(&ours)?;
    let tty = ptsname(&ours, Vec::new())?;
    let tty = tty.into_string().map_err(io::Error::other)?;
    let terminal = open(tty.as_str(), flags, Mode::empty())?;
    fcntl_setfl(&ours, fcntl_getfl(&ours)? | OFlags::NONBLOCK)?;
    tcsetwinsize(&ours, winsize(size))?;
    // Until tmux reads it, what is typed waits as it is: it is not shown, and `C-c` stops nothing.
    let mut modes = tcgetattr(&terminal)?;
    modes.make_raw();
    modes.output_modes |= OutputModes::OPOST;
    tcsetattr(&terminal, OptionalActions::Now, &modes)?;

    let mut between = Command::new("/bin/sh");
    between.args(["-c", BETWEEN, "komrade-stream"]);
    between.arg(client.get_program()).args(client.get_args());
    for (name, value) in client.get_envs() {
        match value {
            Some(value) => between.env(name, value),
            None => between.env_remove(name),
        };
    }
    between
        .env("TERM", TERM)
        // tmux refuses to attach inside itself, which a daemon that I started in a pane seems to be.
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .stdin(Stdio::from(terminal.try_clone()?))
        .stdout(Stdio::from(terminal.try_clone()?))
        .stderr(Stdio::piped())
        // `C-c` in the terminal of the daemon is not for the client.
        .process_group(0);
    let mut child = between.spawn()?;
    let says = child.stderr.take();
    Ok(Started {
        ours,
        terminal,
        tty,
        child,
        says: says.ok_or_else(|| io::Error::other("its tmux client has no standard error"))?,
    })
}

fn winsize(size: PtySize) -> Winsize {
    Winsize {
        ws_row: size.rows,
        ws_col: size.columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// Lets the client go once it does not show its own session any more: it shows another one, or none.
///
/// A key of the user may switch it, a script may, and tmux itself does when the session ends and the option
/// `detach-on-destroy` is off. What is typed would then go to that other session. `C-b C-z` suspends the client, and a
/// lock takes its terminal: here nobody can bring it back. tmux draws something each time, so the client is only looked
/// at after that, and by then it was attached. A look that fails is taken again without waiting for more: a client that
/// is suspended draws nothing any more.
fn let_go_when_elsewhere<C: Context>(client: &Weak<StreamClient<C>>, was_drawn: &Receiver<()>) {
    while was_drawn.recv().is_ok() {
        // The stream may be dropped between two looks, so none of them keeps the client.
        let looked = (|| match client.upgrade() {
            Some(client) if !client.is_over() => client.let_go_if_elsewhere(),
            _ => Ok(Watched::Over),
        })
        .retry(
            ConstantBuilder::default()
                .with_delay(LOOKED_AT_EVERY)
                .without_max_times(),
        )
        .notify(|error, _| tracing::debug!(%error, "could not look at a tmux client"))
        .call();
        if !matches!(looked, Ok(Watched::Shows)) {
            return;
        }
        std::thread::sleep(LOOKED_AT_EVERY);
    }
}

/// What a look at the client of a stream came to.
enum Watched {
    /// It shows its session.
    Shows,
    /// The stream ended, or was let go.
    Over,
}

impl<C: Context> StreamClient<C> {
    fn tmux(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }

    fn child(&self) -> MutexGuard<'_, Option<Child>> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether tmux lists the client with another session, or not at all, as one that is suspended.
    ///
    /// It marks itself as it is attached, and that mark is empty when tmux had no time for it. So it is marked here when it
    /// has none: it would count as a terminal window of mine.
    fn is_elsewhere(&self) -> Result<bool, TmuxError> {
        let clients = clients::all(&self.tmux())?;
        let here = clients
            .iter()
            .find(|client| client.name == self.tty && client.session == self.session);
        let Some(client) = here else {
            return Ok(true);
        };
        match client.draws {
            Draws::Stream => {}
            Draws::Window => clients::mark(&self.tmux(), client.process)?,
        }
        Ok(false)
    }

    fn let_go_if_elsewhere(&self) -> Result<Watched, TmuxError> {
        if !self.is_elsewhere()? {
            return Ok(Watched::Shows);
        }
        self.let_go();
        Ok(Watched::Over)
    }

    fn let_go(&self) {
        self.is_let_go.store(true, Ordering::Relaxed);
        if let Some(child) = self.child().as_mut()
            && let Err(error) = kill_process_group(Pid::from_child(child), Signal::KILL)
        {
            tracing::debug!(%error, "could not stop a tmux client");
        }
    }

    fn next(&self) -> Streamed {
        if let Some(end) = self.ended.get() {
            return Streamed::Ended(end.clone());
        }
        let mut chunk = vec![0; CHUNK];
        let mut is_gone = false;
        loop {
            match (&self.pty).read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    chunk.truncate(read);
                    self.has_drawn.store(true, Ordering::Relaxed);
                    // When it was told already and did not look yet, that is enough.
                    let _ = self.drawn.try_send(());
                    return Streamed::Bytes(chunk);
                }
                // Everything that it drew was read.
                Err(error) if error.kind() == ErrorKind::WouldBlock && is_gone => break,
                Err(error) if error.kind() == ErrorKind::WouldBlock => match self.wait() {
                    Ok(gone) => is_gone = gone,
                    Err(error) => {
                        tracing::debug!(%error, "could not wait for a tmux client");
                        self.let_go();
                        break;
                    }
                },
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => {
                    tracing::debug!(%error, "could not read a tmux client");
                    self.let_go();
                    break;
                }
            }
        }
        Streamed::Ended(self.ended.get_or_init(|| self.end()).clone())
    }

    /// Waits until the client draws or says something, or is gone, and returns whether it is.
    fn wait(&self) -> io::Result<bool> {
        let mut both = [
            PollFd::new(&self.pty, PollFlags::IN),
            PollFd::new(&self.says, PollFlags::IN),
        ];
        match poll(&mut both, None) {
            Ok(_) => {}
            Err(Errno::INTR) => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        if both[1].revents().is_empty() {
            return Ok(false);
        }
        let mut said = [0; 1024];
        let read = rustix::io::read(&self.says, &mut said)?;
        self.said().extend(&said[..read]);
        Ok(read == 0)
    }

    fn said(&self) -> MutexGuard<'_, Vec<u8>> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for the client, which is gone, and works out why it ended.
    fn end(&self) -> StreamEnd {
        let child = self.child().take();
        let exited = child.map(|mut child| child.wait());
        let tmux = self.tmux();
        if let Err(error) = clients::strike_gone(&tmux) {
            tracing::debug!(%error, "could not strike a stream that ended");
        }
        let is_there = tmux.has_session(&format!("{}:", self.session)).execute();
        if matches!(is_there, Ok(false)) {
            return StreamEnd::SessionEnded;
        }
        let reason = match exited {
            _ if self.is_let_go.load(Ordering::Relaxed) => return StreamEnd::Detached,
            Some(Ok(status)) if status.success() => return StreamEnd::Detached,
            Some(Ok(status)) => {
                let said = self.said();
                match String::from_utf8_lossy(&said).trim() {
                    "" => format!("its tmux client ended with {status}"),
                    said => said.to_owned(),
                }
            }
            Some(Err(error)) => error.to_string(),
            None => "its tmux client is gone".to_owned(),
        };
        StreamEnd::Failed { reason }
    }

    fn write(&self, mut bytes: &[u8]) -> Result<(), WriteStreamError> {
        let not_written = |error: io::Error| WriteStreamError::NotWritten {
            reason: error.to_string(),
        };
        let _types = self.types.lock().unwrap_or_else(PoisonError::into_inner);
        while !bytes.is_empty() {
            if self.is_over() {
                return Err(WriteStreamError::Ended);
            }
            match (&self.pty).write(bytes) {
                Ok(written) => bytes = &bytes[written..],
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    let mut pty = [PollFd::new(&self.pty, PollFlags::OUT)];
                    match poll(&mut pty, Some(&ROOM_WITHIN)) {
                        Ok(_) | Err(Errno::INTR) => {}
                        Err(error) => return Err(not_written(error.into())),
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(not_written(error)),
            }
        }
        Ok(())
    }

    fn is_over(&self) -> bool {
        self.ended.get().is_some() || self.is_let_go.load(Ordering::Relaxed)
    }

    /// Waits until the client is attached, because tmux does not know it before, or is gone.
    fn wait_until_attached(&self) {
        while !self.has_drawn.load(Ordering::Relaxed) && !self.is_over() {
            // What is drawn stays for whoever reads. They may have read it already, so this does not wait for ever.
            let mut either = [
                PollFd::new(&self.pty, PollFlags::IN),
                PollFd::new(&self.says, PollFlags::IN),
            ];
            match poll(&mut either, Some(&ROOM_WITHIN)) {
                Ok(0) | Err(Errno::INTR) => {}
                Ok(_) | Err(_) => return,
            }
        }
    }

    fn set_sizing(&self, sizing: Sizing) -> Result<(), SetSizingError> {
        self.wait_until_attached();
        if self.is_over() {
            return Ok(());
        }
        let not_set = |error: &dyn fmt::Display| SetSizingError::NotSet {
            reason: error.to_string(),
        };
        // The flag alone changes nothing when another client was used since: that stays the last one.
        let (flags, focus) = match sizing {
            Sizing::Fits => ("!ignore-size", FOCUS_IN),
            Sizing::GivesWay => ("ignore-size", FOCUS_OUT),
        };
        if let Err(error) = self.tmux().refresh_client(&self.tty, flags).execute() {
            let clients = clients::all(&self.tmux());
            let is_gone = clients.is_ok_and(|all| all.iter().all(|c| c.name != self.tty));
            return if is_gone {
                Ok(())
            } else {
                Err(not_set(&error))
            };
        }
        match self.write(focus) {
            Ok(()) | Err(WriteStreamError::Ended) => Ok(()),
            Err(error) => Err(not_set(&error)),
        }
    }

    fn resize(&self, size: PtySize) -> Result<(), ResizeStreamError> {
        // While it is held, the process was not waited for, so its ID is of no other one.
        let child = self.child();
        let Some(child) = child.as_ref() else {
            return Ok(());
        };
        let resized = tcsetwinsize(&self.pty, winsize(size))
            .and_then(|()| kill_process_group(Pid::from_child(child), Signal::WINCH));
        match resized {
            // It is gone, and `next` did not see that yet. macOS says `PERM` of a process that nobody waited for.
            Ok(()) | Err(Errno::PERM | Errno::SRCH) => Ok(()),
            Err(error) => Err(ResizeStreamError::NotResized {
                reason: error.to_string(),
            }),
        }
    }
}

impl<C: Context + 'static> PtyStream for TmuxStream<C> {
    fn next(&self) -> Streamed {
        self.client.next()
    }

    fn write(&self, bytes: &[u8]) -> Result<(), WriteStreamError> {
        self.client.write(bytes)
    }

    fn resize(&self, size: PtySize) -> Result<(), ResizeStreamError> {
        self.client.resize(size)
    }

    fn set_sizing(&self, sizing: Sizing) -> Result<(), SetSizingError> {
        self.client.set_sizing(sizing)
    }

    fn detach(&self) {
        self.client.let_go();
    }
}

/// Stops the client, and waits until it is gone.
impl<C: Context + 'static> Drop for TmuxStream<C> {
    fn drop(&mut self) {
        self.client.let_go();
        // What it still draws is read, because the system may keep it from ending until then.
        while let Streamed::Bytes(_) = self.client.next() {}
    }
}

impl<C: Context + 'static> fmt::Debug for TmuxStream<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxStream")
            .field("session", &self.client.session)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;

    const SIZE: PtySize = PtySize {
        columns: 100,
        rows: 30,
    };

    /// A stream with the shell line `client` in place of tmux.
    fn stream_of(client: &str) -> TmuxStream<MockContext> {
        let tmux = MockBackend::new()
            .with_responses(vec!["", "$3"])
            .with_client(client);
        let ctx = Arc::new(MockContext::new(tmux));
        TmuxStream::open("=fix:", SIZE, Sizing::Fits, &ctx).unwrap()
    }

    /// Everything that is drawn until the end, with the line ends of a program.
    fn rest(stream: &TmuxStream<MockContext>) -> (String, StreamEnd) {
        let mut drawn = Vec::new();
        loop {
            match stream.next() {
                Streamed::Bytes(bytes) => drawn.extend(bytes),
                Streamed::Ended(end) => {
                    let drawn = String::from_utf8(drawn).unwrap();
                    return (drawn.replace('\r', ""), end);
                }
            }
        }
    }

    #[test]
    fn a_client_gets_a_terminal_of_the_size_it_is_told_and_knows_no_other_tmux() {
        let stream = stream_of("stty size; echo $TERM ${TMUX-none} ${TMUX_PANE-none}");

        let (drawn, end) = rest(&stream);

        assert_eq!(drawn, "30 100\nxterm-256color none none\n");
        assert_eq!(end, StreamEnd::Detached);
        assert_eq!(stream.next(), Streamed::Ended(StreamEnd::Detached), "again");
    }

    #[test]
    fn a_client_waits_for_a_slow_reader_and_nothing_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let all_drawn = dir.path().join("all-drawn");
        let stream = stream_of(&format!(
            "seq 1 100000; touch '{}'",
            all_drawn.to_str().unwrap()
        ));

        std::thread::sleep(Duration::from_millis(200));
        assert!(!all_drawn.exists(), "the PTY holds less than that");

        let expected: String = (1..=100_000).map(|n| format!("{n}\n")).collect();
        assert!(rest(&stream).0 == expected);
        assert!(all_drawn.exists());
    }

    #[test]
    fn what_a_client_drew_last_waits_for_whoever_reads_late() {
        let stream = stream_of("seq 1 100");

        // macOS throws it away sooner than this when the PTY is closed.
        std::thread::sleep(Duration::from_secs(1));

        assert_eq!(stream.resize(SIZE), Ok(()), "it is gone, and nobody saw it");
        let expected: String = (1..=100).map(|n| format!("{n}\n")).collect();
        assert_eq!(rest(&stream), (expected, StreamEnd::Detached));
    }

    #[test]
    fn what_is_typed_before_the_client_reads_waits_as_it_is() {
        let stream = stream_of("sleep 0.2; head -c 3");

        stream.write(b"a\x03b").unwrap();

        assert_eq!(rest(&stream).0, "a\x03b", "not shown, and no signal");
    }

    #[test]
    fn a_client_is_told_of_a_new_size() {
        let stream =
            stream_of("trap 'stty size; exit' WINCH; echo ready; while :; do sleep 0.05; done");
        let Streamed::Bytes(_) = stream.next() else {
            panic!("it is not ready");
        };

        let size = PtySize {
            columns: 120,
            rows: 40,
        };
        stream.resize(size).unwrap();

        assert!(rest(&stream).0.ends_with("40 120\n"));
        assert_eq!(stream.resize(SIZE), Ok(()), "it ended");
    }

    #[test]
    fn a_client_that_fails_says_why() {
        let stream = stream_of("echo 'open terminal failed: no such terminal' >&2; exit 1");

        let reason = "open terminal failed: no such terminal".to_owned();
        assert_eq!(rest(&stream).1, StreamEnd::Failed { reason });
        assert_eq!(stream.write(b"ls"), Err(WriteStreamError::Ended));
    }

    #[test]
    fn a_client_that_hangs_up_on_its_parent_does_not_reach_us() {
        let stream = stream_of("kill -HUP $PPID; echo on");

        assert_eq!(rest(&stream), ("on\n".to_owned(), StreamEnd::Detached));
    }

    #[test]
    fn a_stream_that_is_to_fit_says_that_it_has_the_focus_and_one_that_gives_way_that_it_lost_it() {
        for (sizing, flags, sent) in [
            (Sizing::Fits, "!ignore-size", "\x1b[Iab"),
            (Sizing::GivesWay, "ignore-size", "\x1b[Oab"),
        ] {
            let stream = stream_of("printf ' '; head -c 5");

            stream.set_sizing(sizing).unwrap();
            stream.write(b"abcde").unwrap();

            let calls = stream.client.ctx.backend().all_args();
            let refresh = ["refresh-client", "-t", &stream.client.tty, "-f", flags];
            assert!(calls.iter().any(|call| *call == refresh), "{calls:?}");
            assert_eq!(rest(&stream).0, format!(" {sent}"));
            assert_eq!(stream.set_sizing(sizing), Ok(()), "it ended");
        }
    }

    #[test]
    fn a_stream_that_is_detached_ends_whatever_its_client_does() {
        let stream = stream_of("echo ready; exec sleep 1000");

        stream.detach();

        assert_eq!(rest(&stream).1, StreamEnd::Detached);
    }

    #[test]
    fn a_client_that_could_not_be_looked_at_is_looked_at_again_when_it_draws_nothing_more() {
        let tmux = MockBackend::new()
            .with_responses(vec!["", "$3"])
            .with_client("exec sleep 1000")
            .with_failed_lists(1);
        let ctx = Arc::new(MockContext::new(tmux));
        let stream = TmuxStream::open("=fix:", SIZE, Sizing::Fits, &ctx).unwrap();
        // Nobody reads the stream, so its own watch does not look.
        let (drawn, was_drawn) = sync_channel(1);
        drawn.send(()).unwrap();
        drop(drawn);

        let_go_when_elsewhere(&Arc::downgrade(&stream.client), &was_drawn);

        assert!(stream.client.is_let_go.load(Ordering::Relaxed));
        assert_eq!(rest(&stream).1, StreamEnd::Detached);
    }

    #[test]
    fn a_session_that_is_gone_has_no_stream() {
        let ctx = Arc::new(MockContext::new(MockBackend::new()));

        let opened = TmuxStream::open("=fix:", SIZE, Sizing::Fits, &ctx);

        assert!(opened.is_err());
        assert_eq!(ctx.backend().last_args()[0], "display-message");
    }
}
