//! The terminal runtime of one machine: [`PtyTerminals`](terminals::PtyTerminals) fills `Terminals` of
//! `komrade_session` over `komrade_pty` and `komrade_tmux`, and [`Client`](client::Client) carries out what the
//! sessions decide, for the CLI and the daemon.
//!
//! Its git parts, the worktrees, the projects and what removing a worktree would lose, stay until steps A5, A6 and D6
//! of the plan replace or delete them.

pub mod client;
pub mod config;
pub mod config_resolver;
pub mod directory;
pub mod on_machine;
pub mod prelude;
pub mod status;
pub mod terminals;
pub mod workspace;
pub mod worktree;
pub mod worktree_kind;

pub use prelude::*;
