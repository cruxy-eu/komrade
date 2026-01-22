//! Convenience re-exports for common types.
//!
//! ```
//! use komrade_core::prelude::*;
//! ```

pub use crate::client::{
    Client, RemoveSessionError, RemoveSessionOpts, RemoveSessionOutput, StartSessionError,
    StartSessionOpts, StartSessionOutput,
};
pub use crate::config::Config;
pub use crate::session::{
    ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionTree,
};
pub use crate::worktree::{CreateOptions, WorktreeError, WorktreeManager, WorktreeResult};
