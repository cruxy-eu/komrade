//! That one app is open for a daemon: a lock that says which process that is, and a socket on which the others ask it to come
//! to the front. [`second_start`](crate::second_start) decides what follows from that.
//!
//! The system lets go of the lock when the process ends, however it ends, so no file has to be believed or cleaned up.
//! Only who has the lock touches the file of the socket.

use std::fs::{self, File, Permissions, TryLockError};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use backon::{BlockingRetryable, ConstantBuilder};

use crate::second_start::{Build, Found, ProgramFile};

/// What is asked of the open app, and what it answers: the start of a line that its build follows, or that it does not know
/// what was asked. Another build may be the one that reads them, so they stay as they are.
const SHOW: &str = "show";
const SHOWN: &str = "shown ";
const UNKNOWN: &str = "unknown";
/// The longest line that is read.
const LONGEST_LINE: u64 = 1024;
/// How long whoever connects has for the question, before the next one has its turn.
const ASKS_WITHIN: Duration = Duration::from_secs(1);
/// How long nothing is accepted after the system refused to.
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OnlyWindowError {
    #[error("cannot tell whether komrade HQ is open by the lock {}: {reason}", path.display())]
    CannotLock { path: PathBuf, reason: String },
    #[error("cannot be asked to come to the front on {}: {reason}", path.display())]
    CannotListen { path: PathBuf, reason: String },
}

/// Where the lock and the socket are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlyWindowFiles {
    pub lock: PathBuf,
    pub socket: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlyWindowConfiguration {
    /// How long the app that is open has to answer. One that is just starting opens its window first.
    pub answers_within: Duration,
    /// How long it takes until an app that is starting or quitting is looked at again.
    pub looks_every: Duration,
}

impl Default for OnlyWindowConfiguration {
    fn default() -> Self {
        Self {
            answers_within: Duration::from_secs(3),
            looks_every: Duration::from_millis(50),
        }
    }
}

/// What came of wanting to be the one app.
#[derive(Debug)]
pub enum Place {
    /// None was open, and this process is the one until this is dropped or the process ends.
    Mine(OnlyWindow),
    /// Another one is, and what it did.
    Taken(Found),
}

/// That this process is the one app that is open for its daemon.
#[derive(Debug)]
pub struct OnlyWindow {
    /// Held, and never read.
    _lock: File,
    listener: UnixListener,
    socket: PathBuf,
    build: Build,
    answers_within: Duration,
}

/// One that asks for the window.
#[derive(Debug)]
pub struct Asked(SyncSender<()>);

impl Asked {
    /// Its window is in front.
    pub fn is_shown(self) {
        // Whoever asked may have given up.
        let _ = self.0.try_send(());
    }
}

/// Why it has to be looked at again.
enum NotNow {
    /// The app that has the lock is starting or quitting.
    Later,
    Failed(OnlyWindowError),
}

/// The program `version` that runs now, from its `file`.
pub fn build_of(version: &str, file: &Path) -> Build {
    let file = fs::metadata(file).ok().and_then(|file| {
        let written_at = file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(ProgramFile {
            written_at: written_at.as_nanos(),
            length: file.len(),
        })
    });
    Build::new(version, file)
}

/// The path of a daemon's `socket` that is the same however it was written, also when no daemon listens there.
pub fn one_path(socket: &Path) -> PathBuf {
    let socket = std::path::absolute(socket).unwrap_or_else(|_| socket.to_owned());
    match (socket.parent().map(fs::canonicalize), socket.file_name()) {
        (Some(Ok(directory)), Some(name)) => directory.join(name),
        _ => socket,
    }
}

/// Makes this process, which is `build`, the one app at `files`, or has the one that is open come to the front.
///
/// # Errors
///
/// [`OnlyWindowError`] when that cannot be told.
pub fn take(
    files: OnlyWindowFiles,
    build: Build,
    configuration: &OnlyWindowConfiguration,
) -> Result<Place, OnlyWindowError> {
    let OnlyWindowFiles { lock: path, socket } = files;
    let cannot_lock = |error: io::Error| OnlyWindowError::CannotLock {
        path: path.clone(),
        reason: error.to_string(),
    };
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(cannot_lock)?;
    }
    let mut options = File::options();
    let options = options.create(true).truncate(false).write(true);
    let lock = options.open(&path).map_err(cannot_lock)?;

    let OnlyWindowConfiguration {
        answers_within,
        looks_every,
    } = *configuration;
    let until = Instant::now() + answers_within;
    let times = answers_within.as_millis() / looks_every.as_millis().max(1);
    let look = || match lock.try_lock() {
        Ok(()) => Ok(None),
        Err(TryLockError::WouldBlock) => ask(&socket, until).map(Some),
        Err(TryLockError::Error(error)) => Err(NotNow::Failed(cannot_lock(error))),
    };
    let looked = look
        .retry(
            ConstantBuilder::default()
                .with_delay(looks_every)
                .with_max_times(usize::try_from(times).unwrap_or(usize::MAX)),
        )
        .when(|error| matches!(error, NotNow::Later))
        .call();
    match looked {
        Ok(None) => listen(&socket)
            .map(|listener| {
                Place::Mine(OnlyWindow {
                    _lock: lock,
                    listener,
                    socket: socket.clone(),
                    build,
                    answers_within,
                })
            })
            .map_err(|error| cannot_listen(&socket, &error)),
        Ok(Some(found)) => Ok(Place::Taken(found)),
        Err(NotNow::Later) => Ok(Place::Taken(Found::Silent)),
        Err(NotNow::Failed(error)) => Err(error),
    }
}

