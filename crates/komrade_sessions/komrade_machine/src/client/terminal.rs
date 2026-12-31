//! The terminal of one session, started again and shown, and the terminals that komrade did not start.

use std::path::PathBuf;
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use komrade_pty::{Pty, PtyBackend, TypeError};
use komrade_session::{
    Answer, AttachTerminalError, EndShellsError as ShellsLeft, OpenShellError as ShellRefusal,
    OpenTerminalError as Refusal, Opened, OpenedShell, ReadTerminalError, Request, Seat as _,
    SeatName, SessionId, Sessions, Show, Sizing, TerminalName, TerminalSize, Terminals,
};
use tokio::time::Instant;

use crate::attached::AttachedPty;
use crate::client::Context;
use crate::client::handed::{Places, UnusableDirectory, usable};
use crate::client::open::OpenSessionError;
use crate::client::run::{NotAnswered, Run, session_kept};
use crate::terminals::{NO_RUNTIME, PtyTerminals, pty_name, terminal_name};
use crate::workspace::shell_names;

/// How often it is looked whether a shell that starts reads what is typed, and for how long: the configuration of a
/// shell may take seconds.
const SHELL_LOOKED_AT_EVERY: Duration = Duration::from_millis(50);
const SHELL_READS_WITHIN: Duration = Duration::from_secs(10);

/// At which seat a terminal is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowIn {
    /// The one that I used last, which comes to the front (see the `[terminal]` config).
    LastUsed,
    /// This one, where whoever asks sits.
    Seat { seat: SeatName },
}

impl ShowIn {
    fn show(&self) -> Show {
        match self {
            Self::LastUsed => Show::LastUsed,
            Self::Seat { seat } => Show::At { seat: seat.clone() },
        }
    }

    fn come_to_front<C: Context>(&self, ctx: &C) {
        match self {
            Self::LastUsed => ctx.config().terminal.bring_to_front(),
            Self::Seat { .. } => {}
        }
    }
}

/// A session whose terminal runs, and the sessions of the machine as that left them.
#[derive(Debug)]
pub struct RunningSession {
    pub opened: Opened,
    pub sessions: Sessions,
}

#[derive(thiserror::Error, Debug)]
pub enum TypeLineError {
    #[error("nothing was typed in the terminal `{name}`: {reason}")]
    NotTyped { name: TerminalName, reason: String },
    /// Its shell may run the line, so typing it again may run it twice.
    #[error("whether the line was typed in the terminal `{name}` is not known: {reason}")]
    NotKnown { name: TerminalName, reason: String },
}

#[derive(thiserror::Error, Debug)]
pub enum OpenTerminalError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the terminal was not opened: {error}")]
    Refused { error: Refusal },
    #[error("the terminal was not opened: {reason}")]
    NotAnswered { reason: String },
}

#[derive(thiserror::Error, Debug)]
pub enum OpenShellError {
    #[error("no shell starts in `{directory}`: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the shell was not opened: {error}")]
    Refused { error: ShellRefusal },
    #[error("the shell was not opened: {reason}")]
    NotAnswered { reason: String },
}

/// Why nothing was shown next to a session. Whoever wanted that only writes it down, so the cases are one.
#[derive(thiserror::Error, Debug)]
#[error("nothing was shown next to the session `{id}`: {reason}")]
pub struct AnnounceError {
    pub id: SessionId,
    pub reason: String,
}

