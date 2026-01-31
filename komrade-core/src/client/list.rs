//! This module provides functionality for listing sessions.
//! One should not use this module directly, but rather through the `Client` struct.
use std::collections::HashMap;

/// Options for listing sessions.
/// Stale sessions are included by default.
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

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct ListSessionsOutput {
    pub sessions: Vec<Session>,
}

#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq, Hash)]
#[error("Failed to list sessions")]
pub struct ListSessionsError {}

/// List sessions.
pub(in crate::client) fn list_sessions<C: Context>(
    context: &C,
    opts: ListSessionsOpts,
) -> Result<Vec<Session>, ListSessionsError> {
    context.sessions().list(opts).or_raise(|| ListSessionsError)
}