fn cannot_listen(socket: &Path, error: &io::Error) -> OnlyWindowError {
    OnlyWindowError::CannotListen {
        path: socket.to_owned(),
        reason: error.to_string(),
    }
}

/// Listens on `socket`, for who has the lock: what is there is of an app that is gone.
fn listen(socket: &Path) -> io::Result<UnixListener> {
    match fs::remove_file(socket) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = UnixListener::bind(socket)?;
    fs::set_permissions(socket, Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// What the open app says before it closes the connection.
enum Answer {
    /// Nothing: it is quitting, or its window did not come to the front in time.
    None,
    Shown(Build),
    /// It is an app that has other words, or that does not know these.
    NotUnderstood,
}

impl Answer {
    fn read(said: &str) -> Self {
        match said.strip_prefix(SHOWN) {
            Some(build) => Self::Shown(Build::said(build)),
            None if said.is_empty() => Self::None,
            None => Self::NotUnderstood,
        }
    }
}

/// Asks the app on `socket` to come to the front.
fn ask(socket: &Path, until: Instant) -> Result<Found, NotNow> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Ok(Found::Silent);
    }
    let asked = || {
        let mut stream = UnixStream::connect(socket)?;
        stream.set_write_timeout(Some(left))?;
        stream.set_read_timeout(Some(left))?;
        writeln!(stream, "{SHOW}")?;
        line(&stream)
    };
    match asked() {
        Ok(said) => match Answer::read(&said) {
            Answer::None => Err(NotNow::Later),
            Answer::Shown(build) => Ok(Found::Shown(build)),
            Answer::NotUnderstood => Ok(Found::NotUnderstood),
        },
        // Which of the two it is depends on the system.
        Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
            Ok(Found::Silent)
        }
        Err(_) => Err(NotNow::Later),
    }
}

/// The next line of `stream`, without its end.
fn line(stream: &UnixStream) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST_LINE)).read_line(&mut line)?;
    Ok(line.trim_end().to_owned())
}

impl OnlyWindow {
    /// Has `show` called, on a thread of its own, for each that asks for the window from now on, and for who asked since the
    /// lock was taken. This process is the one app until it ends.
    ///
    /// # Errors
    ///
    /// [`OnlyWindowError::CannotListen`] when the system gives no thread. The lock is free again then.
    pub fn hear(self, show: impl Fn(Asked) + Send + 'static) -> Result<(), OnlyWindowError> {
        let socket = self.socket.clone();
        let hears = move || {
            loop {
                match self.listener.accept() {
                    // One that asks nothing, or is gone before its answer, is none of ours.
                    Ok((stream, _)) => drop(self.answer(&stream, &show)),
                    Err(_) => thread::sleep(PAUSE),
                }
            }
        };
        thread::Builder::new()
            .name("only-window".to_owned())
            .spawn(hears)
            .map(drop)
            .map_err(|error| cannot_listen(&socket, &error))
    }

    fn answer(&self, mut stream: &UnixStream, show: &impl Fn(Asked)) -> io::Result<()> {
        stream.set_read_timeout(Some(ASKS_WITHIN))?;
        stream.set_write_timeout(Some(ASKS_WITHIN))?;
        match line(stream)?.as_str() {
            SHOW => {}
            "" => return Ok(()),
            _ => return writeln!(stream, "{UNKNOWN}"),
        }
        let (asked, shown) = sync_channel(1);
        show(Asked(asked));
        // Without an answer whoever asks learns that there was none. It waits no longer than this.
        match shown.recv_timeout(self.answers_within) {
            Ok(()) => writeln!(stream, "{SHOWN}{}", self.build),
            Err(_) => Ok(()),
        }
    }
}
