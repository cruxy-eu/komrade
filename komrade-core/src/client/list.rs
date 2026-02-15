//! List sessions.
use crate::client::Context;
use crate::prelude::*;

/// Options for listing sessions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListSessionsOpts {
    pub include_stale: bool,
}

impl Default for ListSessionsOpts {
    fn default() -> Self {
        Self {
            include_stale: true,
        }
    }
}

#[derive(Debug)]
pub struct ListSessionsOutput {
    pub sessions: Vec<Session>,
}

#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq, Hash)]
#[error("Failed to list sessions")]
pub struct ListSessionsError;

/// List sessions.
pub(in crate::client) fn list_sessions<C: Context>(
    context: &C,
    opts: ListSessionsOpts,
) -> Result<Vec<Session>, ListSessionsError> {
    let list_opts = ListOpts::new().include_stale(opts.include_stale);
    context
        .sessions()
        .list(list_opts)
        .or_raise(|| ListSessionsError)
}
