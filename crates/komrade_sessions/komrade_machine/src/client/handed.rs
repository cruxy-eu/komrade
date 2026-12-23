//! The sessions of the feature `sessions`: started in a directory they are handed, renamed, and ended with their
//! directory left as it is.

use std::path::PathBuf;

use komrade_session::{
    Answer, Called, Caller, Place, Request, Session, SessionId, SessionName, SessionStoreError,
    Sessions, StartSession,
};

use crate::client::Context;
use crate::client::run::{NotAnswered, Run};
use crate::client::start::new_session_id;

/// A session that was started or renamed, and the sessions of the machine as that left them.
#[derive(Debug)]
pub struct ChangedSession {
    pub session: Session,
    pub sessions: Sessions,
}

/// A session to start in a directory that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartInDirectoryOpts {
    /// An absolute path.
    pub directory: PathBuf,
    pub place: Place,
    /// `terminal` when it is `None`, with a number when it is taken.
    pub name: Option<SessionName>,
}

#[derive(thiserror::Error, Debug)]
pub enum StartInDirectoryError {
    #[error("no session starts in `{directory}`: {reason}", directory = directory.display())]
    DirectoryUnusable { directory: PathBuf, reason: String },
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session did not start: {error}")]
    Refused {
        error: komrade_session::StartSessionError,
    },
    #[error("the session did not start: {reason}")]
    NotAnswered { reason: String },
}

#[derive(thiserror::Error, Debug)]
pub enum RenameSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session was not renamed: {error}")]
    Refused {
        error: komrade_session::RenameSessionError,
    },
    #[error("the session was not renamed: {reason}")]
    NotAnswered { reason: String },
}

#[derive(thiserror::Error, Debug)]
pub enum EndSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session did not end: {error}")]
    Refused {
        error: komrade_session::EndSessionError,
    },
    #[error("the session did not end: {reason}")]
    NotAnswered { reason: String },
}

pub(in crate::client) async fn sessions_now<C: Context>(
    ctx: &C,
) -> Result<Sessions, SessionStoreError> {
    Ok(Run::load(ctx).await?.sessions)
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn start<C: Context>(
    ctx: &C,
    opts: StartInDirectoryOpts,
) -> Result<ChangedSession, StartInDirectoryError> {
    let directory = usable(opts.directory)?;
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| StartInDirectoryError::NotLoaded {
            reason: error.reason,
        })?;
    let request = Request::Start(StartSession {
        id: new_session_id(),
        called: Called::In {
            place: opts.place,
            name: opts.name,
        },
        directory,
        branch: String::new(),
        prompt: String::new(),
        source_path: None,
        source_branch: None,
        owner: None,
        show: None,
    });
    match run.ask(request).await {
        Ok(Answer::Started(Ok(session))) => Ok(ChangedSession {
            session,
            sessions: run.sessions,
        }),
        Ok(Answer::Started(Err(error))) => Err(StartInDirectoryError::Refused { error }),
        Ok(answer) => Err(StartInDirectoryError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(StartInDirectoryError::NotAnswered {
            reason: error.reason,
        }),
    }
}

/// `directory` with every symbolic link in it followed, when a session can start there.
fn usable(directory: PathBuf) -> Result<PathBuf, StartInDirectoryError> {
    let unusable = |reason: String| StartInDirectoryError::DirectoryUnusable {
        directory: directory.clone(),
        reason,
    };
    if !directory.is_absolute() {
        return Err(unusable("it is no absolute path".to_owned()));
    }
    let resolved = directory
        .canonicalize()
        .map_err(|error| unusable(error.to_string()))?;
    if !resolved.is_dir() {
        return Err(unusable("it is no directory".to_owned()));
    }
    Ok(resolved)
}

#[tracing::instrument(skip_all, fields(%id, %name))]
pub(in crate::client) async fn rename<C: Context>(
    ctx: &C,
    id: SessionId,
    name: SessionName,
) -> Result<ChangedSession, RenameSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| RenameSessionError::NotLoaded {
            reason: error.reason,
        })?;
    match run.ask(Request::Rename { id, name }).await {
        Ok(Answer::Renamed(Ok(session))) => Ok(ChangedSession {
            session,
            sessions: run.sessions,
        }),
        Ok(Answer::Renamed(Err(error))) => Err(RenameSessionError::Refused { error }),
        Ok(answer) => Err(RenameSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(RenameSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all, fields(%id))]
pub(in crate::client) async fn end<C: Context>(
    ctx: &C,
    id: SessionId,
) -> Result<Session, EndSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| EndSessionError::NotLoaded {
            reason: error.reason,
        })?;
    let request = Request::End {
        id,
        caller: Caller::Elsewhere,
    };
    match run.ask(request).await {
        Ok(Answer::Ended(Ok(session))) => Ok(session),
        Ok(Answer::Ended(Err(error))) => Err(EndSessionError::Refused { error }),
        Ok(answer) => Err(EndSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(EndSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}