#[tracing::instrument(skip_all, fields(%id))]
pub(in crate::client) async fn announce_in<C: Context>(
    ctx: &C,
    places: Places,
    id: &SessionId,
    lines: &[String],
) -> Result<(), AnnounceError> {
    let not_shown = |reason: String| AnnounceError {
        id: id.clone(),
        reason,
    };
    let kept = session_kept(ctx, places, id).await;
    let kept = kept.map_err(|error| not_shown(error.reason))?;
    let kept = kept.ok_or_else(|| not_shown("there is no such session".to_owned()))?;
    let shown = ctx.seat().announce(&kept.session.terminal(), lines).await;
    shown.map_err(|error| not_shown(error.to_string()))
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn start_shell<C: Context>(
    ctx: &C,
    directory: PathBuf,
) -> Result<OpenedShell, OpenShellError> {
    open_shell(ctx, directory, None).await
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn show_shell<C: Context>(
    ctx: &C,
    directory: PathBuf,
    show_in: ShowIn,
) -> Result<OpenedShell, OpenShellError> {
    let opened = open_shell(ctx, directory, Some(show_in.show())).await?;
    show_in.come_to_front(ctx);
    Ok(opened)
}

async fn open_shell<C: Context>(
    ctx: &C,
    directory: PathBuf,
    show: Option<Show>,
) -> Result<OpenedShell, OpenShellError> {
    let directory = usable(directory).map_err(|unusable| {
        let UnusableDirectory { directory, reason } = unusable;
        OpenShellError::DirectoryUnusable { directory, reason }
    })?;
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| OpenShellError::NotLoaded {
            reason: error.reason,
        })?;
    let in_project = ctx.config().projects.name_of(&directory);
    let home = dirs::home_dir();
    let names = shell_names(home.as_deref(), &directory, in_project.as_deref());
    let request = Request::OpenShell {
        names: names.iter().map(terminal_name).collect(),
        directory,
        show,
    };
    match run.ask(request).await {
        Ok(Answer::ShellOpened(Ok(opened))) => Ok(opened),
        Ok(Answer::ShellOpened(Err(error))) => Err(OpenShellError::Refused { error }),
        Ok(answer) => Err(OpenShellError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(OpenShellError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[derive(thiserror::Error, Debug)]
pub enum EndShellsError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("a shell may still run: {error}")]
    Refused { error: ShellsLeft },
    #[error("a shell may still run: {reason}")]
    NotAnswered { reason: String },
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn end_shells<C: Context>(
    ctx: &C,
    directory: PathBuf,
) -> Result<(), EndShellsError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| EndShellsError::NotLoaded {
            reason: error.reason,
        })?;
    // Somebody may have made a worktree there again since, and works in its shell.
    if directory.symlink_metadata().is_ok() {
        return Ok(());
    }
    match run.ask(Request::EndShells { directory }).await {
        Ok(Answer::ShellsEnded(Ok(()))) => Ok(()),
        Ok(Answer::ShellsEnded(Err(error))) => Err(EndShellsError::Refused { error }),
        Ok(answer) => Err(EndShellsError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(EndShellsError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all, fields(%id))]
pub(in crate::client) async fn start_terminal<C: Context>(
    ctx: &C,
    places: Places,
    id: SessionId,
) -> Result<RunningSession, OpenSessionError> {
    open(ctx, places, id, None).await
}

#[tracing::instrument(skip_all, fields(%id))]
pub(in crate::client) async fn show_session<C: Context>(
    ctx: &C,
    places: Places,
    id: SessionId,
    show_in: ShowIn,
) -> Result<RunningSession, OpenSessionError> {
    let running = open(ctx, places, id, Some(show_in.show())).await?;
    show_in.come_to_front(ctx);
    Ok(running)
}

async fn open<C: Context>(
    ctx: &C,
    places: Places,
    id: SessionId,
    show: Option<Show>,
) -> Result<RunningSession, OpenSessionError> {
    let mut run = Run::load_in(ctx, places)
        .await
        .map_err(|error| OpenSessionError::NotLoaded {
            reason: error.reason,
        })?;
    match run.ask(Request::OpenSession { id, show }).await {
        Ok(Answer::Opened(Ok(opened))) => Ok(RunningSession {
            opened,
            sessions: run.sessions,
        }),
        Ok(Answer::Opened(Err(error))) => Err(OpenSessionError::Refused { error }),
        Ok(answer) => Err(OpenSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(OpenSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all, fields(%name))]
pub(in crate::client) async fn show_terminal<C: Context>(
    ctx: &C,
    name: TerminalName,
    show_in: ShowIn,
) -> Result<(), OpenTerminalError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| OpenTerminalError::NotLoaded {
            reason: error.reason,
        })?;
    let how = show_in.show();
    match run.ask(Request::OpenTerminal { name, how }).await {
        Ok(Answer::TerminalOpened(Ok(()))) => {
            show_in.come_to_front(ctx);
            Ok(())
        }
        Ok(Answer::TerminalOpened(Err(error))) => Err(OpenTerminalError::Refused { error }),
        Ok(answer) => Err(OpenTerminalError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(OpenTerminalError::NotAnswered {
            reason: error.reason,
        }),
    }
}

/// Nothing is decided to read a screen, so no record is read for it.
pub(in crate::client) async fn read_terminal<C: Context>(
    ctx: &C,
    name: &TerminalName,
) -> Result<String, ReadTerminalError> {
    PtyTerminals::new(ctx.pty()).read(name).await
}

/// Nothing is decided to attach to a terminal, so no record is read for it.
pub(in crate::client) async fn attach_terminal<C: Context>(
    ctx: &C,
    name: &TerminalName,
    size: TerminalSize,
    sizing: Sizing,
) -> Result<AttachedPty, AttachTerminalError> {
    PtyTerminals::new(ctx.pty())
        .attach(name, size, sizing)
        .await
}

/// One terminal that runs, and no other: also when it ends and another one gets its name. No key that I press reaches it
/// until something was typed in it, or could not be.
#[derive(Debug)]
pub struct HeldTerminal<P: Pty> {
    name: TerminalName,
    pty: P,
    keys: Keys,
}

/// What becomes of the keys that I press in a terminal.
#[derive(Debug, PartialEq, Eq)]
enum Keys {
    KeptOut,
    LetIn,
}

pub(in crate::client) fn hold_terminal<C: Context>(
    ctx: &C,
    name: &TerminalName,
    why: &str,
) -> Result<HeldTerminal<<C::Pty as PtyBackend>::Pty>, TypeLineError> {
    let failed = |reason: String| TypeLineError::NotTyped {
        name: name.clone(),
        reason,
    };
    let backend = ctx.pty().ok_or_else(|| failed(NO_RUNTIME.to_owned()))?;
    let pty = backend
        .connect(&pty_name(name))
        .map_err(|error| failed(error.to_string()))?;
    pty.keep_keys_out(why)
        .map_err(|error| failed(error.to_string()))?;
    Ok(HeldTerminal {
        name: name.clone(),
        pty,
        keys: Keys::KeptOut,
    })
}

impl<P: Pty> HeldTerminal<P> {
    /// Types `line`, which is one line, and presses Enter, once the shell in it reads what is typed. Its pane is found
    /// once, so that the line goes nowhere else while the shell starts.
    ///
    /// # Errors
    ///
    /// [`TypeLineError::NotTyped`] when the terminal ended, or its shell did not read within ten seconds, and
    /// [`TypeLineError::NotKnown`] when tmux did not say in time whether it was typed.
    #[tracing::instrument(skip_all, fields(name = %self.name))]
    pub async fn type_line(&mut self, line: &str) -> Result<(), TypeLineError> {
        // A look takes time too, so the time is what ends it, and not how many there were.
        let began = Instant::now();
        let until_it_reads = ConstantBuilder::default()
            .with_delay(SHELL_LOOKED_AT_EVERY)
            .without_max_times();
        let typed = (|| async { self.pty.type_line(line) })
            .retry(until_it_reads)
            .when(|error| {
                matches!(**error, TypeError::NotReady) && began.elapsed() < SHELL_READS_WITHIN
            })
            .await;
        match &typed {
            Ok(()) => self.keys = Keys::LetIn,
            Err(_) => self.let_keys_in(),
        }
        let name = || self.name.clone();
        typed.map_err(|error| match &*error {
            TypeError::NotReady | TypeError::NotTyped { .. } => TypeLineError::NotTyped {
                name: name(),
                reason: error.to_string(),
            },
            TypeError::NotKnown { reason } => TypeLineError::NotKnown {
                name: name(),
                reason: reason.clone(),
            },
        })
    }

    fn let_keys_in(&mut self) {
        if self.keys == Keys::LetIn {
            return;
        }
        self.keys = Keys::LetIn;
        if let Err(error) = self.pty.let_keys_in() {
            tracing::warn!(name = %self.name, %error, "the keys come into a terminal some seconds later");
        }
    }
}

impl<P: Pty> Drop for HeldTerminal<P> {
    fn drop(&mut self) {
        self.let_keys_in();
    }
}
