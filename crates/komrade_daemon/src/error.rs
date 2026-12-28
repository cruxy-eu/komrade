//! Translation of the errors of the old factory into HTTP [`ServerError`]s.
//!
//! `komrade-api-server` is core-agnostic, so the mapping lives here in the
//! composition root.

use std::error::Error;

use axum::http::StatusCode;
use komrade_api_server::ServerError;
use komrade_machine::Exn;

/// The HTTP status a core error maps to.
trait HttpError {
    fn status(&self) -> StatusCode;
}

/// Convert a core/runtime error into an HTTP [`ServerError`].
pub trait IntoServerError {
    fn into_server_error(self) -> ServerError;
}

impl<E: HttpError + Error + Send + Sync + 'static> IntoServerError for Exn<E> {
    fn into_server_error(self) -> ServerError {
        ServerError::new(self.status(), self.to_string())
    }
}

impl HttpError for komrade_factory::StartIssueError {
    fn status(&self) -> StatusCode {
        use komrade_factory::StartIssueError::*;
        match self {
            EmptyTitle | NoEntryPhase => StatusCode::UNPROCESSABLE_ENTITY,
            CreateFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for komrade_factory::MoveIssueError {
    fn status(&self) -> StatusCode {
        use komrade_factory::MoveIssueError::*;
        match self {
            NotFound(_) => StatusCode::NOT_FOUND,
            UnknownPhase(_) => StatusCode::UNPROCESSABLE_ENTITY,
            SaveFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for komrade_factory::SetIssueEnabledError {
    fn status(&self) -> StatusCode {
        use komrade_factory::SetIssueEnabledError::*;
        match self {
            NotFound(_) => StatusCode::NOT_FOUND,
            SaveFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for komrade_factory::DeleteIssueError {
    fn status(&self) -> StatusCode {
        use komrade_factory::DeleteIssueError::*;
        match self {
            NotFound(_) => StatusCode::NOT_FOUND,
            DeleteFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for komrade_factory::CreateIssueError {
    fn status(&self) -> StatusCode {
        use komrade_factory::CreateIssueError::*;
        match self {
            EmptyTitle | UnknownPhase(_) => StatusCode::UNPROCESSABLE_ENTITY,
            NumberingFailed | SaveFailed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}
