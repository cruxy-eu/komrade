//! Convenience re-exports for common types.
//!
//! ```
//! use komrade_machine::prelude::*;
//! ```

pub use exn::{ErrorExt, Exn, OptionExt, Result, ResultExt, bail};

pub use crate::client::*;
pub use crate::config::{Config, InitOpts, init_config};
pub use crate::config_resolver::ConfigResolver;
pub use crate::session::{
    Id, ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionStore, SessionTree,
};
pub use crate::worktree::{CreateOpts, WorktreeError, WorktreeManager, WorktreeResult};

pub use komrade_git::GitBackend;
pub use komrade_pty::{Pty, PtyBackend};
