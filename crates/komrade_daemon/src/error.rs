//! Translation of `komrade_machine` errors into HTTP [`ServerError`]s.
//!
//! `komrade-api-server` is core-agnostic, so the mapping lives here in the
//! composition root.

use std::error::Error;

use axum::http::StatusCode;
use komrade_api_server::ServerError;
use komrade_machine::{Exn, ListSessionsError, OpenSessionError, RemoveSessionError};
use komrade_session::{FindSessionError, OpenSessionError as Refusal};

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

/// The errors of the sessions are plain, and carry no `Exn`.
macro_rules! plain {
    ($($error:ty),*) => {
        $(
            impl IntoServerError for $error {
                fn into_server_error(self) -> ServerError {
                    ServerError::new(self.status(), self.to_string())
                }
            }
        )*
    };
}

plain!(ListSessionsError, OpenSessionError, RemoveSessionError);

impl IntoServerError for tokio::task::JoinError {
    fn into_server_error(self) -> ServerError {
        ServerError::internal(self.to_string())
    }
}

impl HttpError for RemoveSessionError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound { .. } => StatusCode::NOT_FOUND,
            Self::Ambiguous { .. } | Self::UncommittedChanges | Self::UnpushedCommits => {
                StatusCode::CONFLICT
            }
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for OpenSessionError {
    fn status(&self) -> StatusCode {
        match self {
            Self::Refused {
                error:
                    Refusal::Unmatched {
                        error: FindSessionError::NotFound { .. },
                    },
            } => StatusCode::NOT_FOUND,
            Self::Refused {
                error:
                    Refusal::Unmatched {
                        error: FindSessionError::Ambiguous { .. },
                    }
                    | Refusal::Gone { .. }
                    | Refusal::Unreachable { .. },
            } => StatusCode::CONFLICT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for komrade_net::NetError {
    fn status(&self) -> StatusCode {
        use komrade_net::NetError::*;
        match self {
            UnknownMachine(_) => StatusCode::NOT_FOUND,
            NameTaken(_) | Refused(_) => StatusCode::CONFLICT,
            InvalidName(_) | Ticket | OwnTicket => StatusCode::UNPROCESSABLE_ENTITY,
            Unreachable | Offline => StatusCode::BAD_GATEWAY,
            Key(_) | Machines(_) | RelayUrl(_) | Bind => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl HttpError for ListSessionsError {
    fn status(&self) -> StatusCode {
        StatusCode::INTERNAL_SERVER_ERROR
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
