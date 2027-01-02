//! The sessions of the feature `sessions`: started in a directory they are handed, renamed, and ended with their
//! directory left as it is, one by one or all of a workspace.

use std::collections::BTreeMap;
use std::path::PathBuf;

use komrade_session::{
    Answer, AskedBy, Called, Caller, Place, Request, Session, SessionId, SessionName,
    SessionStoreError, Sessions, StartSession, WorkspaceAddress,
};

use crate::client::Context;
use crate::client::run::{self, NotAnswered, Run};

/// A session that was started or renamed, and the sessions of the machine as that left them.
#[derive(Debug)]
pub struct ChangedSession {
    pub session: Session,
    pub sessions: Sessions,
}

/// A session to start in a directory that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartInDirectoryOpts {
    /// A [new one](crate::client::new_session_id), so that whoever starts it knows it before its terminal does.
    pub id: SessionId,
    /// An absolute path.
    pub directory: PathBuf,
    pub place: Place,
    /// `terminal` when it is `None`, with a number when it is taken.
    pub name: Option<SessionName>,
    /// What it is started for.
    pub prompt: Option<String>,
    /// What the shell in it runs first. The shell stays when that ends, and it is not kept.
    pub first: Option<String>,
    pub asked_by: AskedBy,
}

/// Which sessions of a workspace end, and who asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndAllOpts {
    pub workspace: WorkspaceAddress,
    /// The directories that go next.
    pub going: Vec<PathBuf>,
    /// The session that they are in ends last, and its clients go to the lobby first.
    pub caller: Caller,
    pub asked_by: AskedBy,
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
pub enum SetMainSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session was not named the main one: {error}")]
    Refused {
        error: komrade_session::SetMainSessionError,
    },
    #[error("the session was not named the main one: {reason}")]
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

#[derive(thiserror::Error, Debug)]
pub enum KeepPlacesError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("not every session keeps its place: {error}")]
    Refused {
        error: komrade_session::KeepPlacesError,
    },
    #[error("no session keeps its place: {reason}")]
    NotAnswered { reason: String },
}

#[derive(thiserror::Error, Debug)]
pub enum EndAllError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("not every session of the workspace ended: {error}")]
    Refused { error: komrade_session::EndAllError },
    #[error("not every session of the workspace ended: {reason}")]
    NotAnswered { reason: String },
}

/// Whose each directory is, as it was stated.
pub(in crate::client) type Places = BTreeMap<PathBuf, Place>;

/// `places` as they were stated, and each by its directory with every symbolic link in it followed too: a session may
/// be in either.
pub(in crate::client) fn resolved(mut places: Places) -> Places {
    let followed: Vec<_> = places
        .iter()
        .filter_map(|(directory, place)| Some((directory.canonicalize().ok()?, place.clone())))
        .collect();
    for (directory, place) in followed {
        places.entry(directory).or_insert(place);
    }
    places
}

/// `directories`, and each with every symbolic link in it followed.
pub(in crate::client) fn resolved_too(mut directories: Vec<PathBuf>) -> Vec<PathBuf> {
    let followed: Vec<_> = directories
        .iter()
        .filter_map(|directory| directory.canonicalize().ok())
        .collect();
    directories.extend(followed);
    directories
}

pub(in crate::client) async fn sessions_now<C: Context>(
    ctx: &C,
    places: Places,
) -> Result<Sessions, SessionStoreError> {
    Ok(Run::load_in(ctx, places).await?.sessions)
}

pub(in crate::client) async fn session_kept<C: Context>(
    ctx: &C,
    places: Places,
    id: &komrade_session::SessionId,
) -> Result<Option<run::KeptSession>, SessionStoreError> {
    run::session_kept(ctx, places, id).await
}

pub(in crate::client) async fn terminal_of<C: Context>(
    ctx: &C,
    id: &komrade_session::SessionId,
) -> Result<Option<komrade_session::TerminalState>, SessionStoreError> {
    run::terminal_of(ctx, id).await
}

