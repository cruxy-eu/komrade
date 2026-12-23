//! The terminal of one session, started again and shown, and the terminals that komrade did not start.

use komrade_session::{
    Answer, ClientName, OpenTerminalError as Refusal, Opened, ReadTerminalError, Request,
    SessionId, Sessions, Show, TerminalName, Terminals,
};

use crate::client::Context;
use crate::client::handed::Places;
use crate::client::open::OpenSessionError;
use crate::client::run::{NotAnswered, Run};
use crate::terminals::PtyTerminals;

/// Which terminal client shows a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowIn {
    /// The one that I used last, which comes to the front (see the `[terminal]` config).
    LastUsed,
    /// This one, where whoever asks is.
    Client { client: ClientName },
}

impl ShowIn {
    fn show(&self) -> Show {
        match self {
            Self::LastUsed => Show::Switch,
            Self::Client { client } => Show::SwitchClient {
                client: client.clone(),
            },
        }
    }

    fn come_to_front<C: Context>(&self, ctx: &C) {
        match self {
            Self::LastUsed => ctx.config().terminal.bring_to_front(),
            Self::Client { .. } => {}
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
pub enum OpenTerminalError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the terminal was not opened: {error}")]
    Refused { error: Refusal },
    #[error("the terminal was not opened: {reason}")]
    NotAnswered { reason: String },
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
