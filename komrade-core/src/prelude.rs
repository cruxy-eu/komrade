//! Convenience re-exports for common types.
//!
//! ```
//! use komrade_core::prelude::*;
//! ```

pub use exn::{Exn, Result, ResultExt, bail};

pub use crate::client::{
    Client, ClientError, OpenSessionError, PruneSessionsError, RemoveSessionError,
    RemoveSessionOpts, RemoveSessionOutput, StartSessionError, StartSessionOpts,
    StartSessionOutput,
};
pub use crate::config::Config;
pub use crate::session::{
    ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionTree,
};
pub use crate::worktree::{CreateOptions, WorktreeError, WorktreeManager, WorktreeResult};