pub(in crate::client) async fn addresses_kept<C: Context>(
    ctx: &C,
    places: Places,
) -> Result<komrade_session::SessionAddresses, SessionStoreError> {
    run::addresses_kept(ctx, places).await
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn keep_places<C: Context>(
    ctx: &C,
    places: Places,
) -> Result<(), KeepPlacesError> {
    let mut run = Run::load_in(ctx, places)
        .await
        .map_err(|error| KeepPlacesError::NotLoaded {
            reason: error.reason,
        })?;
    match run.ask(Request::KeepPlaces).await {
        Ok(Answer::PlacesKept(Ok(()))) => Ok(()),
        Ok(Answer::PlacesKept(Err(error))) => Err(KeepPlacesError::Refused { error }),
        Ok(answer) => Err(KeepPlacesError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(KeepPlacesError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all, fields(workspace = %opts.workspace))]
pub(in crate::client) async fn end_all_of<C: Context>(
    ctx: &C,
    places: Places,
    opts: EndAllOpts,
    is_held_back: impl Fn(&SessionId) -> bool + Send + Sync,
    is_awaited: impl Fn() -> bool + Send + Sync,
) -> Result<Vec<Session>, EndAllError> {
    let mut run = Run::load_in(ctx, places)
        .await
        .map_err(|error| EndAllError::NotLoaded {
            reason: error.reason,
        })?;
    let ids = run.sessions.records().iter().map(|session| &session.id);
    let held_back = ids.filter(|id| is_held_back(id)).cloned().collect();
    let EndAllOpts {
        workspace,
        going,
        caller,
        asked_by,
    } = opts;
    let request = Request::EndAllOf {
        workspace,
        going,
        held_back,
        caller,
        asked_by,
    };
    match run.ask_while(request, is_awaited).await {
        Ok(Answer::EndedAll(Ok(ended))) => Ok(ended),
        Ok(Answer::EndedAll(Err(error))) => Err(EndAllError::Refused { error }),
        Ok(answer) => Err(EndAllError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(EndAllError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn start<C: Context>(
    ctx: &C,
    places: Places,
    opts: StartInDirectoryOpts,
) -> Result<ChangedSession, StartInDirectoryError> {
    let directory = usable(opts.directory).map_err(|unusable| {
        let UnusableDirectory { directory, reason } = unusable;
        StartInDirectoryError::DirectoryUnusable { directory, reason }
    })?;
    let mut run =
        Run::load_in(ctx, places)
            .await
            .map_err(|error| StartInDirectoryError::NotLoaded {
                reason: error.reason,
            })?;
    let request = Request::Start(Box::new(StartSession {
        id: opts.id,
        called: Called::In {
            place: opts.place,
            name: opts.name,
        },
        directory,
        branch: String::new(),
        prompt: opts.prompt.unwrap_or_default(),
        source_path: None,
        source_branch: None,
        owner: None,
        first: opts.first,
        show: None,
        asked_by: opts.asked_by,
    }));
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

/// Why no terminal starts in a directory.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nothing starts in `{directory}`: {reason}", directory = directory.display())]
pub(in crate::client) struct UnusableDirectory {
    pub(in crate::client) directory: PathBuf,
    pub(in crate::client) reason: String,
}

/// `directory` with every symbolic link in it followed, when a terminal can start there.
pub(in crate::client) fn usable(directory: PathBuf) -> Result<PathBuf, UnusableDirectory> {
    let unusable = |reason: String| UnusableDirectory {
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
    places: Places,
    id: SessionId,
    name: SessionName,
) -> Result<ChangedSession, RenameSessionError> {
    let mut run =
        Run::load_in(ctx, places)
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
pub(in crate::client) async fn set_main<C: Context>(
    ctx: &C,
    places: Places,
    id: SessionId,
) -> Result<ChangedSession, SetMainSessionError> {
    let mut run =
        Run::load_in(ctx, places)
            .await
            .map_err(|error| SetMainSessionError::NotLoaded {
                reason: error.reason,
            })?;
    match run.ask(Request::SetMain { id }).await {
        Ok(Answer::MainNamed(Ok(session))) => Ok(ChangedSession {
            session,
            sessions: run.sessions,
        }),
        Ok(Answer::MainNamed(Err(error))) => Err(SetMainSessionError::Refused { error }),
        Ok(answer) => Err(SetMainSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(SetMainSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}

#[tracing::instrument(skip_all, fields(%id))]
pub(in crate::client) async fn end<C: Context>(
    ctx: &C,
    id: SessionId,
    caller: Caller,
    asked_by: AskedBy,
) -> Result<Session, EndSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| EndSessionError::NotLoaded {
            reason: error.reason,
        })?;
    let request = Request::End {
        id,
        caller,
        asked_by,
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
