//! The terminal runtime of one machine: [`PtyTerminals`](terminals::PtyTerminals) fills `Terminals` of
//! `komrade_session` over any backend of `komrade_pty`, and [`Client`](client::Client) carries out what the sessions
//! decide, for the daemon. Which backend that is, and which store and which `Seat`, is up to whoever fills its
//! [`Context`](client::Context): the `komrade` binary does.
//!
//! Its git parts, the worktrees of sessions and what removing one would lose, and the projects, stay until step D6 of
//! the plan replaces or deletes them.

pub mod agent_files;
pub mod attached;
pub mod client;
pub mod config;
pub mod config_resolver;
pub mod dialog_files;
pub mod directory;
pub mod on_machine;
pub mod prelude;
pub mod status;
pub mod terminals;
pub mod workspace;
pub mod worktree;

pub use prelude::*;
