//! Open an existing session: show its terminal, starting it again first if it is down.

use komrade_session::{Answer, Request, Show};

use crate::client::Context;
use crate::client::handed::Places;
use crate::client::run::{NotAnswered, Run};

/// How to show the session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OpenMode {
    /// Switch the active tmux client to it, without blocking. Used from inside
    /// tmux and by the daemon.
    #[default]
    Switch,
    /// Attach the current terminal to it (blocks). Used outside tmux.
    Attach,
}

impl OpenMode {
    fn show(self) -> Show {
        match self {
            OpenMode::Switch => Show::Switch,
            OpenMode::Attach => Show::Attach,
        }
    }
}

#[derive(Debug, Default)]
pub struct OpenSessionOpts {
    pub mode: OpenMode,
    /// Bring the terminal emulator to the foreground afterwards (see the
    /// `[terminal]` config), e.g. when opening from HQ.
    pub focus_terminal: bool,
}

#[derive(thiserror::Error, Debug)]
pub enum OpenSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session was not opened: {error}")]
    Refused {
        error: komrade_session::OpenSessionError,
    },
    #[error("the session was not opened: {reason}")]
    NotAnswered { reason: String },
}

/// The session that was opened: shown, or started again first.
pub type OpenSessionOutput = komrade_session::Opened;

pub(in crate::client) async fn open_session<C: Context>(
    ctx: &C,
    places: Places,
    query: &str,
    opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    let mut run = Run::load_in(ctx, places)
        .await
        .map_err(|error| OpenSessionError::NotLoaded {
            reason: error.reason,
        })?;
    let request = Request::Open {
        query: query.to_owned(),
        how: opts.mode.show(),
    };
    let opened = match run.ask(request).await {
        Ok(Answer::Opened(Ok(opened))) => opened,
        Ok(Answer::Opened(Err(error))) => return Err(OpenSessionError::Refused { error }),
        Ok(answer) => {
            return Err(OpenSessionError::NotAnswered {
                reason: NotAnswered::other(&answer).reason,
            });
        }
        Err(error) => {
            return Err(OpenSessionError::NotAnswered {
                reason: error.reason,
            });
        }
    };
    if opts.focus_terminal {
        ctx.config().terminal.bring_to_front();
    }
    Ok(opened)
}
