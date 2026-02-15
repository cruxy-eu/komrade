//! Convenience re-exports for common types.
//!
//! ```
//! use komrade_core::prelude::*;
//! ```

pub use exn::{Exn, OptionExt, Result, ResultExt, bail};

pub use crate::client::*;
pub use crate::config::{Config, InitOpts, init_config};
pub use crate::config_resolver::ConfigResolver;
pub use crate::session::{
    ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionStore, SessionTree,
};
pub use crate::worktree::{CreateOptions, WorktreeError, WorktreeManager, WorktreeResult};

pub use crate::git::GitBackend;
